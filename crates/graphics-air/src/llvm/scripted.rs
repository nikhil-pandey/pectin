//! Borrowed metadata and resource checks from tests/graphics/reflect/llvm.c.
//! Both workloads address records by index, including recursive struct types.
#![forbid(unsafe_code)]

use crate::storage::{OutOfMemory, Storage};
use core::cell::{Cell, RefCell};
use core::ffi::CStr;
use std::ffi::CString;
use std::rc::Rc;

#[derive(Clone, Copy, Default)]
pub(crate) struct Id(Option<usize>);

pub(crate) const NONE: Id = Id(None);

enum Record {
    Text(CString),
    Integer(i64),
    List(Vec<Id>),
    Function(&'static CStr),
    Expression(Id),
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Stages {
    pub vertex: Id,
    pub fragment: Id,
    pub kernel: Id,
    pub visible: Id,
    pub constants: Id,
}

#[derive(Default)]
pub(crate) struct Metadata(RefCell<Vec<Record>>);

impl Metadata {
    fn add(&self, value: Record) -> Id {
        let mut values = self.0.borrow_mut();
        let id = Id(Some(values.len()));
        values.push(value);
        id
    }

    pub(crate) fn text(&self, name: &CStr) -> Id {
        self.add(Record::Text(name.to_owned()))
    }

    pub(crate) fn integer(&self, n: i64) -> Id {
        self.add(Record::Integer(n))
    }

    pub(crate) fn function(&self, name: &'static CStr) -> Id {
        self.add(Record::Function(name))
    }

    pub(super) fn expression(&self, operand: Id) -> Id {
        self.add(Record::Expression(operand))
    }

    pub(crate) fn list(&self, operands: &[Id]) -> Id {
        self.add(Record::List(operands.to_vec()))
    }

    pub(crate) fn set_text(&self, id: Id, name: &CStr) {
        self.0.borrow_mut()[id.0.unwrap()] = Record::Text(name.to_owned());
    }

    pub(crate) fn set_integer(&self, id: Id, n: i64) {
        self.0.borrow_mut()[id.0.unwrap()] = Record::Integer(n);
    }

    pub(crate) fn set_list(&self, id: Id, operands: &[Id]) {
        self.0.borrow_mut()[id.0.unwrap()] = Record::List(operands.to_vec());
    }

    pub(crate) fn set_operand(&self, id: Id, index: usize, value: Id) {
        let mut values = self.0.borrow_mut();
        let Record::List(ref mut operands) = values[id.0.unwrap()] else {
            panic!("expected a metadata node");
        };
        operands[index] = value;
    }

    pub(crate) fn with(&self, stages: Stages, run: impl FnOnce()) {
        // Freeze all records for the complete comparison. Each test thread
        // owns a separate script, and both readers must release every handle.
        let mut records = self.0.borrow_mut();
        let script = Rc::new(Script {
            records: core::mem::take(&mut *records),
            stages,
            live: Cell::new(Live::None),
        });
        assert!(ACTIVE.replace(Some(script)).is_none());
        run();
        let script = ACTIVE.take().unwrap();
        assert_eq!(script.live.get(), Live::None);
        *records = Rc::into_inner(script)
            .expect("unreleased LLVM handle")
            .records;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Live {
    None,
    Context,
    Buffer,
    Module,
}

struct Script {
    records: Vec<Record>,
    stages: Stages,
    live: Cell<Live>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Rc<Script>>> = const { RefCell::new(None) };
}

pub(crate) struct Module {
    script: Rc<Script>,
    readable: bool,
}

impl Module {
    pub(super) fn open(bytes: &[u8], name: &CStr) -> Option<Self> {
        let script = ACTIVE.with_borrow(|active| Rc::clone(active.as_ref().unwrap()));
        assert_eq!(script.live.replace(Live::Context), Live::None);
        assert_eq!(name, c"air");
        assert_eq!(script.live.replace(Live::Buffer), Live::Context);
        Some(Self {
            script,
            readable: bytes == b"air",
        })
    }

    pub(super) fn parse_bitcode(&mut self) -> bool {
        assert_eq!(self.script.live.get(), Live::Buffer);
        if self.readable {
            self.script.live.set(Live::Module);
        }
        self.readable
    }

    pub(super) fn dispose_module(&mut self) {
        if self.readable {
            assert_eq!(self.script.live.replace(Live::Buffer), Live::Module);
        }
    }

    pub(super) fn dispose_buffer(&mut self) {
        assert_eq!(self.script.live.replace(Live::Context), Live::Buffer);
    }

    pub(super) fn dispose_context(&mut self) {
        assert_eq!(self.script.live.replace(Live::None), Live::Context);
    }

    pub(crate) fn named<'m, 'a>(
        &'m self,
        name: &CStr,
        storage: &'a Storage,
    ) -> Result<&'a [Value<'m>], OutOfMemory> {
        assert_eq!(self.script.live.get(), Live::Module);
        let stages = self.script.stages;
        let id = match name.to_bytes() {
            b"air.vertex" => stages.vertex,
            b"air.fragment" => stages.fragment,
            b"air.kernel" => stages.kernel,
            b"air.visible" => stages.visible,
            b"air.function_constants" => stages.constants,
            _ => panic!("unexpected named metadata {name:?}"),
        };
        let node = Value {
            records: &self.script.records,
            id,
        };
        assert!(!node.present() || node.is_node());
        node.operands(storage)
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Value<'m> {
    records: &'m [Record],
    id: Id,
}

impl<'m> Value<'m> {
    fn record_at(self) -> Option<&'m Record> {
        self.id.0.map(|i| &self.records[i])
    }

    pub(crate) fn present(self) -> bool {
        self.id.0.is_some()
    }

    pub(crate) fn is_node(self) -> bool {
        matches!(self.record_at(), Some(Record::List(_)))
    }

    fn list(self) -> &'m [Id] {
        match self.record_at() {
            Some(Record::List(ids)) => ids,
            _ => panic!("expected a metadata node"),
        }
    }

    pub(crate) fn count(self) -> usize {
        if self.is_node() { self.list().len() } else { 0 }
    }

    pub(super) fn copy_operands(self, output: &mut [Self]) {
        let ids = self.list();
        assert_eq!(output.len(), ids.len());
        for (slot, &id) in output.iter_mut().zip(ids) {
            *slot = Self {
                records: self.records,
                id,
            };
        }
    }

    pub(crate) fn string(self) -> Option<&'m [u8]> {
        match self.record_at()? {
            Record::Text(name) => Some(name.to_bytes()),
            _ => None,
        }
    }

    pub(super) fn integer(self) -> Option<i64> {
        match self.record_at()? {
            Record::Integer(n) => Some(*n),
            _ => None,
        }
    }

    pub(super) fn expression_operand(self) -> Option<Self> {
        match self.record_at()? {
            Record::Expression(operand) => Some(Self {
                id: *operand,
                ..self
            }),
            _ => None,
        }
    }

    pub(super) fn function(self) -> Option<&'m [u8]> {
        match self.record_at()? {
            Record::Function(name) => Some(name.to_bytes()),
            _ => None,
        }
    }
}
