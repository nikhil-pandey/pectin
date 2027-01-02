//! Scoped Mesa builder and SSA handles for the diagnostic shaders.
//! The caller transfers each completed root to the V3D pipeline compiler.

#[cfg_attr(native_gpu_reference, path = "nir/reference.rs")]
mod stages;

use super::device::Handle;
use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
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

handles!(Def, Variable, Shared, Base);

const _: () = {
    assert!(size_of::<Storage>() == 40 && align_of::<Storage>() == 8);
};

// SAFETY: fixture_abi.c borrows the initialized slot and each name.
// Each operation uses the builder of the supplied shader.
unsafe extern "C" {
    fn pectin_fixture_variable<'a>(
        shader: Handle,
        name: *const c_char,
        input: bool,
        width: u32,
        slot: u32,
        interpolation: u32,
    ) -> Option<Variable<'a>>;
    fn pectin_gpu_write<'a>(b: NonNull<Storage>, var: Variable<'a>, value: Def<'a>);
    fn pectin_fixture_workgroup(b: NonNull<Storage>, size: &[u32; 3]);
    fn pectin_gpu_store<'a>(b: NonNull<Storage>, slot: u32, offset: Def<'a>, value: Def<'a>);
    fn pectin_gpu_store_shared<'a>(
        b: NonNull<Storage>,
        base: Base<'a>,
        index: Def<'a>,
        value: Def<'a>,
    );
    fn pectin_gpu_barrier(b: NonNull<Storage>);
}

// SAFETY: Each result is a new non-owning handle in the builder's ralloc
// tree. A variable, shared array, dereference and SSA value are distinct
// handle types. No operation transfers ownership or removes an operand.
macro_rules! operations {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $out:ident = $native:ident;)*) => {
        unsafe extern "C" {
            $(fn $native<'a>(b: NonNull<Storage>, $($arg: $ty),*) -> Option<$out<'a>>;)*
        }
        impl<'a> Builder<'a> {
            $(
                fn $name(self, $($arg: $ty),*) -> $out<'a> {
                    // SAFETY: Operands come from this builder's scope. The
                    // adapter checks channel bounds before accessing Mesa.
                    unsafe { $native(self.0, $($arg),*) }.expect(stringify!($native))
                }
            )*
        }
    };
}

operations! {
    read(var: Variable<'a>) -> Def = pectin_gpu_read;
    sample(uv: Def<'a>) -> Def = pectin_fixture_sample;
    vec2(x: f32, y: f32) -> Def = pectin_gpu_vec2;
    float(x: f32) -> Def = pectin_gpu_float;
    channel(v: Def<'a>, i: u32) -> Def = pectin_gpu_channel;
    vec4(r: Def<'a>, g: Def<'a>, blue: Def<'a>, a: Def<'a>) -> Def = pectin_gpu_rgba;
    color(r: f32, g: f32, blue: f32, a: f32) -> Def = pectin_gpu_color;
    gid() -> Def = pectin_gpu_gid;
    lid() -> Def = pectin_gpu_lid;
    byte_offset(index: Def<'a>) -> Def = pectin_gpu_byte_offset;
    load(slot: u32, offset: Def<'a>) -> Def = pectin_gpu_load;
    uniform(slot: u32) -> Def = pectin_gpu_uniform;
    shared(size: u32) -> Shared = pectin_gpu_shared;
    base(var: Shared<'a>) -> Base = pectin_gpu_base;
    fmul(x: Def<'a>, y: Def<'a>) -> Def = pectin_gpu_fmul;
    fadd(x: Def<'a>, y: Def<'a>) -> Def = pectin_gpu_fadd;
    iadd(x: Def<'a>, y: Def<'a>) -> Def = pectin_gpu_iadd;
    increment(x: Def<'a>) -> Def = pectin_gpu_increment;
    mask(x: Def<'a>, mask: u32) -> Def = pectin_gpu_mask;
    subtract(x: u32, y: Def<'a>) -> Def = pectin_gpu_subtract;
    load_shared(base: Base<'a>, i: Def<'a>) -> Def = pectin_gpu_load_shared;
}

impl<'a> Builder<'a> {
    fn variable(self, slot: Slot, width: u8, name: &'static CStr) -> Variable<'a> {
        assert!((2..=4).contains(&width));
        // Mesa's attributes, varyings and fragment results use distinct
        // location spaces. Only the fragment input overrides Mesa's defaults.
        // UINT32_MAX preserves the interpolation set by nir_variable_create.
        let (input, slot, interpolation) = match slot {
            Slot::Position => (true, 15, u32::MAX),
            Slot::Attribute => (true, 16, u32::MAX),
            Slot::Clip => (false, 0, u32::MAX),
            Slot::VaryingOut => (false, 32, u32::MAX),
            Slot::VaryingIn => (true, 32, 1),
            Slot::Color => (false, 4, u32::MAX),
        };
        // SAFETY: The builder owns this shader. Mesa accepts these widths
        // and fixture_abi.c checks the location and interpolation constants.
        unsafe {
            pectin_fixture_variable(
                self.0.as_ref().shader(),
                name.as_ptr(),
                input,
                width.into(),
                slot,
                interpolation,
            )
        }
        .expect("variable")
    }

    fn write(self, var: Variable<'a>, value: Def<'a>) {
        // SAFETY: Both handles are live in this shader. The adapter derives
        // the write mask from the actual number of vector components.
        unsafe { pectin_gpu_write(self.0, var, value) }
    }

    fn workgroup(self, size: [u32; 3]) {
        // SAFETY: The adapter copies exactly three words into this shader.
        unsafe { pectin_fixture_workgroup(self.0, &size) }
    }

    fn store(self, slot: u32, offset: Def<'a>, value: Def<'a>) {
        // SAFETY: All operands are 32-bit definitions in this compute shader.
        unsafe { pectin_gpu_store(self.0, slot, offset, value) }
    }

    fn store_shared(self, base: Base<'a>, index: Def<'a>, value: Def<'a>) {
        // SAFETY: The base dereferences a shared array of 32-bit elements.
        unsafe { pectin_gpu_store_shared(self.0, base, index, value) }
    }

    fn barrier(self) {
        // SAFETY: The builder remains live through this workgroup barrier.
        unsafe { pectin_gpu_barrier(self.0) }
    }
}

/// # Safety
/// Keep the device live during construction. Consume the shader exactly once.
unsafe fn shader(
    device: Handle,
    stage: Stage,
    name: &'static CStr,
    emit: impl for<'a> FnOnce(Builder<'a>),
) -> Handle {
    // SAFETY: The live device owns the compiler options. The scope bound
    // prevents emit from retaining a builder or its definitions after return.
    let mut storage = unsafe { Storage::new(device, stage, name) };
    let root = storage.shader();
    emit(Builder(NonNull::from(&mut storage), PhantomData));
    root
}

/// # Safety
/// Supply the live device for the whole call and consume both returned shaders.
pub(super) unsafe fn render(device: Handle, program: Shader) -> (Handle, Handle, [u8; 2]) {
    let vertex = program.vertex();
    // SAFETY: The caller retains the device and takes both independent roots.
    unsafe {
        let vs = shader(device, Stage::Vertex, vertex.name, |b| vertex.emit(b));
        let fs = shader(device, Stage::Fragment, program.name(), |b| {
            program.fragment(b, &vertex)
        });
        (vs, fs, vertex.components)
    }
}

/// # Safety
/// Supply a live device and consume the returned shader.
pub(super) unsafe fn compute(device: Handle, kernel: Kernel) -> Handle {
    // SAFETY: The caller transfers the completed root to the compute compiler.
    unsafe { shader(device, Stage::Compute, kernel.name(), |b| kernel.emit(b)) }
}
