//! Register interference and sparse graph workload from
//! tests/graphics/test_register_intervals.c at 1c62142d.
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

const DENSE_LIMIT: u32 = 8192;
const TEMPS: usize = 128;

#[allow(
    unsafe_code,
    reason = "Private, separately linked Mesa register allocator"
)]
mod mesa {
    use super::TEMPS;
    use core::ffi::c_void;
    use core::mem::{MaybeUninit, offset_of};
    use core::ptr::{NonNull, null_mut};

    type Handle = NonNull<c_void>;

    // LP64 field projections for the original fixture at 2d04d93a.
    // Mesa 26.3.2 src/util/register_allocate_internal.h, © 2010 Intel
    // Corporation, Eric Anholt. src/broadcom/{common/v3d_device_info.h,
    // compiler/v3d_compiler.h}, © 2016 Broadcom.
    // SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
    #[repr(C)]
    struct GraphPrefix {
        _registers: MaybeUninit<usize>,
        nodes: *const Node,
        _extra: MaybeUninit<usize>,
        adjacency: *const c_void,
    }

    #[repr(C)]
    struct Node {
        _elements: MaybeUninit<usize>,
        neighbors: u32,
        _allocator: [MaybeUninit<u32>; 5],
    }

    // The patched helper borrows five fields from a zero-initialized
    // compiler. Mirror the full native size without interpreting its
    // remaining fields, including pointers that stay null in this workload.
    #[repr(C, align(4))]
    struct Device {
        version: u8,
        _revision_and_limits: [u8; 11],
        has_accumulators: bool,
        _features: [u8; 23],
    }

    #[repr(C)]
    struct Compiler<'a> {
        device: &'a Device,
        _shader: [u8; 2640],
        graph: Handle,
        _allocation: [u8; 112],
        start: &'a [i32; TEMPS],
        end: &'a [i32; TEMPS],
        _analysis: [u8; 116],
        count: u32,
        _state: [u8; 152],
    }

    const _: () = {
        assert!(align_of::<GraphPrefix>() == 8 && offset_of!(GraphPrefix, nodes) == 8);
        assert!(offset_of!(GraphPrefix, adjacency) == 24);
        assert!(size_of::<Node>() == 32 && align_of::<Node>() == 8);
        assert!(offset_of!(Node, neighbors) == 8);
        assert!(size_of::<Device>() == 36 && align_of::<Device>() == 4);
        assert!(offset_of!(Device, version) == 0 && offset_of!(Device, has_accumulators) == 12);
        assert!(size_of::<Compiler>() == 3056 && align_of::<Compiler>() == 8);
        assert!(offset_of!(Compiler, device) == 0 && offset_of!(Compiler, graph) == 2648);
        assert!(offset_of!(Compiler, start) == 2768 && offset_of!(Compiler, end) == 2776);
        assert!(offset_of!(Compiler, count) == 2900);
    };

    // SAFETY: util/register_allocate.h and util/ralloc.h supply the public
    // calls. The fixture also builds both patched sources for file-local
    // helpers and checks the private layouts against those definitions.
    unsafe extern "C" {
        fn ra_alloc_reg_set(context: *mut c_void, count: u32, lists: bool) -> Option<Handle>;
        fn ra_alloc_reg_class(regs: Handle) -> Option<Handle>;
        fn ra_class_add_reg(class: Handle, index: u32);
        fn ra_set_finalize(regs: Handle, conflicts: *mut *mut u32);
        fn ra_alloc_interference_graph(regs: Handle, count: u32) -> Option<Handle>;
        fn ra_set_node_class(graph: Handle, node: u32, class: Handle);
        fn ra_add_node(graph: Handle, class: Handle) -> u32;
        fn ra_add_node_interference(graph: Handle, a: u32, b: u32);
        fn ra_reset_node_interference(graph: Handle, node: u32);
        fn ra_allocate(graph: Handle) -> bool;
        fn ra_get_node_reg(graph: Handle, node: u32) -> u32;
        fn ralloc_free(object: Handle);
        safe static pectin_test_add_live_edges: unsafe extern "C" fn(&mut Compiler<'_>);
        safe static pectin_test_adjacent: unsafe extern "C" fn(Handle, u32, u32) -> bool;
    }

    pub(super) struct Registers {
        set: Handle,
        class: Handle,
    }

    impl Registers {
        pub fn new() -> Self {
            // SAFETY: One class belonging to the freshly allocated set
            // contains all 64 register indices before finalization.
            unsafe {
                let set = ra_alloc_reg_set(null_mut(), 64, false).expect("register set");
                let class = ra_alloc_reg_class(set).expect("register class");
                for index in 0..64 {
                    ra_class_add_reg(class, index);
                }
                ra_set_finalize(set, null_mut());
                Self { set, class }
            }
        }

        pub fn graph(&self, nodes: u32) -> Graph<'_> {
            // SAFETY: The finalized register set and class outlive the graph.
            // Each node in the newly allocated array is assigned exactly once.
            unsafe {
                let graph = ra_alloc_interference_graph(self.set, nodes).expect("graph");
                for node in 0..nodes {
                    ra_set_node_class(graph, node, self.class);
                }
                Graph {
                    graph,
                    regs: self,
                    nodes,
                }
            }
        }
    }

    impl Drop for Registers {
        fn drop(&mut self) {
            // SAFETY: The graph borrows have ended. The set owns its class.
            unsafe { ralloc_free(self.set) };
        }
    }

    pub(super) struct Graph<'a> {
        graph: Handle,
        regs: &'a Registers,
        nodes: u32,
    }

    impl Graph<'_> {
        pub fn intervals(&mut self, start: &[i32; TEMPS], end: &[i32; TEMPS]) {
            assert!(self.nodes > TEMPS as u32);
            let device = Device {
                version: 71,
                _revision_and_limits: [0; 11],
                has_accumulators: false,
                _features: [0; 23],
            };
            let mut compiler = Compiler {
                device: &device,
                _shader: [0; 2640],
                graph: self.graph,
                _allocation: [0; 112],
                start,
                end,
                _analysis: [0; 116],
                count: TEMPS as u32,
                _state: [0; 152],
            };
            // SAFETY: V3D 7.1 reserves node zero for RF0. Both complete arrays
            // are read synchronously, and only the graph is modified.
            unsafe { pectin_test_add_live_edges(&mut compiler) };
        }

        pub fn allocate(&mut self) {
            // SAFETY: All nodes have classes from the same finalized set.
            assert!(unsafe { ra_allocate(self.graph) });
        }

        pub fn register(&self, node: u32) -> u32 {
            assert!(node < self.nodes);
            // SAFETY: Both callers read assigned registers after allocation.
            unsafe { ra_get_node_reg(self.graph, node) }
        }

        pub fn dense(&self) -> bool {
            // SAFETY: The graph owns the optional dense adjacency table.
            unsafe {
                !(*self.graph.cast::<GraphPrefix>().as_ptr())
                    .adjacency
                    .is_null()
            }
        }

        pub fn neighbors(&self, node: u32) -> u32 {
            assert!(node < self.nodes);
            // SAFETY: Resolve the current node array after any earlier
            // growth. This in-range node owns an initialized list size.
            unsafe {
                let nodes = (*self.graph.cast::<GraphPrefix>().as_ptr()).nodes;
                (*nodes.add(node as usize)).neighbors
            }
        }

        pub fn adjacent(&self, a: u32, b: u32) -> bool {
            assert!(a != b && a < self.nodes && b < self.nodes);
            // SAFETY: The file-local lookup accepts distinct in-range nodes.
            unsafe { pectin_test_adjacent(self.graph, a, b) }
        }

        pub fn grow(&mut self) -> u32 {
            // SAFETY: No node references survive a resize. The class belongs
            // to this graph's register set.
            let index = unsafe { ra_add_node(self.graph, self.regs.class) };
            self.nodes += 1;
            index
        }

        pub fn connect(&mut self, a: u32, b: u32) {
            assert!(a < self.nodes && b < self.nodes);
            // SAFETY: Both nodes exist and the graph is exclusively held.
            unsafe { ra_add_node_interference(self.graph, a, b) };
        }

        pub fn reset(&mut self, node: u32) {
            assert!(node < self.nodes);
            // SAFETY: The node and its adjacency list remain allocated.
            unsafe { ra_reset_node_interference(self.graph, node) };
        }
    }

    impl Drop for Graph<'_> {
        fn drop(&mut self) {
            // SAFETY: This graph is a separate ralloc root, released once.
            unsafe { ralloc_free(self.graph) };
        }
    }
}

fn intervals(regs: &mesa::Registers, trial: usize) {
    let nodes = if trial & 1 != 0 {
        DENSE_LIMIT + 1
    } else {
        TEMPS as u32 + 1
    };
    let mut graph = regs.graph(nodes);
    let mut start = [0; TEMPS];
    let mut end = [0; TEMPS];
    for i in 0..TEMPS {
        start[i] = ((i * 47 + trial * 17) % 67) as i32;
        end[i] = start[i] + ((trial * 31 + 13 * i) % 11) as i32;
        if (trial + i).is_multiple_of(13) {
            start[i] = 1 << 30;
            end[i] = -1;
        }
    }
    graph.intervals(&start, &end);
    graph.intervals(&start, &end);
    graph.allocate();
    for i in 0..TEMPS {
        let mut neighbors = 0;
        for j in 0..TEMPS {
            if i == j {
                continue;
            }
            let overlap = start[i] < end[j] && start[j] < end[i];
            let (a, b) = (i as u32 + 1, j as u32 + 1);
            assert_eq!(graph.adjacent(a, b), overlap, "trial {trial}, {i} and {j}");
            if overlap {
                assert_ne!(graph.register(a), graph.register(b));
                neighbors += 1;
            }
        }
        assert_eq!(graph.neighbors(i as u32 + 1), neighbors);
    }
}

fn growth(regs: &mesa::Registers) {
    // The next allocation doubles the graph and drops the 4 MiB dense table.
    let mut graph = regs.graph(DENSE_LIMIT);
    let last = DENSE_LIMIT - 1;
    assert!(graph.dense());
    graph.connect(0, last);
    let added = graph.grow();
    assert!(!graph.dense());
    assert!(graph.adjacent(last, 0));
    graph.connect(last, 0);
    assert_eq!(graph.neighbors(0), 1);
    graph.connect(last, added);
    graph.reset(last);
    assert!(!graph.adjacent(0, last));
    assert!(!graph.adjacent(added, last));
    graph.connect(added, 0);
    graph.allocate();
    assert_ne!(graph.register(0), graph.register(added));
}

// SAFETY: The graphics runner links this archive as its sole process entry.
#[allow(unsafe_code, reason = "Standalone graphics workload entry point")]
#[unsafe(export_name = "main")]
extern "C" fn register_intervals() -> i32 {
    let regs = mesa::Registers::new();
    for trial in 0..64 {
        intervals(&regs, trial);
    }
    growth(&regs);
    drop(regs);
    println!("PASS live intervals, register assignments and sparse graph growth");
    0
}
