//! Own the metadata for the LLVM test double in tests/graphics/reflect.
//! Indices allow a record to refer back to an enclosing type.

use core::cell::{Cell, RefCell};
use core::ffi::{CStr, c_char};
use core::mem::offset_of;
use core::ptr::null;

#[derive(Clone, Copy)]
pub(super) struct Id(usize);

pub(super) const NONE: Id = Id(usize::MAX);

enum Value {
    Text(&'static CStr),
    Integer(i64),
    List(Vec<Id>),
    Function(&'static CStr),
}

#[derive(Default)]
pub(super) struct Metadata(RefCell<Vec<Value>>);

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Record {
    kind: u32,
    name: *const c_char,
    number: i64,
    operands: *const *const Record,
    count: u32,
}

#[repr(C)]
struct Module {
    vertex: *const Record,
    fragment: *const Record,
    kernel: *const Record,
    visible: *const Record,
    constants: *const Record,
    live: i32,
}

const _: () = {
    assert!(size_of::<Record>() == 40 && align_of::<Record>() == 8);
    assert!(offset_of!(Record, kind) == 0 && offset_of!(Record, name) == 8);
    assert!(offset_of!(Record, number) == 16 && offset_of!(Record, operands) == 24);
    assert!(offset_of!(Record, count) == 32);
    assert!(size_of::<Module>() == 48 && align_of::<Module>() == 8);
    assert!(offset_of!(Module, visible) == 24 && offset_of!(Module, constants) == 32);
    assert!(offset_of!(Module, live) == 40);
};

// SAFETY: metadata.h declares this process-local test module. llvm.c checks
// that each call releases the module, bitcode buffer and context in order.
unsafe extern "C" {
    #[link_name = "module"]
    static mut MODULE: Module;
    safe fn check_cleanup();
}

impl Metadata {
    fn add(&self, value: Value) -> Id {
        let mut values = self.0.borrow_mut();
        let id = Id(values.len());
        values.push(value);
        id
    }

    pub(super) fn text(&self, name: &'static CStr) -> Id {
        self.add(Value::Text(name))
    }

    pub(super) fn integer(&self, n: i64) -> Id {
        self.add(Value::Integer(n))
    }

    pub(super) fn function(&self, name: &'static CStr) -> Id {
        self.add(Value::Function(name))
    }

    pub(super) fn list(&self, operands: &[Id]) -> Id {
        self.add(Value::List(operands.to_vec()))
    }

    pub(super) fn set_text(&self, id: Id, name: &'static CStr) {
        self.0.borrow_mut()[id.0] = Value::Text(name);
    }

    pub(super) fn set_integer(&self, id: Id, n: i64) {
        self.0.borrow_mut()[id.0] = Value::Integer(n);
    }

    pub(super) fn set_list(&self, id: Id, operands: &[Id]) {
        self.0.borrow_mut()[id.0] = Value::List(operands.to_vec());
    }

    pub(super) fn set_operand(&self, id: Id, index: usize, value: Id) {
        let mut values = self.0.borrow_mut();
        let Value::List(ref mut operands) = values[id.0] else {
            panic!("expected a metadata node");
        };
        operands[index] = value;
    }

    pub(super) fn with(&self, visible: Id, constants: Id, run: impl FnOnce()) {
        let values = self.0.borrow();
        let records = vec![Cell::new(Record::default()); values.len()];
        let pointer = |id: Id| -> *const Record {
            if id.0 == NONE.0 {
                null()
            } else {
                records[id.0].as_ptr()
            }
        };
        let mut operands = Vec::new();
        for (record, value) in records.iter().zip(&*values) {
            let mut raw = Record::default();
            match value {
                Value::Text(s) => raw.name = s.as_ptr(),
                Value::Integer(n) => {
                    raw.kind = 1;
                    raw.number = *n;
                }
                Value::List(ids) => {
                    let pointers: Vec<_> = ids.iter().copied().map(pointer).collect();
                    raw.kind = 2;
                    raw.operands = pointers.as_ptr();
                    raw.count = u32::try_from(pointers.len()).unwrap();
                    operands.push(pointers);
                }
                Value::Function(s) => {
                    raw.kind = 3;
                    raw.name = s.as_ptr();
                }
            }
            record.set(raw);
        }

        // SAFETY: This executable has a single test. Its synchronous LLVM
        // reads borrow the fixed record and operand arrays only inside run.
        unsafe {
            MODULE.visible = pointer(visible);
            MODULE.constants = pointer(constants);
        }
        run();
        check_cleanup();
        // SAFETY: No LLVM handles remain and the fixture is still exclusive.
        unsafe {
            MODULE.visible = null();
            MODULE.constants = null();
        }
    }
}
