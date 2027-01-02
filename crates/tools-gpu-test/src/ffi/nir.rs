//! Scoped Mesa builder and SSA handles for the diagnostic shaders.
//! The caller transfers each completed root to the V3D pipeline compiler.

#[cfg_attr(native_gpu_reference, path = "nir/reference.rs")]
mod stages;

use super::device::Handle;
use core::ffi::{CStr, c_void};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;
pub(crate) use stages::{GROUP_SIZE, Kernel, Shader};

use pectin_graphics_v3d::diagnostic::{NirBuilder as Storage, NirStage as Stage};

#[derive(Clone, Copy)]
enum Slot {
    Position,
    Attribute,
    Clip,
    VaryingOut,
    VaryingIn,
    Color,
}

type Scope<'a> = PhantomData<fn(&'a ()) -> &'a ()>;

#[repr(transparent)]
#[derive(Clone, Copy)]
struct Builder<'a>(NonNull<Storage>, Scope<'a>);

macro_rules! handles {
    ($($name:ident),*) => {
        $(
            #[repr(transparent)]
            #[derive(Clone, Copy)]
            struct $name<'a>(NonNull<c_void>, Scope<'a>);
        )*
    };
}

handles!(Def, Variable, Shared, Base, Element);

// Mesa 26.3.2 compiler/nir/nir.h. Keep every other SSA field opaque.
#[repr(C, align(8))]
struct Definition {
    _uses_and_index: [MaybeUninit<u8>; 20],
    components: u8,
}

const _: () = {
    assert!(size_of::<Definition>() == 24 && align_of::<Definition>() == 8);
    assert!(offset_of!(Definition, components) == 20);
    assert!(size_of::<Storage>() == 40 && align_of::<Storage>() == 8);
};

// SAFETY: fixture_abi.c borrows the initialized slot and each name.
// Each operation uses the builder of the supplied shader.
unsafe extern "C" {
    safe static pectin_fixture_store_var:
        for<'a> unsafe extern "C" fn(Builder<'a>, Variable<'a>, Def<'a>, u32);
    safe static pectin_fixture_component_mask: unsafe extern "C" fn(u32) -> u16;
    safe static pectin_fixture_channel:
        for<'a> unsafe extern "C" fn(Builder<'a>, Def<'a>, u32) -> Option<Def<'a>>;
    safe static pectin_fixture_store_deref:
        for<'a> unsafe extern "C" fn(Builder<'a>, Element<'a>, Def<'a>, u32);
}

// SAFETY: Each result is a new non-owning handle in the builder's ralloc
// tree. A variable, shared array, dereference and SSA value are distinct
// handle types. No operation transfers ownership or removes an operand.
macro_rules! operations {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $out:ident = $native:ident;)*) => {
        unsafe extern "C" {
            $(safe static $native: for<'a> unsafe extern "C" fn(Builder<'a>, $($ty),*) -> Option<$out<'a>>;)*
        }
        impl<'a> Builder<'a> {
            $(
                fn $name(self, $($arg: $ty),*) -> $out<'a> {
                    // SAFETY: Operands belong to this builder's scope and
                    // each address names the corresponding Mesa inline.
                    unsafe { $native(self, $($arg),*) }.expect(stringify!($native))
                }
            )*
        }
    };
}

operations! {
    read(var: Variable<'a>) -> Def = pectin_fixture_load_var;
    vec2(x: f32, y: f32) -> Def = pectin_fixture_imm_vec2;
    float(x: f32) -> Def = pectin_fixture_imm_float;
    vec4(r: Def<'a>, g: Def<'a>, blue: Def<'a>, a: Def<'a>) -> Def = pectin_fixture_vec4;
    color(r: f32, g: f32, blue: f32, a: f32) -> Def = pectin_fixture_imm_vec4;
    global_id(bits: u32) -> Def = pectin_fixture_load_global_invocation_id;
    local_id() -> Def = pectin_fixture_load_local_invocation_id;
    base(var: Shared<'a>) -> Base = pectin_fixture_build_deref_var;
    element(base: Base<'a>, index: Def<'a>) -> Element = pectin_fixture_build_deref_array;
    read_element(element: Element<'a>) -> Def = pectin_fixture_load_deref;
    fmul(x: Def<'a>, y: Def<'a>) -> Def = pectin_fixture_fmul;
    fadd(x: Def<'a>, y: Def<'a>) -> Def = pectin_fixture_fadd;
    iadd(x: Def<'a>, y: Def<'a>) -> Def = pectin_fixture_iadd;
    add_constant(x: Def<'a>, value: u64) -> Def = pectin_fixture_iadd_imm;
    shift(x: Def<'a>, count: u32) -> Def = pectin_fixture_ishl_imm;
    bit_and(x: Def<'a>, value: u64) -> Def = pectin_fixture_iand_imm;
    integer(value: i32) -> Def = pectin_fixture_imm_int;
    isub(x: Def<'a>, y: Def<'a>) -> Def = pectin_fixture_isub;
}

impl Def<'_> {
    fn components(self) -> u32 {
        // SAFETY: The scoped definition remains initialized and belongs to
        // this builder. fixture_abi.c verifies its width field and layout.
        u32::from(unsafe { (*self.0.cast::<Definition>().as_ptr()).components })
    }
}

impl<'a> Builder<'a> {
    fn channel(self, vector: Def<'a>, index: u32) -> Def<'a> {
        assert!(index < vector.components());
        // SAFETY: The channel lies within the live SSA vector.
        unsafe { pectin_fixture_channel(self, vector, index) }.expect("pectin_fixture_channel")
    }

    fn gid(self) -> Def<'a> {
        self.channel(self.global_id(32), 0)
    }

    fn lid(self) -> Def<'a> {
        self.channel(self.local_id(), 0)
    }

    fn byte_offset(self, index: Def<'a>) -> Def<'a> {
        self.shift(index, 2)
    }

    fn increment(self, value: Def<'a>) -> Def<'a> {
        self.add_constant(value, 1)
    }

    fn mask(self, value: Def<'a>, mask: u32) -> Def<'a> {
        self.bit_and(value, mask.into())
    }

    fn subtract(self, value: u32, other: Def<'a>) -> Def<'a> {
        self.isub(self.integer(value as i32), other)
    }

    fn load(mut self, slot: u32, offset: Def<'a>) -> Def<'a> {
        let slot = self.integer(slot as i32);
        // SAFETY: This shader binds 32-bit words at the selected SSBO slot.
        let def = unsafe {
            self.0
                .as_mut()
                .load_ssbo(slot.0.as_ptr(), offset.0.as_ptr(), 1, 4)
        };
        Def(NonNull::new(def).expect("SSBO load"), PhantomData)
    }

    fn uniform(mut self, slot: u32) -> Def<'a> {
        let slot = self.integer(slot as i32);
        let offset = self.integer(0);
        // SAFETY: The bound UBO has a complete four-word range.
        let def = unsafe { self.0.as_mut().uniform(slot.0.as_ptr(), offset.0.as_ptr()) };
        Def(NonNull::new(def).expect("UBO load"), PhantomData)
    }

    fn load_shared(self, base: Base<'a>, index: Def<'a>) -> Def<'a> {
        self.read_element(self.element(base, index))
    }

    fn variable(self, slot: Slot, width: u8, name: &'static CStr) -> Variable<'a> {
        assert!((2..=4).contains(&width));
        // Mesa's attributes, varyings and fragment results use distinct
        // location spaces. Only the fragment input overrides Mesa's defaults.
        let (input, slot, interpolation) = match slot {
            Slot::Position => (true, 15, None),
            Slot::Attribute => (true, 16, None),
            Slot::Clip => (false, 0, None),
            Slot::VaryingOut => (false, 32, None),
            Slot::VaryingIn => (true, 32, Some(1)),
            Slot::Color => (false, 4, None),
        };
        // SAFETY: The scoped builder owns the shader. The adapter checks
        // Mesa's location and interpolation constants at compile time.
        let var = unsafe {
            self.0
                .as_ref()
                .variable(name, input, width.into(), slot, interpolation)
        };
        Variable(NonNull::new(var).expect("variable"), PhantomData)
    }

    fn shared(self, count: u32) -> Shared<'a> {
        // SAFETY: All users index this array within the fixed workgroup.
        let var = unsafe { self.0.as_ref().shared(count) };
        Shared(NonNull::new(var).expect("shared array"), PhantomData)
    }

    fn sample(mut self, uv: Def<'a>) -> Def<'a> {
        // SAFETY: Each fragment recipe supplies its own float2 coordinate
        // and holds the only active builder borrow for this operation.
        let def = unsafe { self.0.as_mut().sample(uv.0.as_ptr()) };
        Def(NonNull::new(def).expect("sample"), PhantomData)
    }

    fn write(self, var: Variable<'a>, value: Def<'a>) {
        // SAFETY: Both handles belong to this shader. Mesa computes the
        // mask from the definition's actual component count.
        unsafe {
            let mask = pectin_fixture_component_mask(value.components());
            pectin_fixture_store_var(self, var, value, mask.into());
        }
    }

    fn workgroup(self, size: [u32; 3]) {
        // SAFETY: Only the active compute recipe configures these axes.
        unsafe { self.0.as_ref().workgroup(size) }
    }

    fn store(mut self, slot: u32, offset: Def<'a>, value: Def<'a>) {
        let slot = self.integer(slot as i32);
        // SAFETY: All operands are 32-bit definitions in this compute shader.
        unsafe {
            self.0
                .as_mut()
                .store_ssbo(value.0.as_ptr(), slot.0.as_ptr(), offset.0.as_ptr(), 1, 4)
        }
    }

    fn store_shared(self, base: Base<'a>, index: Def<'a>, value: Def<'a>) {
        let element = self.element(base, index);
        // SAFETY: This dereference selects one 32-bit shared element.
        unsafe { pectin_fixture_store_deref(self, element, value, 1) }
    }

    fn barrier(mut self) {
        // SAFETY: The builder remains live through this workgroup barrier.
        unsafe { self.0.as_mut().shared_barrier() }
    }
}

/// # Safety
/// Keep the device live during construction. Consume the shader exactly once.
unsafe fn shader(
    stage: Stage,
    name: &'static CStr,
    emit: impl for<'a> FnOnce(Builder<'a>),
) -> Handle {
    // SAFETY: The live device retains the type table. The scope bound
    // prevents emit from retaining a builder or its definitions after return.
    let mut storage = unsafe { Storage::new(stage, name) };
    let root = storage.shader();
    emit(Builder(NonNull::from(&mut storage), PhantomData));
    root
}

/// # Safety
/// Supply the live device for the whole call and consume both returned shaders.
pub(super) unsafe fn render(program: Shader) -> (Handle, Handle, [u8; 2]) {
    let vertex = program.vertex();
    // SAFETY: The caller retains the device and takes both independent roots.
    unsafe {
        let vs = shader(Stage::Vertex, vertex.name, |b| vertex.emit(b));
        let fs = shader(Stage::Fragment, program.name(), |b| {
            program.fragment(b, &vertex)
        });
        (vs, fs, vertex.components)
    }
}

/// # Safety
/// Supply a live device and consume the returned shader.
pub(super) unsafe fn compute(kernel: Kernel) -> Handle {
    // SAFETY: The caller transfers the completed root to the compute compiler.
    unsafe { shader(Stage::Compute, kernel.name(), |b| kernel.emit(b)) }
}
