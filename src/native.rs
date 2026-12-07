// Translated from GT4 Revisited src/gt4r/menu/native.h
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).

//! Objects of the program's own classes as the scripts see them (`menu::MFadeActor`, `main::game`, the contexts):
//! attributes with real values or accessors, and methods. A member that is not written is a recording stand-in
//! (`Vm::stub_uses` lists them), so a script goes on and what it asked for is known.

use crate::vm::{Args, Heap, R, Reference, Value, Variable, Vm};
use std::any::Any;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

pub type Read = Box<dyn Fn() -> Value>;
pub type Write = Box<dyn Fn(&mut Vm, &Value)>;

/// An attribute read and written through functions.
pub struct Accessor {
    read: RefCell<Option<Read>>,
    write: RefCell<Option<Write>>,
}

impl Accessor {
    /// `write` is none when the attribute cannot be assigned.
    pub fn new(read: impl Fn() -> Value + 'static, write: Option<Write>) -> Rc<Accessor> {
        Rc::new(Accessor { read: RefCell::new(Some(Box::new(read))), write: RefCell::new(write) })
    }

    pub fn read(&self) -> Value {
        self.read.borrow().as_ref().map_or(Value::Nil, |f| f())
    }
}

impl Reference for Accessor {
    fn get(&self, _vm: &mut Vm) -> R<Value> {
        Ok(self.read())
    }
    fn set(&self, vm: &mut Vm, v: &Value) -> R<()> {
        if let Some(w) = self.write.borrow().as_ref() {
            w(vm, v);
        }
        Ok(())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn clear(&self) {
        *self.read.borrow_mut() = None;
        *self.write.borrow_mut() = None;
    }
}

/// An object of one of the program's classes.
pub struct Object {
    /// Its class: "MFadeActor".
    pub label: String,
    pub fields: RefCell<BTreeMap<String, Rc<dyn Reference>>>,
}

impl Object {
    pub fn new(label: &str) -> Rc<Object> {
        Rc::new(Object { label: label.to_string(), fields: RefCell::new(BTreeMap::new()) })
    }

    /// A plain attribute.
    pub fn set(&self, name: &str, v: Value) {
        self.fields.borrow_mut().insert(name.to_string(), Variable::new(v));
    }

    pub fn get(&self, name: &str) -> Value {
        let cell = self.fields.borrow().get(name).cloned();
        let Some(cell) = cell else { return Value::Nil };
        if let Some(v) = cell.as_any().downcast_ref::<Variable>() {
            return v.get_value();
        }
        if let Some(a) = cell.as_any().downcast_ref::<Accessor>() {
            return a.read();
        }
        Value::Nil
    }

    pub fn number(&self, name: &str, fallback: f32) -> f32 {
        let v = self.get(name);
        if v.is_number() { v.as_float() } else { fallback }
    }

    pub fn method(&self, name: &str, f: impl Fn(&mut Vm, &Value, Args) -> R<Value> + 'static) {
        self.set(name, Vm::native(&format!("{}.{name}", self.label), f));
    }

    /// An attribute behind functions.
    pub fn property(&self, name: &str, read: impl Fn() -> Value + 'static, write: Option<Write>) {
        self.fields.borrow_mut().insert(name.to_string(), Accessor::new(read, write));
    }
}

impl Heap for Object {
    fn member(&self, vm: &mut Vm, _this: &Value, name: &str) -> R<Option<Rc<dyn Reference>>> {
        let known = self.fields.borrow().get(name).cloned();
        if let Some(cell) = known {
            return Ok(Some(cell));
        }
        if vm.probing() {
            return Ok(None);
        }
        let value = if vm.stub_natives { vm.make_stub(&format!("{}.{name}", self.label))? } else { Value::Nil };
        let cell: Rc<dyn Reference> = Variable::new(value);
        self.fields.borrow_mut().insert(name.to_string(), cell.clone());
        Ok(Some(cell))
    }
    fn describe(&self) -> String {
        format!("<{}>", self.label)
    }
    fn clear(&self) {
        let held = std::mem::take(&mut *self.fields.borrow_mut());
        for cell in held.values() {
            cell.clear();
        }
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

pub fn object_value(p: Rc<dyn Heap>) -> Value {
    Value::Object(p)
}

/// Arguments as numbers and text, with a fallback when missing or of another kind.
pub fn arg_number(a: Args, i: usize, fallback: f32) -> f32 {
    match a.get(i) {
        Some(v) if v.is_number() => v.as_float(),
        _ => fallback,
    }
}

pub fn arg_int(a: Args, i: usize, fallback: i32) -> i32 {
    match a.get(i) {
        Some(Value::Int(v)) => *v,
        Some(Value::Float(f)) => *f as i32,
        _ => fallback,
    }
}

pub fn arg_text(a: Args, i: usize, fallback: &str) -> String {
    match a.get(i) {
        Some(Value::Str(s)) => s.to_string(),
        _ => fallback.to_string(),
    }
}
