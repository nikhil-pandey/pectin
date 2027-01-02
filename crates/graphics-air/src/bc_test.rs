//! Expression graph comparison from tests/graphics/bc/parity.c at ed9a47f7.
//! Compare from the returned value so independent siblings can be emitted in
//! either order. The native Mesa workload also checks serialization order.
#![forbid(unsafe_code)]

mod bc;
mod bc_reference;

mod nir {
    use std::cell::{Cell, OnceCell};

    #[derive(Debug, PartialEq)]
    struct Node<'a> {
        operation: &'static str,
        width: u32,
        immediate: [u64; 3],
        inputs: [Option<Def<'a>>; 4],
    }

    #[derive(Debug, PartialEq, Clone, Copy)]
    pub(super) struct Def<'a>(&'a Node<'a>);

    struct Graph<'a> {
        count: Cell<usize>,
        nodes: [OnceCell<Node<'a>>; 256],
    }

    impl Graph<'_> {
        fn new() -> Self {
            Self {
                count: Cell::new(0),
                nodes: [const { OnceCell::new() }; 256],
            }
        }
    }

    #[derive(Clone, Copy)]
    pub(super) struct Builder<'a>(&'a Graph<'a>);

    macro_rules! unary {
        ($($name:ident),+) => {$(
            pub(super) fn $name(self, x: Def<'a>) -> Def<'a> {
                self.node(stringify!($name), x.0.width, &[], &[x])
            }
        )+};
    }

    macro_rules! binary {
        ($($name:ident),+) => {$(
            pub(super) fn $name(self, x: Def<'a>, y: Def<'a>) -> Def<'a> {
                self.node(stringify!($name), x.0.width, &[], &[x, y])
            }
        )+};
    }

    macro_rules! immediate {
        ($ty:ty, $($name:ident),+) => {$(
            pub(super) fn $name(self, x: Def<'a>, value: $ty) -> Def<'a> {
                self.node(stringify!($name), x.0.width, &[value as u64], &[x])
            }
        )+};
    }

    impl<'a> Builder<'a> {
        fn node(
            self,
            operation: &'static str,
            width: u32,
            values: &[u64],
            args: &[Def<'a>],
        ) -> Def<'a> {
            let mut immediate = [0; 3];
            immediate[..values.len()].copy_from_slice(values);
            let inputs = std::array::from_fn(|index| args.get(index).copied());
            let index = self.0.count.get();
            self.0.count.set(index + 1);
            let slot = &self.0.nodes[index];
            slot.set(Node {
                operation,
                width,
                immediate,
                inputs,
            })
            .unwrap();
            Def(slot.get().unwrap())
        }

        unary!(b2f32, u2f32, i2f32, inot);
        binary!(iand, ior, ishl, ushr, uge, ilt, fmax, fmul);
        immediate!(i64, iadd_imm, imul_imm);
        immediate!(u64, iand_imm, ieq_imm, uge_imm, ult_imm);
        immediate!(u32, ishl_imm, ushr_imm);

        pub(super) fn imm_false(self) -> Def<'a> {
            self.node("imm_false", 1, &[], &[])
        }

        pub(super) fn imm_float(self, x: f32) -> Def<'a> {
            self.node("imm_float", 1, &[f64::from(x).to_bits()], &[])
        }

        pub(super) fn imm_vec3(self, x: f32, y: f32, z: f32) -> Def<'a> {
            let values = [x, y, z].map(|value| f64::from(value).to_bits());
            self.node("imm_vec3", 3, &values, &[])
        }

        pub(super) fn fmul_imm(self, x: Def<'a>, value: f64) -> Def<'a> {
            self.node("fmul_imm", 1, &[value.to_bits()], &[x])
        }

        pub(super) fn isub_imm(self, value: u64, y: Def<'a>) -> Def<'a> {
            self.node("isub_imm", 1, &[value], &[y])
        }

        pub(super) fn channel(self, x: Def<'a>, index: u32) -> Def<'a> {
            assert!(index < x.0.width);
            self.node("channel", 1, &[index.into()], &[x])
        }

        pub(super) fn replicate3(self, x: Def<'a>) -> Def<'a> {
            assert_eq!(x.0.width, 1);
            self.node("replicate", 3, &[], &[x])
        }

        pub(super) fn ubitfield_extract_imm(self, x: Def<'a>, at: u32, bits: u32) -> Def<'a> {
            self.node("ubitfield_extract_imm", 1, &[at.into(), bits.into()], &[x])
        }

        pub(super) fn ibitfield_extract_imm(self, x: Def<'a>, at: u32, bits: u32) -> Def<'a> {
            self.node("ibitfield_extract_imm", 1, &[at.into(), bits.into()], &[x])
        }

        pub(super) fn insert_alpha(self, color: Def<'a>, alpha: Def<'a>) -> Def<'a> {
            assert_eq!((color.0.width, alpha.0.width), (4, 1));
            self.node("vector_insert", 4, &[3], &[color, alpha])
        }

        pub(super) fn bcsel(self, cond: Def<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
            self.node("bcsel", x.0.width, &[], &[cond, x, y])
        }

        pub(super) fn flrp(self, x: Def<'a>, y: Def<'a>, t: Def<'a>) -> Def<'a> {
            self.node("flrp", x.0.width, &[], &[x, y, t])
        }

        pub(super) fn vec3(self, x: Def<'a>, y: Def<'a>, z: Def<'a>) -> Def<'a> {
            self.node("vec", 3, &[], &[x, y, z])
        }

        pub(super) fn vec4(self, x: Def<'a>, y: Def<'a>, z: Def<'a>, w: Def<'a>) -> Def<'a> {
            self.node("vec4", 4, &[], &[x, y, z, w])
        }
    }

    #[test]
    fn expression_graphs() {
        for kind in 1..=5 {
            let inputs = Graph::new();
            let input = Builder(&inputs);
            let width = if matches!(kind, 1 | 4) { 2 } else { 4 };
            let block = input.node("block", width, &[], &[]);
            let x = input.node("x", 1, &[], &[]);
            let y = input.node("y", 1, &[], &[]);
            for &signed in if kind >= 4 {
                &[false, true][..]
            } else {
                &[false][..]
            } {
                let expected = Graph::new();
                let actual = Graph::new();
                let reference =
                    crate::bc_reference::reference(Builder(&expected), kind, signed, block, x, y);
                let result = crate::bc::texel(Builder(&actual), kind, signed, block, x, y);
                assert_eq!(result, reference, "BC{kind} signed={signed}");
                assert_eq!(actual.count.get(), expected.count.get());
            }
        }
    }
}
