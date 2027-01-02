//! The three instruction visitors from variant_reference.inc. Use the
//! original Mesa operand tests and byte ranges independently of the
//! compiler's partial-ID, offset-slot and packed-word calculations.
use super::{Access, Builder, Edit, Emit, Instr, Instructions, Open, Pass, nir_ffi};
use core::ffi::{CStr, c_void};
use core::marker::PhantomData;
use core::mem::MaybeUninit;
use core::ptr::NonNull;

impl Edit<'_> {
    /// # Safety
    /// Supply an exclusive variant clone with the native pass cursor and
    /// all original SSA operands intact. A placement table must cover all
    /// 31 four-byte threadgroup parameters.
    pub(crate) unsafe fn reference(self, open: Open, job: *mut c_void) -> bool {
        let kind = match self {
            Self::Partial(_) => Pass::Partial,
            Self::Place(_) => Pass::Place,
            Self::Pack => Pass::Pack,
        };
        // SAFETY: The selected compute cursor retains its private builder
        // and the immutable instruction table for this single traversal.
        let pass = unsafe { nir_ffi::begin(open, job, kind) };
        // SAFETY: The three native pass kinds all use cs_instructions.
        let ops = unsafe { &*pass.context.cast::<Instructions<'_>>() };
        let builder = Builder(NonNull::new(pass.alu.nir).expect("builder"), PhantomData);
        let b = Emit {
            builder,
            ops: ops.wg,
        };
        let mut left = 0;
        // SAFETY: Each instruction is linked when visited. Read operands
        // before removal and modify only that instruction. Mesa's name
        // strings are static and terminated for all intrinsic instructions.
        unsafe {
            pass.run(|raw| {
                let instr = Instr(NonNull::new(raw).expect("linked instruction"), PhantomData);
                let fields = (ops.wg.instruction)(instr);
                if fields.ty != 4 || fields.name.is_null() {
                    return false;
                }
                let name = CStr::from_ptr(fields.name).to_bytes();
                match self {
                    Self::Partial(whole) => {
                        let index = name == b"load_local_invocation_index";
                        if !index && name != b"load_global_invocation_id" {
                            return false;
                        }
                        let old = (ops.wg.def)(instr).expect("invocation ID");
                        let bits = (ops.wg.shape)(old).bits;
                        (ops.before)(builder, instr);
                        let local = (ops.local)(builder).expect("local invocation ID");
                        let id = if index {
                            let row = b.mul_imm(b.channel(local, 2), whole[1].into());
                            let row = b.add(row, b.channel(local, 1));
                            let start = b.mul_imm(row, whole[0].into());
                            b.add(start, b.channel(local, 0))
                        } else {
                            let [x, y, z] = whole.map(|axis| axis as i32);
                            let size = b.extent(x, y, z);
                            let origin = b.mul(b.group_id(), size);
                            b.add(origin, local)
                        };
                        (ops.wg.replace)(old, b.convert(id, bits));
                    }
                    Self::Place(layout) => {
                        if name != b"load_ubo" {
                            return false;
                        }
                        let old = (ops.wg.def)(instr).expect("parameter load");
                        let shape = (ops.wg.shape)(old);
                        let (mut slot, mut byte) = (0, 0);
                        if shape.bits != 32
                            || !(ops.constants)(instr, &mut slot, &mut byte)
                            || slot != 31
                        {
                            return false;
                        }
                        const START: u64 = 4384;
                        const END: u64 = START + 4 * 31;
                        let end = byte.wrapping_add(u64::from(shape.components) * 4);
                        if end <= START || byte >= END {
                            return false;
                        }
                        if byte < START || !(byte - START).is_multiple_of(4) || end > END {
                            left += 1;
                            return false;
                        }
                        let first = ((byte - START) / 4) as usize;
                        let offsets = &layout.offsets[first..first + shape.components as usize];
                        (ops.before)(builder, instr);
                        let values = (ops.offsets)(builder, offsets.as_ptr(), shape.components)
                            .expect("constant offset vector");
                        (ops.wg.replace)(old, values);
                    }
                    Self::Pack => {
                        if !matches!(name, b"load_shared" | b"store_shared") {
                            return false;
                        }
                        let mut access = MaybeUninit::<Access<'_>>::uninit();
                        assert!((ops.shared)(instr, &mut access));
                        let access = access.assume_init();
                        let shape = (ops.wg.shape)(access.value);
                        let store = name == b"store_shared";
                        if shape.bits != 16
                            || !matches!(shape.components, 2 | 4)
                            || (store && !access.full)
                            || access.alignment < 4
                            || access.base.wrapping_add(access.offset) & 3 != 0
                        {
                            return false;
                        }
                        (ops.before)(builder, instr);
                        if store {
                            let value = access.value;
                            let first = b.pack(b.channel(value, 0), b.channel(value, 1));
                            let packed = if shape.components == 4 {
                                let second = b.pack(b.channel(value, 2), b.channel(value, 3));
                                b.vec2(first, second)
                            } else {
                                first
                            };
                            (ops.store)(builder, instr, packed);
                        } else {
                            let words = (ops.load)(builder, instr, shape.components / 2)
                                .expect("packed shared load");
                            let first = b.channel(words, 0);
                            let x = b.low(first);
                            let y = b.high(first);
                            let value = if shape.components == 4 {
                                let second = b.channel(words, 1);
                                b.vec4(x, y, b.low(second), b.high(second))
                            } else {
                                b.vec2(x, y)
                            };
                            (ops.wg.replace)(access.value, value);
                        }
                    }
                }
                true
            });
        }
        left == 0
    }
}
