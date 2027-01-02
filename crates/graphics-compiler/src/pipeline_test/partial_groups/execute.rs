//! Run the submitted shader in lockstep. A barrier needs at least one
//! active lane of each hardware thread, even at a partial grid edge.

use super::mesa::{Instruction, Intrinsic, Jump, Node, Phi, Shader, Value, ZERO};
use super::{Dimensions, Output, Ptr, V3D_MAX_WG};

const LANES: usize = 16;
type Mask = [bool; V3D_MAX_WG];

fn coordinates(n: u32, [x, y, _]: Dimensions) -> Dimensions {
    [n % x, n / x % y, n / x / y]
}

struct Lane {
    defs: Vec<Value>,
    from: Ptr,
    jump: Jump,
}

struct Group<'a> {
    size: Dimensions,
    at: Dimensions,
    total: Dimensions,
    lanes: Vec<Lane>,
    shared: [u32; 64],
    output: &'a mut Output,
}

pub(super) fn submit(
    shader: &Shader,
    output: &mut Output,
    base: Dimensions,
    count: Dimensions,
    total: Dimensions,
) {
    let threads = shader.size.into_iter().product::<u32>() as usize;
    assert!(threads <= V3D_MAX_WG);
    // As in the original interpreter each slice owns one allocation, with
    // separate definitions per lane and a shared array for the whole group.
    let mut group = Group {
        size: shader.size,
        at: [0; 3],
        total,
        lanes: (0..threads)
            .map(|_| Lane {
                defs: vec![ZERO; shader.defs],
                from: core::ptr::null_mut(),
                jump: Jump::None,
            })
            .collect(),
        shared: [0; 64],
        output,
    };
    for n in 0..count.into_iter().product() {
        let local = coordinates(n, count);
        group.at = core::array::from_fn(|i| base[i] + local[i]);
        for lane in &mut group.lanes {
            lane.jump = Jump::None;
        }
        group.list(&shader.body, &mut [true; V3D_MAX_WG]);
    }
}

impl Group<'_> {
    fn list(&mut self, body: &[Node], active: &mut Mask) {
        for node in body {
            match node {
                Node::Block(block, phis, code) => self.block(*block, phis, code, active),
                Node::If(condition, yes, no) => {
                    let mut other = *active;
                    for (i, lane) in self.lanes.iter().enumerate() {
                        let take = active[i] && lane.defs[*condition][0].test();
                        other[i] = active[i] && !take;
                        active[i] = take;
                    }
                    self.list(yes, active);
                    self.list(no, &mut other);
                    for i in 0..self.lanes.len() {
                        active[i] |= other[i];
                    }
                }
                Node::Loop(body) => {
                    let mut left = [false; V3D_MAX_WG];
                    loop {
                        let entering = *active;
                        self.list(body, active);
                        let mut any = false;
                        for (i, lane) in self.lanes.iter_mut().enumerate() {
                            if entering[i] {
                                left[i] = !active[i] && lane.jump == Jump::Break;
                                active[i] |= lane.jump == Jump::Continue;
                                lane.jump = Jump::None;
                                any |= active[i];
                            }
                        }
                        if !any {
                            break;
                        }
                    }
                    *active = left;
                }
            }
        }
    }

    fn block(&mut self, block: Ptr, phis: &[Phi], code: &[Instruction], active: &mut Mask) {
        for (i, lane) in self.lanes.iter_mut().enumerate() {
            if !active[i] {
                continue;
            }
            // Phi assignments are simultaneous, including loop-carried values.
            if !phis.is_empty() {
                let mut next = [ZERO; 64];
                for (n, phi) in phis.iter().enumerate() {
                    next[n] = lane.defs[phi.source(lane.from)];
                }
                for (n, phi) in phis.iter().enumerate() {
                    lane.defs[phi.dst] = next[n];
                }
            }
            lane.from = block;
        }
        for instruction in code {
            if let Instruction::Barrier(workgroup) = instruction {
                if *workgroup {
                    for thread in active[..self.lanes.len()].chunks(LANES) {
                        self.output.stuck += u32::from(!thread.contains(&true));
                    }
                }
                continue;
            }
            for (i, enabled) in active[..self.lanes.len()].iter_mut().enumerate() {
                if !*enabled {
                    continue;
                }
                let lane = &mut self.lanes[i];
                match instruction {
                    Instruction::Constant(dst, values) => {
                        lane.defs[*dst][..values.len()].copy_from_slice(values)
                    }
                    Instruction::Alu(op) => op.evaluate(&mut lane.defs),
                    Instruction::Intrinsic(op) => self.intrinsic(op, i),
                    Instruction::Jump(jump) => {
                        lane.jump = *jump;
                        *enabled = false;
                    }
                    Instruction::Barrier(_) => unreachable!(),
                }
            }
        }
    }

    fn intrinsic(&mut self, op: &Intrinsic, index: usize) {
        let id = coordinates(index as u32, self.size);
        let defs = &mut self.lanes[index].defs;
        let [a, b, c] = op.src;
        let dst = op.dst;
        let write_id = |value: &mut Value, xyz: Dimensions| {
            for (out, word) in value.iter_mut().zip(xyz) {
                out.set(word);
            }
        };
        match op.name {
            b"load_workgroup_id" => write_id(&mut defs[dst], self.at),
            b"load_num_workgroups" => write_id(&mut defs[dst], self.total),
            b"load_local_invocation_id" => write_id(&mut defs[dst], id),
            b"load_local_invocation_index" => defs[dst][0].set(index as u32),
            b"load_global_invocation_id" => {
                write_id(
                    &mut defs[dst],
                    core::array::from_fn(|i| self.at[i] * self.size[i] + id[i]),
                );
            }
            b"load_ubo" => {
                let params = defs[a][0].word() == 31;
                let start = defs[b][0].word() as usize;
                for (i, item) in defs[dst][..op.count].iter_mut().enumerate() {
                    item.set(self.output.load(params, start + 4 * i));
                }
            }
            b"store_ssbo" => {
                self.output
                    .store(defs[b][0].word(), defs[c][0].word(), &defs[a][..op.count]);
            }
            b"nop" => {}
            b"load_shared" => {
                let offset = (defs[a][0].word() + op.base) / 4;
                defs[dst][0].set(self.shared[offset as usize]);
            }
            b"store_shared" => {
                let offset = (defs[b][0].word() + op.base) / 4;
                self.shared[offset as usize] = defs[a][0].word();
            }
            b"shared_atomic" => {
                let offset = (defs[a][0].word() + op.base) / 4;
                let at = &mut self.shared[offset as usize];
                assert!(op.iadd);
                defs[dst][0].set(*at);
                *at = at.wrapping_add(defs[b][0].word());
            }
            name => {
                eprintln!("cannot run {}", String::from_utf8_lossy(name));
                std::process::exit(1);
            }
        }
    }
}
