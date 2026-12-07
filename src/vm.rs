// Translated from GT4 Revisited src/gt4r/script/vm.{h,cpp}
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).
//
// The logic, the operators and the messages follow the original. The data model is Rust's: the original's shared pointers
// and virtual classes become `Rc`, `RefCell` and the `Heap`/`Reference` traits; a frame being run is taken out of its task,
// so the program's functions can call back into the interpreter without a borrow open; the task a call belongs to is
// reached by natives through `Vm::current` (the original's `current_`).

//! The script interpreter: runs the game's compiled scripts ([`crate::adc`]). The game's own classes the scripts drive
//! (`menu::MSound`, the widgets) are added as native modules; names nothing provides can stand in as recording stubs
//! (`stub_natives`), which is how the functions a script needs are listed.

use crate::adc::{Code, Operand, Script, op};
use crate::ee_float as ee;
use crate::float_text::print_double;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};

/// A script that cannot go on: a name that is not there, a call of something that is no function.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptError(pub String);

impl std::fmt::Display for ScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ScriptError {}

pub type R<T> = Result<T, ScriptError>;

pub fn script_error<T>(s: impl Into<String>) -> R<T> {
    Err(ScriptError(s.into()))
}

const MAX_DEPTH: usize = 200; // calls inside calls
const MAX_STUB_PATH: usize = 160; // a stand-in's name: longer ones answer nil

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Nil,
    Int,
    Float,
    String,
    Array,
    Object,
    Module,
    Function,
    Reference,
}

/// How a stand-in (Stub: a name of the program's nothing here provides) behaves, for the whole process.
///   Record: it answers anything with another stand-in and tests true; what was asked is counted (`Vm::stub_uses`). Play.
///   False:  as Record, but it tests false (`!` of it true): a check of how far a flow's path leans on stand-ins.
///   Fail:   reaching one is a ScriptError, unless the interpreter's `stub_allowed` lets its name through (those behave as
///           in Record). The checks' mode: a flow that runs clean took no step the program's own classes did not answer.
/// GT4R_STUBS=record|false|fail sets it at start (default record).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StubMode {
    Record,
    False,
    Fail,
}

thread_local! {
    static STUB_MODE: Cell<Option<StubMode>> = const { Cell::new(None) };
}

/// The mode for this thread (the interpreter is single-threaded): GT4R_STUBS at first, `set_stub_mode` after.
pub fn stub_mode() -> StubMode {
    STUB_MODE.with(|m| match m.get() {
        Some(v) => v,
        None => {
            let v = match std::env::var("GT4R_STUBS").as_deref() {
                Ok("false") => StubMode::False,
                Ok("fail") => StubMode::Fail,
                _ => StubMode::Record,
            };
            m.set(Some(v));
            v
        }
    })
}

pub fn set_stub_mode(mode: StubMode) {
    STUB_MODE.with(|m| m.set(Some(mode)));
}

pub type Args<'a> = &'a [Value];
pub type NativeFunction = Rc<dyn Fn(&mut Vm, &Value, Args) -> R<Value>>;
pub type Construct = Rc<dyn Fn(&mut Vm, Args) -> R<Value>>;
pub type AfterCall = Box<dyn FnOnce(&mut Vm, &Value) -> R<Value>>;
/// What a native runs when the wait it asked for is over.
pub type AfterWait = Box<dyn FnOnce(&mut Vm) -> R<()>>;
pub type WaitUntil = Box<dyn FnMut() -> bool>;
pub type StubAllowed = Rc<dyn Fn(&str) -> bool>;

#[derive(Clone, Default)]
pub enum Value {
    #[default]
    Nil,
    Int(i32),
    Float(f32),
    Str(Rc<String>),
    Array(Rc<RefCell<Vec<Value>>>),
    Object(Rc<dyn Heap>),
    /// A module or a class (or what is one: a widget keeps its module inside).
    Module(Rc<dyn Heap>),
    Function(Rc<Function>),
    Reference(Rc<dyn Reference>),
}

impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}({})", self.kind(), self.to_text())
    }
}

impl Value {
    pub fn integer(v: i32) -> Value {
        Value::Int(v)
    }
    pub fn number(v: f32) -> Value {
        Value::Float(v)
    }
    pub fn string(s: impl Into<String>) -> Value {
        Value::Str(Rc::new(s.into()))
    }
    pub fn array(items: Vec<Value>) -> Value {
        Value::Array(Rc::new(RefCell::new(items)))
    }
    pub fn module(m: Rc<Module>) -> Value {
        Value::Module(m)
    }

    pub fn kind(&self) -> Kind {
        match self {
            Value::Nil => Kind::Nil,
            Value::Int(_) => Kind::Int,
            Value::Float(_) => Kind::Float,
            Value::Str(_) => Kind::String,
            Value::Array(_) => Kind::Array,
            Value::Object(_) => Kind::Object,
            Value::Module(_) => Kind::Module,
            Value::Function(_) => Kind::Function,
            Value::Reference(_) => Kind::Reference,
        }
    }

    pub fn is_nil(&self) -> bool {
        matches!(self, Value::Nil)
    }

    pub fn is_number(&self) -> bool {
        matches!(self, Value::Int(_) | Value::Float(_))
    }

    /// As JUMP_ZERO, &&, || and ! test it: JUMP_ZERO, JUMP_NOT_ZERO, LOGICAL_AND and LOGICAL_OR ask the value its integer
    /// (0x31C858, ...): a float between -1 and 1, a text that does not start with a number and every value but a number or
    /// a text (an array, an object, a function) are false. (The program reads nil's through a null pointer; it is false
    /// here.) Nothing is known of a stand-in's value: it is true while play goes on (StubMode::Record), false for the
    /// check that asks (StubMode::False).
    pub fn truthy(&self) -> bool {
        if is_stub(self) { stub_mode() != StubMode::False } else { value_int(self) != 0 }
    }

    pub fn as_float(&self) -> f32 {
        match self {
            Value::Int(i) => *i as f32,
            Value::Float(f) => *f,
            _ => 0.0,
        }
    }

    /// Of a String; "" otherwise.
    pub fn as_string(&self) -> &str {
        match self {
            Value::Str(s) => s.as_str(),
            _ => "",
        }
    }

    /// As PRINT and string concatenation write it.
    pub fn to_text(&self) -> String {
        match self {
            Value::Nil => "nil".into(),
            Value::Int(i) => i.to_string(),
            // hFloat's toString (0x2F90B0): "%f" of the float made a double, as the program prints it
            Value::Float(f) => print_double("%", 'f', ee::F::raw(f.to_bits()).value()),
            Value::Str(s) => s.to_string(),
            Value::Array(a) => describe_array(a),
            Value::Object(h) | Value::Module(h) => h.describe(),
            Value::Function(f) => f.describe(),
            Value::Reference(_) => "<reference>".into(),
        }
    }

    /// Of an Array; None otherwise.
    pub fn items(&self) -> Option<&Rc<RefCell<Vec<Value>>>> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_function(&self) -> Option<Rc<Function>> {
        match self {
            Value::Function(f) => Some(f.clone()),
            _ => None,
        }
    }

    /// The module a Module value is (a widget's own module inside it).
    pub fn as_module(&self) -> Option<Rc<Module>> {
        match self {
            Value::Module(h) => h.module(),
            _ => None,
        }
    }

    /// What answers for the value as a heap thing: its members, whether it is callable.
    pub fn heap(&self) -> Option<Rc<dyn Heap>> {
        match self {
            Value::Object(h) | Value::Module(h) => Some(h.clone()),
            Value::Function(f) => Some(f.clone() as Rc<dyn Heap>),
            _ => None,
        }
    }

    /// The same thing: the same heap object (`a.p == b.p`).
    pub fn same(&self, o: &Value) -> bool {
        match (self, o) {
            (Value::Nil, Value::Nil) => true,
            (Value::Str(a), Value::Str(b)) => Rc::ptr_eq(a, b),
            (Value::Array(a), Value::Array(b)) => Rc::ptr_eq(a, b),
            (Value::Object(a), Value::Object(b)) | (Value::Module(a), Value::Module(b)) => {
                std::ptr::addr_eq(Rc::as_ptr(a), Rc::as_ptr(b))
            }
            (Value::Function(a), Value::Function(b)) => Rc::ptr_eq(a, b),
            (Value::Reference(a), Value::Reference(b)) => std::ptr::addr_eq(Rc::as_ptr(a), Rc::as_ptr(b)),
            _ => false,
        }
    }

    pub fn object_as<T: 'static>(&self) -> Option<&T> {
        match self {
            Value::Object(h) | Value::Module(h) => h.as_any().downcast_ref::<T>(),
            _ => None,
        }
    }
}

fn describe_array(a: &Rc<RefCell<Vec<Value>>>) -> String {
    let items = a.borrow();
    let mut s = String::from("[");
    for (i, v) in items.iter().enumerate() {
        if i != 0 {
            s.push_str(", ");
        }
        s.push_str(&v.to_text());
    }
    s.push(']');
    s
}

pub fn equal(a: &Value, b: &Value) -> bool {
    if a.is_number() && b.is_number() {
        return match (a, b) {
            (Value::Int(x), Value::Int(y)) => x == y,
            _ => a.as_float() == b.as_float(),
        };
    }
    if a.kind() != b.kind() {
        return false;
    }
    match (a, b) {
        (Value::Nil, _) => true,
        (Value::Str(x), Value::Str(y)) => x == y,
        _ => a.same(b),
    }
}

pub fn is_stub(v: &Value) -> bool {
    matches!(v, Value::Object(_)) && v.object_as::<Stub>().is_some()
}

/// The program's atof (0x5A2F70) and the double made a float: decimal only (no "0x", "inf" or "nan"): the longest start
/// that is a decimal number.
fn decimal_float(s: &str) -> f32 {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && (b[i] == b' ' || (9..=13).contains(&b[i])) {
        i += 1;
    }
    let from = i;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let mut digits = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return 0.0;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        if j == b.len() || !b[j].is_ascii_digit() {
            return 0.0; // an "e" with no digits: nothing
        }
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        i = j;
    }
    // The double made a float by the program's own conversion (0x57FA48): chopped, the exponent 255 an ordinary one.
    let d: f64 = s[from..i].parse().unwrap_or(0.0);
    f32::from_bits(ee::from_double(d, ee::Round::Chop, None))
}

/// fmodf (0x57D788) on the EE's floats: x when |x| < |y| (as the FPU compares), a zero of x's sign when y is 0, else the
/// exact remainder of the two mantissas (the exponent 255 an ordinary one).
fn ee_fmod(a: u32, b: u32) -> u32 {
    let sign = a & 0x8000_0000;
    let (ax, bx) = (a & 0x7FFF_FFFF, b & 0x7FFF_FFFF);
    if ee::fast::key(ax) < ee::fast::key(bx) {
        return a;
    }
    let (eb, ea) = ((bx >> 23) as i32, (ax >> 23) as i32);
    if eb == 0 {
        return sign;
    }
    let mb = (bx & 0x7F_FFFF) | 0x80_0000;
    let mut r = (ax & 0x7F_FFFF) | 0x80_0000;
    if r >= mb {
        r -= mb;
    }
    let mut n = ea - eb;
    while n > 0 {
        r <<= 1;
        if r >= mb {
            r -= mb;
        }
        n -= 1;
    }
    if r == 0 {
        return sign;
    }
    let mut e = eb;
    while r < 0x80_0000 {
        r <<= 1;
        e -= 1;
    }
    if e <= 0 {
        return sign;
    }
    sign | ((e as u32) << 23) | (r & 0x7F_FFFF)
}

/// C's strtol, base 10, as the program's strtol: the leading digits after blanks and a sign (64 bits, saturating).
fn strtol10(s: &str) -> i64 {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && (b[i] == b' ' || (9..=13).contains(&b[i])) {
        i += 1;
    }
    let neg = i < b.len() && b[i] == b'-';
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        i += 1;
    }
    let mut v: i64 = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        v = v.saturating_mul(10).saturating_add((b[i] - b'0') as i64);
        i += 1;
    }
    if neg { -v } else { v }
}

/// The integer and the float every value gives the program's operators and tests (its value classes' vtable slots 11 and
/// 12, US v1.01): an int's own, a float's truncated (the EE's cvt.w.s) or converted, a string's strtol base 10 / atof; any
/// other value's 0.
pub fn value_int(v: &Value) -> i32 {
    match v {
        Value::Int(i) => *i,                              // hInt 0x2FE260
        Value::Float(f) => ee::fast::to_int(f.to_bits()), // hFloat 0x2F9340: cvt.w.s
        Value::Str(s) => strtol10(s) as i32,              // hString 0x314A40
        _ => 0,                                           // hObject 0x30B3F8
    }
}

pub fn value_float(v: &Value) -> f32 {
    match v {
        Value::Int(i) => f32::from_bits(ee::fast::from_int(*i)), // hInt 0x2FE268: cvt.s.w
        Value::Float(f) => *f,
        Value::Str(s) => decimal_float(s), // hString 0x314A88: atof, to a float
        _ => 0.0,                          // hObject 0x30B400
    }
}

/// A heap thing a script can reach members of and perhaps call.
pub trait Heap: Any {
    /// A member by name, as something to read and assign; None when there is none. `this` is the value it is asked of (a
    /// method found this way is bound to it).
    fn member(&self, _vm: &mut Vm, _this: &Value, _name: &str) -> R<Option<Rc<dyn Reference>>> {
        Ok(None)
    }
    /// value["name"]: the member, where a value answers differently for a name that is not there (a widget without that
    /// child gives nil).
    fn element(&self, vm: &mut Vm, this: &Value, name: &str) -> R<Option<Rc<dyn Reference>>> {
        self.member(vm, this, name)
    }
    /// value.name: the member, where `.` and `::` name different things (a scale bar's state `popup` and its child of that
    /// name).
    fn dotted(&self, vm: &mut Vm, this: &Value, name: &str) -> R<Option<Rc<dyn Reference>>> {
        self.member(vm, this, name)
    }
    fn callable(&self) -> bool {
        false
    }
    fn call(&self, _vm: &mut Vm, _args: Args) -> R<Value> {
        script_error(format!("not a function: {}", self.describe()))
    }
    fn describe(&self) -> String;
    /// Drops what it holds (the interpreter's teardown).
    fn clear(&self) {}
    fn as_any(&self) -> &dyn Any;
    /// The module it is, or has inside (what a class that derives from Module is in the original).
    fn module(&self) -> Option<Rc<Module>> {
        None
    }
}

/// What VARIABLE_PUSH, ATTRIBUTE_PUSH and `[]` leave on the stack: EVAL reads it, ASSIGN writes it.
pub trait Reference: Any {
    fn get(&self, vm: &mut Vm) -> R<Value>;
    fn set(&self, vm: &mut Vm, v: &Value) -> R<()>;
    fn as_any(&self) -> &dyn Any;
    fn clear(&self) {}
}

pub fn deref(vm: &mut Vm, mut v: Value) -> R<Value> {
    while let Value::Reference(r) = &v {
        let r = r.clone();
        v = r.get(vm)?;
    }
    Ok(v)
}

pub fn reference(r: Rc<dyn Reference>) -> Value {
    Value::Reference(r)
}

pub struct Variable {
    pub value: RefCell<Value>,
}

impl Variable {
    pub fn new(v: Value) -> Rc<Variable> {
        Rc::new(Variable { value: RefCell::new(v) })
    }
    pub fn get_value(&self) -> Value {
        self.value.borrow().clone()
    }
    pub fn set_value(&self, v: Value) {
        *self.value.borrow_mut() = v;
    }
}

impl Reference for Variable {
    fn get(&self, _vm: &mut Vm) -> R<Value> {
        Ok(self.get_value())
    }
    fn set(&self, _vm: &mut Vm, v: &Value) -> R<()> {
        self.set_value(v.clone());
        Ok(())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn clear(&self) {
        self.set_value(Value::Nil);
    }
}

/// A variable given as it is, not its value (`f(result)` where f assigns `*result`; the compiled code pushes the variable
/// and leaves the EVAL out): a value that stands for the variable. Read, it gives the variable's value; assigned through,
/// it sets the variable.
struct Pointer {
    to: Rc<dyn Reference>,
}

impl Reference for Pointer {
    fn get(&self, vm: &mut Vm) -> R<Value> {
        self.to.get(vm)
    }
    fn set(&self, vm: &mut Vm, v: &Value) -> R<()> {
        self.to.set(vm, v)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn is_pointer(v: &Value) -> bool {
    matches!(v, Value::Reference(r) if r.as_any().is::<Pointer>())
}

fn is_variable(r: &Rc<dyn Reference>) -> bool {
    r.as_any().is::<Variable>()
}

/// What a value pushed without EVAL is as an argument or as the right side of an assignment: a variable becomes a pointer
/// to it, a pointer stays, anything else is read.
fn keep_variable(vm: &mut Vm, v: Value) -> R<Value> {
    let Value::Reference(r) = &v else { return Ok(v) };
    if is_pointer(&v) {
        return Ok(v);
    }
    if let Some(cell) = r.as_any().downcast_ref::<Variable>() {
        let held = cell.get_value();
        if is_pointer(&held) {
            return Ok(held); // a pointer handed on
        }
        return Ok(reference(Rc::new(Pointer { to: r.clone() })));
    }
    deref(vm, v)
}

/// An array's element.
struct Element {
    array: Rc<RefCell<Vec<Value>>>,
    index: i32,
}

impl Reference for Element {
    fn get(&self, _vm: &mut Vm) -> R<Value> {
        let a = self.array.borrow();
        if self.index < 0 || self.index as usize >= a.len() {
            return script_error(format!("index {} outside an array of {}", self.index, a.len()));
        }
        Ok(a[self.index as usize].clone())
    }
    fn set(&self, _vm: &mut Vm, v: &Value) -> R<()> {
        if self.index < 0 {
            return script_error(format!("index {} outside an array", self.index));
        }
        let mut a = self.array.borrow_mut();
        if self.index as usize >= a.len() {
            a.resize(self.index as usize + 1, Value::Nil); // assigning past the end grows it
        }
        a[self.index as usize] = v.clone();
        Ok(())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A module, or a class (a module that makes objects).
pub struct Module {
    /// Both can change: a widget is renamed and moved to another parent.
    pub name: RefCell<String>,
    pub parent: RefCell<Weak<Module>>,
    me: Weak<Module>,
    pub is_class: Cell<bool>,
    /// A class's.
    pub base: RefCell<Option<Rc<Module>>>,
    /// A class's ATTRIBUTE_DEFINEs.
    pub attributes: RefCell<Vec<String>>,
    pub members: RefCell<BTreeMap<String, Rc<Variable>>>,
    /// IMPORT in its body: names its functions reach too.
    pub imported: RefCell<BTreeMap<String, Rc<dyn Reference>>>,
    /// A native module nothing provides: any name asked of it is a stub.
    pub stubbed: Cell<bool>,
    /// A native class's objects (None: plain script objects).
    pub construct: RefCell<Option<Construct>>,
}

impl Module {
    pub fn new(name: &str, parent: Option<&Rc<Module>>, is_class: bool) -> Rc<Module> {
        Rc::new_cyclic(|me| Module {
            name: RefCell::new(name.to_string()),
            parent: RefCell::new(parent.map(Rc::downgrade).unwrap_or_default()),
            me: me.clone(),
            is_class: Cell::new(is_class),
            base: RefCell::new(None),
            attributes: RefCell::new(Vec::new()),
            members: RefCell::new(BTreeMap::new()),
            imported: RefCell::new(BTreeMap::new()),
            stubbed: Cell::new(false),
            construct: RefCell::new(None),
        })
    }

    pub fn rc(&self) -> Rc<Module> {
        self.me.upgrade().expect("a module is alive while it is used")
    }

    /// Its own, then its bases'.
    pub fn find(&self, name: &str) -> Option<Rc<Variable>> {
        if let Some(c) = self.members.borrow().get(name) {
            return Some(c.clone());
        }
        let mut b = self.base.borrow().clone();
        while let Some(m) = b {
            if let Some(c) = m.members.borrow().get(name) {
                return Some(c.clone());
            }
            b = m.base.borrow().clone();
        }
        None
    }

    pub fn define(&self, name: &str, v: Value) -> Rc<Variable> {
        let cell =
            self.members.borrow_mut().entry(name.to_string()).or_insert_with(|| Variable::new(Value::Nil)).clone();
        cell.set_value(v);
        cell
    }

    /// "BootProject::MovieRoot".
    pub fn path(&self) -> String {
        let up = self.parent.borrow().upgrade();
        match up {
            // the root's own name is left off
            Some(up) if up.parent.borrow().upgrade().is_some() => format!("{}::{}", up.path(), self.name.borrow()),
            _ => self.name.borrow().clone(),
        }
    }

    /// Its objects are the program's (it or a base has `construct`).
    pub fn native_class(&self) -> bool {
        self.construct_of().is_some()
    }

    fn construct_of(&self) -> Option<Construct> {
        if let Some(c) = self.construct.borrow().as_ref() {
            return Some(c.clone());
        }
        let mut b = self.base.borrow().clone();
        while let Some(m) = b {
            if let Some(c) = m.construct.borrow().as_ref() {
                return Some(c.clone());
            }
            b = m.base.borrow().clone();
        }
        None
    }

    /// A script class's object, its attributes nil, before __init__.
    pub fn make_object(&self) -> Value {
        let mut chain = vec![self.rc()];
        let mut b = self.base.borrow().clone();
        while let Some(m) = b {
            b = m.base.borrow().clone();
            chain.push(m);
        }
        let mut attributes = BTreeMap::new();
        for m in chain.iter().rev() {
            for a in m.attributes.borrow().iter() {
                attributes.insert(a.clone(), Variable::new(Value::Nil));
            }
        }
        Value::Object(Rc::new(Instance { cls: self.rc(), attributes: RefCell::new(attributes) }))
    }
}

impl Heap for Module {
    fn member(&self, vm: &mut Vm, this: &Value, n: &str) -> R<Option<Rc<dyn Reference>>> {
        if let Some(cell) = self.find(n) {
            return Ok(Some(cell));
        }
        if let Some(r) = vm.builtin_member(this, n)? {
            return Ok(Some(r));
        }
        // (Named from its module: "menu::MGame::setLoadingMode"; a name of the root's, alone.)
        if (self.stubbed.get() || vm.stub_natives) && !vm.probing() {
            let prefix =
                if std::ptr::eq(self, Rc::as_ptr(vm.root())) { String::new() } else { format!("{}::", self.path()) };
            let stub = vm.make_stub(&format!("{prefix}{n}"))?;
            return Ok(Some(self.define(n, stub)));
        }
        Ok(None)
    }
    fn callable(&self) -> bool {
        self.is_class.get()
    }
    fn call(&self, vm: &mut Vm, args: Args) -> R<Value> {
        if !self.is_class.get() {
            return script_error(format!("not a class: {}", self.path()));
        }
        if let Some(construct) = self.construct_of() {
            return construct(vm, args);
        }
        let this = self.make_object();
        if let Some(init) = self.find("__init__")
            && let Some(f) = init.get_value().as_function()
        {
            vm.invoke(&f, &this, args)?;
        }
        Ok(this)
    }
    fn describe(&self) -> String {
        format!("<{} {}>", if self.is_class.get() { "class" } else { "module" }, self.path())
    }
    fn clear(&self) {
        let held = std::mem::take(&mut *self.members.borrow_mut());
        self.imported.borrow_mut().clear();
        *self.base.borrow_mut() = None;
        *self.construct.borrow_mut() = None;
        for cell in held.values() {
            cell.clear();
        }
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn module(&self) -> Option<Rc<Module>> {
        Some(self.rc())
    }
}

/// An object of a script class.
pub struct Instance {
    pub cls: Rc<Module>,
    pub attributes: RefCell<BTreeMap<String, Rc<Variable>>>,
}

impl Heap for Instance {
    fn member(&self, _vm: &mut Vm, this: &Value, n: &str) -> R<Option<Rc<dyn Reference>>> {
        if let Some(c) = self.attributes.borrow().get(n) {
            return Ok(Some(c.clone()));
        }
        let Some(cell) = self.cls.find(n) else { return Ok(None) };
        if let Some(f) = cell.get_value().as_function()
            && f.method
        {
            // a method, bound to this object
            let mut bound = (*f).clone();
            bound.self_ = this.clone();
            return Ok(Some(Variable::new(Value::Function(Rc::new(bound)))));
        }
        Ok(Some(cell))
    }
    fn describe(&self) -> String {
        format!("<{} object>", self.cls.path())
    }
    fn clear(&self) {
        self.attributes.borrow_mut().clear();
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A script function or method, or one of the program's; `self_` when it is bound to an object.
#[derive(Clone)]
pub struct Function {
    pub name: String,
    /// A script's.
    pub code: Option<Rc<Code>>,
    /// Where it was defined.
    pub scope: Option<Rc<Module>>,
    pub method: bool,
    pub native: Option<NativeFunction>,
    pub self_: Value,
}

impl Heap for Function {
    fn callable(&self) -> bool {
        true
    }
    fn call(&self, vm: &mut Vm, args: Args) -> R<Value> {
        match &self.native {
            Some(n) => {
                let n = n.clone();
                n(vm, &self.self_, args)
            }
            None => vm.invoke(self, &self.self_.clone(), args),
        }
    }
    fn describe(&self) -> String {
        format!("<function {}>", self.name)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A stand-in for something of the program's that is not written yet: any member of it is another, calling it gives
/// another, and the interpreter counts what was asked of it.
pub struct Stub {
    pub path: String,
    pub members: RefCell<BTreeMap<String, Rc<Variable>>>,
}

impl Heap for Stub {
    fn member(&self, vm: &mut Vm, _this: &Value, n: &str) -> R<Option<Rc<dyn Reference>>> {
        if let Some(c) = self.members.borrow().get(n) {
            return Ok(Some(c.clone()));
        }
        // A chain of stand-ins ends in nil, so a walk along one (widget.first, .next, .next, ...) ends.
        let v = if self.path.len() > MAX_STUB_PATH { Value::Nil } else { vm.make_stub(&format!("{}.{n}", self.path))? };
        let cell = Variable::new(v);
        self.members.borrow_mut().insert(n.to_string(), cell.clone());
        Ok(Some(cell))
    }
    fn callable(&self) -> bool {
        true
    }
    fn call(&self, vm: &mut Vm, _args: Args) -> R<Value> {
        vm.note_stub(&format!("{}()", self.path))?;
        let existing = self.members.borrow().get("()").cloned();
        let cell = match existing {
            Some(c) => c,
            None => {
                let v = if self.path.len() > MAX_STUB_PATH {
                    Value::Nil
                } else {
                    vm.make_stub(&format!("{}()", self.path))?
                };
                let cell = Variable::new(v);
                self.members.borrow_mut().insert("()".to_string(), cell.clone());
                cell
            }
        };
        Ok(cell.get_value())
    }
    fn describe(&self) -> String {
        format!("<stub {}>", self.path)
    }
    fn clear(&self) {
        self.members.borrow_mut().clear();
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

// ---------------------------------------------------------------------------------------------
// The built-in methods. Their names are the program's (the tables its classes register); what each does is written from how
// the scripts use them.
// ---------------------------------------------------------------------------------------------

fn method(name: &str, this: &Value, f: impl Fn(&mut Vm, &Value, Args) -> R<Value> + 'static) -> Rc<dyn Reference> {
    let mut func = Vm::native_function(name, Rc::new(f));
    func.self_ = this.clone();
    Variable::new(Value::Function(Rc::new(func)))
}

fn int_arg(a: Args, i: usize, fallback: i32) -> i32 {
    match a.get(i) {
        Some(Value::Int(v)) => *v,
        Some(Value::Float(f)) => *f as i32,
        _ => fallback,
    }
}

/// A printf conversion's flags, width and precision.
#[derive(Default)]
struct Spec {
    left: bool,
    plus: bool,
    space: bool,
    alt: bool,
    zero: bool,
    width: usize,
    precision: Option<usize>,
}

fn parse_spec(spec: &str) -> Spec {
    let b = spec.as_bytes();
    let mut s = Spec::default();
    let mut i = usize::from(b.first() == Some(&b'%'));
    while i < b.len() {
        match b[i] {
            b'-' => s.left = true,
            b'+' => s.plus = true,
            b' ' => s.space = true,
            b'#' => s.alt = true,
            b'0' => s.zero = true,
            _ => break,
        }
        i += 1;
    }
    while i < b.len() && b[i].is_ascii_digit() {
        s.width = s.width * 10 + (b[i] - b'0') as usize;
        i += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let mut p = 0usize;
        while i < b.len() && b[i].is_ascii_digit() {
            p = p * 10 + (b[i] - b'0') as usize;
            i += 1;
        }
        s.precision = Some(p);
    }
    s
}

/// C's snprintf for d i u x X c of an int.
fn c_format_int(spec: &str, conv: char, v: i32) -> String {
    let s = parse_spec(spec);
    if conv == 'c' {
        let mut out = String::new();
        let c = (v as u8) as char;
        let pad = s.width.saturating_sub(1);
        if !s.left {
            out.extend(std::iter::repeat_n(' ', pad));
        }
        out.push(c);
        if s.left {
            out.extend(std::iter::repeat_n(' ', pad));
        }
        return out;
    }
    let (mut sign, mut digits) = match conv {
        'd' | 'i' => (
            if v < 0 {
                "-"
            } else if s.plus {
                "+"
            } else if s.space {
                " "
            } else {
                ""
            }
            .to_string(),
            v.unsigned_abs().to_string(),
        ),
        'u' => (String::new(), (v as u32).to_string()),
        'x' => (String::new(), format!("{:x}", v as u32)),
        _ => (String::new(), format!("{:X}", v as u32)),
    };
    if let Some(p) = s.precision {
        if p == 0 && v == 0 {
            digits.clear();
        }
        while digits.len() < p {
            digits.insert(0, '0');
        }
    }
    if s.alt && (conv == 'x' || conv == 'X') && v != 0 {
        sign.push_str(if conv == 'x' { "0x" } else { "0X" });
    }
    let len = sign.len() + digits.len();
    let pad = s.width.saturating_sub(len);
    if s.left {
        format!("{sign}{digits}{}", " ".repeat(pad))
    } else if s.zero && s.precision.is_none() {
        format!("{sign}{}{digits}", "0".repeat(pad))
    } else {
        format!("{}{sign}{digits}", " ".repeat(pad))
    }
}

/// C's snprintf for s.
fn c_format_str(spec: &str, v: &str) -> String {
    let s = parse_spec(spec);
    let bytes = v.as_bytes();
    let cut = s.precision.map_or(bytes.len(), |p| p.min(bytes.len()));
    let text = String::from_utf8_lossy(&bytes[..cut]).into_owned();
    let pad = s.width.saturating_sub(text.len());
    if s.left { format!("{text}{}", " ".repeat(pad)) } else { format!("{}{text}", " ".repeat(pad)) }
}

/// "%d of %s".format(3, "x"): C's conversions, an argument each, and the program's own "%.2t": a whole number written with
/// a point before its last two digits (1234: "12.34").
fn format_text(f: &str, args: Args) -> String {
    let fb = f.as_bytes();
    let mut out: Vec<u8> = Vec::new();
    let mut next = 0usize;
    let mut i = 0usize;
    while i < fb.len() {
        if fb[i] != b'%' {
            out.push(fb[i]);
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < fb.len() && b"-+ #0123456789.l".contains(&fb[j]) {
            j += 1;
        }
        if j >= fb.len() {
            break;
        }
        let c = fb[j] as char;
        let spec: String = String::from_utf8_lossy(&fb[i..j]).chars().filter(|&ch| ch != 'l').collect();
        let v = args.get(next).cloned().unwrap_or(Value::Nil);
        if c == '%' {
            out.push(b'%');
        } else if "diuxXc".contains(c) {
            let n = match &v {
                Value::Float(x) => *x as i32,
                Value::Int(x) => *x,
                _ => 0,
            };
            out.extend(c_format_int(&spec, c, n).bytes());
            next += 1;
        } else if "feEgG".contains(c) {
            out.extend(print_double(&spec, c, ee::F::raw(v.as_float().to_bits()).value()).bytes());
            next += 1;
        } else if c == 't' {
            let places = spec.find('.').map_or(0usize, |d| {
                spec[d + 1..].bytes().take_while(u8::is_ascii_digit).fold(0usize, |a, b| a * 10 + (b - b'0') as usize)
            });
            let n: i64 = match &v {
                Value::Float(x) => *x as i64,
                Value::Int(x) => *x as i64,
                _ => 0,
            };
            let mut digits = n.unsigned_abs().to_string();
            if places > 0 {
                if digits.len() <= places {
                    digits.insert_str(0, &"0".repeat(places + 1 - digits.len()));
                }
                digits.insert(digits.len() - places, '.');
            }
            out.extend(format!("{}{}", if n < 0 { "-" } else { "" }, digits).bytes());
            next += 1;
        } else if c == 's' {
            out.extend(c_format_str(&spec, &v.to_text()).bytes());
            next += 1;
        } else {
            out.extend_from_slice(&fb[i..=j]);
        }
        i = j + 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// Every value's: toString, toInt, toFloat.
fn value_method(this: &Value, name: &str) -> Option<Rc<dyn Reference>> {
    match name {
        "toString" => Some(method("toString", this, |_, v, _| Ok(Value::string(v.to_text())))),
        // A string's: decimal, as atoi (hString's 0x314A40 -> 0x5A2F88: strtol base 10), so "0008" is 8.
        "toInt" => Some(method("toInt", this, |_, v, _| Ok(Value::Int(value_int(v))))),
        "toFloat" => Some(method("toFloat", this, |_, v, _| Ok(Value::Float(value_float(v))))),
        _ => None,
    }
}

fn bytes_to_value(b: &[u8]) -> Value {
    Value::string(String::from_utf8_lossy(b).into_owned())
}

fn find_bytes(h: &[u8], n: &[u8], from: usize) -> Option<usize> {
    if from > h.len() {
        return None;
    }
    if n.is_empty() {
        return Some(from);
    }
    h[from..].windows(n.len()).position(|w| w == n).map(|p| p + from)
}

fn string_method(this: &Value, name: &str) -> Option<Rc<dyn Reference>> {
    match name {
        "size" => Some(Variable::new(Value::Int(this.as_string().len() as i32))),
        "value" => Some(Variable::new(this.clone())),
        // a character's code
        "at" => Some(method("at", this, |_, s, a| {
            let i = int_arg(a, 0, 0);
            let t = s.as_string().as_bytes();
            Ok(Value::Int(if i >= 0 && (i as usize) < t.len() { t[i as usize] as i32 } else { 0 }))
        })),
        // from, length
        "substr" => Some(method("substr", this, |_, s, a| {
            let t = s.as_string().as_bytes();
            let from = (int_arg(a, 0, 0).max(0) as usize).min(t.len());
            Ok(if a.len() > 1 {
                let len = int_arg(a, 1, 0).max(0) as usize;
                bytes_to_value(&t[from..(from + len).min(t.len())])
            } else {
                bytes_to_value(&t[from..])
            })
        })),
        "split" => Some(method("split", this, |_, s, a| {
            let t = s.as_string().as_bytes();
            let sep = if a.is_empty() { " ".to_string() } else { a[0].to_text() };
            let sep = sep.as_bytes();
            let mut parts = Vec::new();
            let mut at = 0usize;
            loop {
                let end = if sep.is_empty() { None } else { find_bytes(t, sep, at) };
                match end {
                    Some(e) => {
                        parts.push(bytes_to_value(&t[at..e]));
                        at = e + sep.len();
                    }
                    None => {
                        parts.push(bytes_to_value(&t[at..]));
                        break;
                    }
                }
            }
            Ok(Value::array(parts))
        })),
        "format" => Some(method("format", this, |_, s, a| Ok(Value::string(format_text(s.as_string(), a))))),
        // build(args...): each "{n}" is the n-th argument as text (the program splits the text at "{" and "}", 0x315B78; a
        // mark with no such argument is left as it is).
        "build" => Some(method("build", this, |_, s, a| {
            let t = s.as_string().as_bytes();
            let mut out: Vec<u8> = Vec::new();
            let mut at = 0usize;
            while let Some(open) = find_bytes(t, b"{", at) {
                let Some(close) = find_bytes(t, b"}", open) else { break };
                let n = &t[open + 1..close];
                let digits = !n.is_empty() && n.iter().all(u8::is_ascii_digit);
                out.extend_from_slice(&t[at..open]);
                let index =
                    if digits { std::str::from_utf8(n).ok().and_then(|x| x.parse::<usize>().ok()) } else { None };
                match index.filter(|&k| k < a.len()) {
                    Some(k) => out.extend(a[k].to_text().bytes()),
                    None => out.extend_from_slice(&t[open..=close]),
                }
                at = close + 1;
            }
            out.extend_from_slice(&t[at..]);
            Ok(bytes_to_value(&out))
        })),
        "upcase" => Some(method("upcase", this, |_, s, _| Ok(Value::string(s.as_string().to_ascii_uppercase())))),
        "downcase" => Some(method("downcase", this, |_, s, _| Ok(Value::string(s.as_string().to_ascii_lowercase())))),
        _ => None,
    }
}

/// A stable sort by "x before y", which may call into the interpreter (a merge sort: the comparison can fail).
fn stable_sort(v: Vec<Value>, less: &mut dyn FnMut(&Value, &Value) -> R<bool>) -> R<Vec<Value>> {
    if v.len() <= 1 {
        return Ok(v);
    }
    let mut left = v;
    let right = left.split_off(left.len() / 2);
    let left = stable_sort(left, less)?;
    let right = stable_sort(right, less)?;
    let mut out = Vec::with_capacity(left.len() + right.len());
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        if less(&right[j], &left[i])? {
            out.push(right[j].clone());
            j += 1;
        } else {
            out.push(left[i].clone());
            i += 1;
        }
    }
    out.extend_from_slice(&left[i..]);
    out.extend_from_slice(&right[j..]);
    Ok(out)
}

fn array_of(v: &Value) -> Rc<RefCell<Vec<Value>>> {
    v.items().cloned().unwrap_or_default()
}

fn array_method(this: &Value, name: &str) -> Option<Rc<dyn Reference>> {
    match name {
        "size" => Some(Variable::new(Value::Int(array_of(this).borrow().len() as i32))),
        "push" => Some(method("push", this, |_, s, a| {
            array_of(s).borrow_mut().extend(a.iter().cloned());
            Ok(Value::Nil)
        })),
        "pop" => Some(method("pop", this, |_, s, _| Ok(array_of(s).borrow_mut().pop().unwrap_or(Value::Nil)))),
        "shift" => Some(method("shift", this, |_, s, _| {
            let items = array_of(s);
            let mut items = items.borrow_mut();
            Ok(if items.is_empty() { Value::Nil } else { items.remove(0) })
        })),
        "unshift" => Some(method("unshift", this, |_, s, a| {
            let items = array_of(s);
            items.borrow_mut().splice(0..0, a.iter().cloned());
            Ok(Value::Nil)
        })),
        // the element at an index
        "erase" => Some(method("erase", this, |_, s, a| {
            let i = int_arg(a, 0, -1);
            let items = array_of(s);
            let mut items = items.borrow_mut();
            if i >= 0 && (i as usize) < items.len() {
                items.remove(i as usize);
            }
            Ok(Value::Nil)
        })),
        "join" => Some(method("join", this, |_, s, a| {
            let sep = if a.is_empty() { String::new() } else { a[0].to_text() };
            let items = array_of(s);
            let parts: Vec<String> = items.borrow().iter().map(Value::to_text).collect();
            Ok(Value::string(parts.join(&sep)))
        })),
        // a value's index in the sorted array, -1 when it is not there (Prologue's scripts)
        "bsearch" => Some(method("bsearch", this, |vm, s, a| {
            if a.is_empty() {
                return Ok(Value::Int(-1));
            }
            let v = array_of(s).borrow().clone();
            let (mut lo, mut hi) = (0usize, v.len());
            while lo < hi {
                let mid = (lo + hi) / 2;
                if vm.binary("<", &v[mid], &a[0])?.truthy() {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            let found = lo < v.len() && vm.binary("==", &v[lo], &a[0])?.truthy();
            Ok(Value::Int(if found { lo as i32 } else { -1 }))
        })),
        // by a compare function's "a before b", or by value
        "sort" => Some(method("sort", this, |vm, s, a| {
            let v = array_of(s).borrow().clone();
            let by = a.first().cloned().unwrap_or(Value::Nil);
            let has_by = by.heap().is_some();
            let sorted = stable_sort(v, &mut |x, y| {
                if has_by {
                    Ok(vm.call(&by, &[x.clone(), y.clone()])?.truthy())
                } else {
                    Ok(vm.binary("<", x, y)?.truthy())
                }
            })?;
            *array_of(s).borrow_mut() = sorted;
            Ok(Value::Nil)
        })),
        _ => None,
    }
}

fn module_method(this: &Value, name: &str) -> Option<Rc<dyn Reference>> {
    fn module(v: &Value) -> Rc<Module> {
        v.as_module().expect("a module value has a module")
    }
    match name {
        "name" => Some(Variable::new(Value::string(module(this).name.borrow().clone()))),
        "defined" => Some(method("defined", this, |_, m, a| {
            Ok(Value::Int((!a.is_empty() && module(m).find(&a[0].to_text()).is_some()) as i32))
        })),
        // a name and its value
        "defineStatic" => Some(method("defineStatic", this, |_, m, a| {
            if !a.is_empty() {
                module(m).define(&a[0].to_text(), a.get(1).cloned().unwrap_or(Value::Nil));
            }
            Ok(Value::Nil)
        })),
        "removeStatic" => Some(method("removeStatic", this, |_, m, a| {
            if !a.is_empty() {
                module(m).members.borrow_mut().remove(&a[0].to_text());
            }
            Ok(Value::Nil)
        })),
        "clearStatic" => Some(method("clearStatic", this, |_, m, _| {
            // Its values go; its functions and modules stay.
            module(m)
                .members
                .borrow_mut()
                .retain(|_, cell| matches!(cell.get_value().kind(), Kind::Function | Kind::Module));
            Ok(Value::Nil)
        })),
        // a script of the module's own folder, run in the module
        "load" => Some(method("load", this, |vm, m, a| {
            if let Some(Value::Str(name)) = a.first() {
                vm.load_into(&module(m), name)?;
            }
            Ok(Value::Nil)
        })),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// The interpreter
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Ready,
    Waiting,
    Done,
    Failed,
}

/// A script function a native asked to be called in its place (Vm::then_call).
struct Chained {
    callee: Value,
    args: Vec<Value>,
    after: Option<AfterCall>,
}

/// What a task and the natives that run inside it share: whether it can wait, what it waits for, the call a native asked
/// for. (The original reaches these through its `current_` task.)
pub struct Ctl {
    can_wait: bool,
    until: Option<WaitUntil>,
    after_wait: Option<AfterWait>,
    chained: Option<Chained>,
}

/// A script call the interpreter can leave and come back to. The program runs its scripts on threads: a call that waits
/// (`context.sync`, a nested event loop) blocks its thread while the rest of the program goes on. Here such a call is a
/// task: its frames are kept while it waits.
pub struct Task {
    pub state: TaskState,
    /// The call's value, once Done.
    pub result: Value,
    /// Why it Failed.
    pub error: String,
    ctl: Rc<RefCell<Ctl>>,
    // Boxed: a frame is moved in and out of the task at each call, and it is large.
    #[allow(clippy::vec_box)]
    frames: Vec<Box<Frame>>,
    /// The last value popped: what a function returns.
    reg: Value,
    /// A frame of it is out of `frames`, being run.
    executing: bool,
}

impl Default for Task {
    fn default() -> Task {
        Task::new()
    }
}

impl Task {
    pub fn new() -> Task {
        Task {
            state: TaskState::Ready,
            result: Value::Nil,
            error: String::new(),
            ctl: Rc::new(RefCell::new(Ctl { can_wait: true, until: None, after_wait: None, chained: None })),
            frames: Vec::new(),
            reg: Value::Nil,
            executing: false,
        }
    }

    pub fn finished(&self) -> bool {
        matches!(self.state, TaskState::Done | TaskState::Failed)
    }

    /// False: a call made from the program's side that must end at once.
    pub fn set_can_wait(&mut self, on: bool) {
        self.ctl.borrow_mut().can_wait = on;
    }

    /// Whether what a Waiting task waits for is over (true: go on; a task that waits for nothing is over).
    pub fn wait_over(&self) -> bool {
        let taken = self.ctl.borrow_mut().until.take();
        match taken {
            Some(mut until) => {
                let over = until();
                let mut c = self.ctl.borrow_mut();
                if c.until.is_none() {
                    c.until = Some(until);
                }
                over
            }
            None => true,
        }
    }

    fn depth(&self) -> usize {
        self.frames.len() + usize::from(self.executing)
    }

    fn waits(&self) -> bool {
        self.ctl.borrow().until.is_some()
    }

    fn has_chained(&self) -> bool {
        self.ctl.borrow().chained.is_some()
    }

    fn clear_wait(&self) {
        let mut c = self.ctl.borrow_mut();
        c.until = None;
        c.after_wait = None;
    }
}

pub struct Frame {
    code: Rc<Code>,
    pc: usize,
    base_scopes: usize,
    /// What the last EVAL read, and where.
    evaluated: Option<Rc<dyn Reference>>,
    evaluated_at: usize,
    /// A class's __init__: the call gives the object.
    constructs: bool,
    object: Value,
    /// Of a call a native asked for.
    after: Option<AfterCall>,
    slots: Vec<Option<Rc<dyn Reference>>>,
    /// MODULE_DEFINE and CLASS_DEFINE push, SET_STATE 0 pops.
    scopes: Vec<Rc<Module>>,
    /// IMPORT "*": modules whose names are in reach.
    imports: Vec<Value>,
    imported: BTreeMap<String, Rc<dyn Reference>>,
    self_: Value,
    stack: Vec<Value>,
}

impl Frame {
    fn new(code: Rc<Code>) -> Frame {
        Frame {
            code,
            pc: 0,
            base_scopes: 1,
            evaluated: None,
            evaluated_at: 0,
            constructs: false,
            object: Value::Nil,
            after: None,
            slots: Vec::new(),
            scopes: Vec::new(),
            imports: Vec::new(),
            imported: BTreeMap::new(),
            self_: Value::Nil,
            stack: Vec::new(),
        }
    }

    fn pop(&mut self) -> R<Value> {
        self.stack.pop().ok_or_else(|| ScriptError("the value stack is empty".into()))
    }

    fn pop_raw(&mut self, n: usize) -> R<Vec<Value>> {
        if self.stack.len() < n {
            return script_error("the value stack is short");
        }
        let at = self.stack.len() - n;
        Ok(self.stack.split_off(at))
    }
}

enum Step {
    Returned,
    /// A frame to run first (this one goes on below it).
    Called(Box<Frame>),
    Waiting,
}

/// A script file by the path REQUIRE names ("/script/MenuClassDefine"), without ".adc".
pub type Loader = Rc<dyn Fn(&str) -> Option<Vec<u8>>>;
/// Fills a module with one of the program's own (REQUIRE "menu").
pub type NativeModule = Rc<dyn Fn(&mut Vm, &Rc<Module>)>;
/// Called when a script file has run into a module (Module.load, REQUIRE): its name as asked for and the module.
pub type AfterLoad = Rc<dyn Fn(&mut Vm, &str, &Rc<Module>)>;

pub struct Vm {
    loader: Option<Loader>,
    natives: BTreeMap<String, NativeModule>,
    root: Rc<Module>,
    /// Of the script files read so far.
    folders: Vec<String>,
    /// The task whose code is running.
    current: Option<Rc<RefCell<Ctl>>>,
    /// Calls from the program's side inside script calls.
    nesting: usize,
    probing: bool,

    /// Names nothing provides become stubs instead of errors.
    pub stub_natives: bool,
    pub after_load: Option<AfterLoad>,
    /// What was asked of stubs: "menu::MSound()" -> times. "load <file>" and "require <name>": files and modules not there.
    pub stub_uses: BTreeMap<String, u32>,
    /// Under StubMode::Fail: the stand-ins that may still be reached, by the name stub_uses counts them by.
    pub stub_allowed: Option<StubAllowed>,
    /// PRINT's lines.
    pub output: Vec<String>,
    /// Run so far.
    pub instructions: u64,
    /// ScriptError past this many (a script that never ends).
    pub budget: u64,
    /// A diagnostic for the tools: when set, each place where a script's operator or test meets kinds that would follow from
    /// a native of ours giving another kind than the program's (an int times a fraction, an int against a text, a text and a
    /// float, a test of a float, a text or an object) is counted by "file:line what". GT4R_VM_NOTES (any value) sets it.
    pub mixed_notes: Option<BTreeMap<String, usize>>,
}

impl Vm {
    pub fn new(loader: Option<Loader>) -> Vm {
        let root = Module::new("main", None, false);
        // The class every script class names as its base.
        let object = Module::new("Object", Some(&root), true);
        root.define("Object", Value::Module(object));
        Vm {
            loader,
            natives: BTreeMap::new(),
            root,
            folders: Vec::new(),
            current: None,
            nesting: 0,
            probing: false,
            stub_natives: false,
            after_load: None,
            stub_uses: BTreeMap::new(),
            stub_allowed: None,
            output: Vec::new(),
            instructions: 0,
            budget: 200_000_000,
            mixed_notes: std::env::var_os("GT4R_VM_NOTES").filter(|v| !v.is_empty()).map(|_| BTreeMap::new()),
        }
    }

    /// "main".
    pub fn root(&self) -> &Rc<Module> {
        &self.root
    }

    pub fn add_native_module(&mut self, name: &str, fill: NativeModule) {
        self.natives.insert(name.to_string(), fill);
    }

    pub fn native_function(name: &str, f: NativeFunction) -> Function {
        Function { name: name.to_string(), code: None, scope: None, method: false, native: Some(f), self_: Value::Nil }
    }

    pub fn native(name: &str, f: impl Fn(&mut Vm, &Value, Args) -> R<Value> + 'static) -> Value {
        Value::Function(Rc::new(Vm::native_function(name, Rc::new(f))))
    }

    /// True while `lookup` walks: a member that is not there is none (heaps that make stand-ins make none).
    pub fn probing(&self) -> bool {
        self.probing
    }

    pub fn can_wait(&self) -> bool {
        self.current.as_ref().is_some_and(|c| c.borrow().can_wait)
    }

    pub fn make_stub(&mut self, path: &str) -> R<Value> {
        self.note_stub(path)?;
        Ok(Value::Object(Rc::new(Stub { path: path.to_string(), members: RefCell::new(BTreeMap::new()) })))
    }

    /// A stand-in reached: counted, and under StubMode::Fail a ScriptError unless allowed.
    pub fn note_stub(&mut self, what: &str) -> R<()> {
        *self.stub_uses.entry(what.to_string()).or_insert(0) += 1;
        if stub_mode() == StubMode::Fail && !self.stub_allowed.as_ref().is_some_and(|a| a(what)) {
            return script_error(format!("a stand-in reached: {what}"));
        }
        Ok(())
    }

    fn fail(&self, f: &Frame, pc: usize, what: &str) -> ScriptError {
        let line = f.code.instructions.get(pc).map_or(0, |i| i.line);
        ScriptError(format!("{}:{}: {}", f.code.source, line, what))
    }

    pub fn member(&mut self, of: &Value, name: &str) -> R<Option<Rc<dyn Reference>>> {
        let of = deref(self, of.clone())?;
        let mut r = match of.heap() {
            Some(h) => h.member(self, &of, name)?,
            None => None,
        };
        if r.is_none() {
            r = self.builtin_member(&of, name)?;
        }
        if r.is_none() && self.stub_natives && !of.is_nil() {
            let ty = match of.kind() {
                Kind::Int => "int",
                Kind::Float => "float",
                Kind::String => "string",
                Kind::Array => "array",
                Kind::Function => "function",
                _ => "object",
            };
            let stub = self.make_stub(&format!("({ty}).{name}"))?;
            r = Some(Variable::new(stub));
        }
        Ok(r)
    }

    /// A member's value (nil when the value has none of that name).
    pub fn attribute(&mut self, of: &Value, name: &str) -> R<Value> {
        match self.member(of, name)? {
            Some(r) => {
                let v = r.get(self)?;
                deref(self, v)
            }
            None => Ok(Value::Nil),
        }
    }

    /// A built-in method or value of a string, array, module or any value ("size", "push", "toString").
    pub fn builtin_member(&mut self, of: &Value, name: &str) -> R<Option<Rc<dyn Reference>>> {
        let mut r = match of {
            Value::Str(_) => string_method(of, name),
            Value::Array(_) => array_method(of, name),
            Value::Module(_) => module_method(of, name),
            _ => None,
        };
        if r.is_none() && !of.is_nil() {
            r = value_method(of, name);
        }
        Ok(r)
    }

    /// Module.load: runs a script beside the ones already read, in a module. The file is looked for beside each folder a
    /// script was read from.
    pub fn load_into(&mut self, module: &Rc<Module>, name: &str) -> R<()> {
        let mut folders = self.folders.clone();
        if name.starts_with('/') {
            folders = vec![String::new()]; // a path from the top
        }
        for dir in folders.iter().rev() {
            let file = self.loader.as_ref().and_then(|l| l(&format!("{dir}{name}")));
            let Some(file) = file else { continue };
            let s = Script::parse(&file).map_err(|e| ScriptError(e.to_string()))?;
            self.run(Rc::new(s.code), Some(module.clone()))?;
            if let Some(a) = self.after_load.clone() {
                a(self, name, module);
            }
            return Ok(());
        }
        if !self.stub_natives {
            return script_error(format!("no script \"{name}\" to load"));
        }
        self.note_stub(&format!("load {name}"))
    }

    /// "BootProject::CourseData::akasaka" from the root; nil when a part is missing (no stand-in is made or walked through:
    /// the program's side asks what a script has defined).
    pub fn lookup(&mut self, path: &str) -> R<Value> {
        let was = self.probing;
        self.probing = true;
        let r = self.lookup_inner(path);
        self.probing = was;
        r
    }

    fn lookup_inner(&mut self, path: &str) -> R<Value> {
        let mut v = Value::Module(self.root.clone());
        for part in path.split("::") {
            if part.is_empty() {
                continue;
            }
            if matches!(&v, Value::Module(h) if std::ptr::addr_eq(Rc::as_ptr(h), Rc::as_ptr(&self.root)))
                && part == self.root.name.borrow().as_str()
            {
                continue;
            }
            if is_stub(&v) {
                return Ok(Value::Nil);
            }
            let Some(h) = v.heap() else { return Ok(Value::Nil) };
            let Some(r) = h.member(self, &v, part)? else { return Ok(Value::Nil) };
            let got = r.get(self)?;
            v = deref(self, got)?;
        }
        Ok(if is_stub(&v) { Value::Nil } else { v })
    }

    /// Calls a function and runs it to its end; a wait asked for inside is not waited.
    pub fn call(&mut self, callee: &Value, args: Args) -> R<Value> {
        let mut t = Task::new();
        t.set_can_wait(false);
        if self.begin(&mut t, callee, args)? {
            return self.run_to_end(&mut t);
        }
        Ok(t.result.clone())
    }

    fn push_frame(&mut self, t: &mut Task, f: &Function, self_: &Value, args: Args) -> R<Box<Frame>> {
        if t.depth() >= MAX_DEPTH {
            return script_error(format!("calls nested too deep in {}", f.name));
        }
        let code = f.code.clone().ok_or_else(|| ScriptError(format!("{} has no code", f.name)))?;
        let mut fr = Box::new(Frame::new(code));
        let params = fr.code.parameters.len();
        let slots = (fr.code.variables as usize).max(params);
        fr.slots.resize(slots, None);
        for i in 0..params {
            let cell: Rc<dyn Reference> = Variable::new(args.get(i).cloned().unwrap_or(Value::Nil));
            fr.slots[i] = Some(cell);
        }
        fr.scopes.push(f.scope.clone().unwrap_or_else(|| self.root.clone()));
        fr.self_ = self_.clone();
        t.reg = Value::Nil;
        Ok(fr)
    }

    /// The call a native asked for in its place (then_call): a script function gets a frame (returned, for the caller to
    /// push); one of the program's is called here.
    fn push_chained(&mut self, t: &mut Task, value: &mut Value) -> R<Option<Box<Frame>>> {
        loop {
            let c = t.ctl.borrow_mut().chained.take();
            let Some(c) = c else { return Ok(None) };
            let callee = deref(self, c.callee)?;
            if let Some(f) = callee.as_function()
                && f.native.is_none()
            {
                let mut fr = self.push_frame(t, &f, &f.self_.clone(), &c.args)?;
                fr.after = c.after;
                return Ok(Some(fr));
            }
            let mut r = match callee.heap() {
                Some(h) if h.callable() => {
                    let v = h.call(self, &c.args)?;
                    deref(self, v)?
                }
                _ => Value::Nil,
            };
            if let Some(after) = c.after {
                if t.waits() && t.ctl.borrow().after_wait.is_none() {
                    // The function asked to wait: what follows it does so once the wait is over.
                    let rr = r.clone();
                    t.ctl.borrow_mut().after_wait = Some(Box::new(move |vm: &mut Vm| after(vm, &rr).map(|_| ())));
                } else {
                    r = after(self, &r)?;
                }
            }
            *value = r; // the value the script sees
        }
    }

    fn run_task(&mut self, t: &mut Task) -> R<()> {
        let outer = self.current.replace(t.ctl.clone());
        self.nesting += 1;
        let r = self.run_task_inner(t);
        self.current = outer;
        self.nesting -= 1;
        r
    }

    fn run_task_inner(&mut self, t: &mut Task) -> R<()> {
        if self.nesting > 64 {
            return script_error("calls from the program nested too deep");
        }
        t.state = TaskState::Ready;
        t.ctl.borrow_mut().until = None;
        let r = self.run_frames(t);
        match r {
            Ok(true) => Ok(()), // waiting
            Ok(false) => {
                t.state = TaskState::Done;
                Ok(())
            }
            Err(e) => {
                t.frames.clear();
                let mut c = t.ctl.borrow_mut();
                c.chained = None;
                c.until = None;
                c.after_wait = None;
                t.state = TaskState::Failed;
                Err(e)
            }
        }
    }

    /// Ok(true): the task waits.
    fn run_frames(&mut self, t: &mut Task) -> R<bool> {
        while let Some(mut f) = t.frames.pop() {
            t.executing = true;
            let step = self.execute(t, &mut f);
            t.executing = false;
            match step? {
                Step::Waiting => {
                    t.frames.push(f);
                    t.state = TaskState::Waiting;
                    return Ok(true);
                }
                Step::Called(callee) => {
                    t.frames.push(f);
                    t.frames.push(callee);
                    continue;
                }
                Step::Returned => {}
            }
            // The frame returned: its value goes to the caller's stack.
            let mut v = if f.constructs { f.object.clone() } else { t.reg.clone() };
            let after = f.after.take();
            drop(f);
            if let Some(after) = after {
                v = after(self, &v)?;
            }
            // What `after` chained runs in the frame's place; its value is the one passed on.
            if t.has_chained()
                && let Some(fr) = self.push_chained(t, &mut v)?
            {
                t.frames.push(fr);
                continue;
            }
            match t.frames.last_mut() {
                None => {
                    t.result = v;
                    break;
                }
                Some(up) => up.stack.push(v),
            }
            if t.waits() {
                t.state = TaskState::Waiting;
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn run_to_end(&mut self, t: &mut Task) -> R<Value> {
        t.set_can_wait(false);
        loop {
            self.run_task(t)?;
            if t.state != TaskState::Waiting {
                break;
            }
            t.clear_wait(); // a wait in a call that must end at once is passed over
        }
        Ok(t.result.clone())
    }

    pub fn invoke(&mut self, f: &Function, self_: &Value, args: Args) -> R<Value> {
        if let Some(n) = &f.native {
            let n = n.clone();
            return n(self, self_, args);
        }
        let mut t = Task::new();
        let fr = self.push_frame(&mut t, f, self_, args)?;
        t.frames.push(fr);
        self.run_to_end(&mut t)
    }

    /// Runs a block's top level in a module (the root when None).
    pub fn run(&mut self, code: Rc<Code>, scope: Option<Rc<Module>>) -> R<()> {
        let mut t = Task::new();
        let mut f = Box::new(Frame::new(code));
        f.slots.resize(f.code.variables as usize, None);
        f.scopes.push(scope.unwrap_or_else(|| self.root.clone()));
        t.frames.push(f);
        self.run_to_end(&mut t)?;
        Ok(())
    }

    /// Begins a call in a task: a script function gets a frame; one of the program's is called here (it may chain a script
    /// call or ask to wait). False when nothing is left to run.
    fn begin(&mut self, t: &mut Task, callee: &Value, args: Args) -> R<bool> {
        let callee = deref(self, callee.clone())?;
        let heap = callee.heap().filter(|h| h.callable());
        let Some(heap) = heap else { return script_error(format!("not a function: {}", callee.to_text())) };
        if let Some(f) = callee.as_function()
            && f.native.is_none()
        {
            let fr = self.push_frame(t, &f, &f.self_.clone(), args)?;
            t.frames.push(fr);
            return Ok(true);
        }
        // (The task stays the current one while what the native chained is called: that call may wait.)
        let outer = self.current.replace(t.ctl.clone());
        let r = (|| -> R<bool> {
            let v = heap.call(self, args).and_then(|v| deref(self, v))?;
            t.result = v;
            if t.has_chained() {
                let mut v = t.result.clone();
                let fr = self.push_chained(t, &mut v)?;
                t.result = v;
                if let Some(fr) = fr {
                    t.frames.push(fr);
                    return Ok(true);
                }
            }
            Ok(false)
        })();
        self.current = outer;
        r
    }

    /// Calls a function as a task: runs it until it ends or waits. Never fails: a script error leaves the task Failed.
    pub fn start(&mut self, callee: &Value, args: Args) -> Task {
        let mut t = Task::new();
        let r = match self.begin(&mut t, callee, args) {
            Ok(true) => self.run_task(&mut t),
            Ok(false) => {
                t.state = if t.waits() { TaskState::Waiting } else { TaskState::Done };
                Ok(())
            }
            Err(e) => Err(e),
        };
        if let Err(e) = r {
            t.state = TaskState::Failed;
            t.error = e.0;
        }
        t
    }

    /// Goes on with a Waiting task (the caller has seen that what it waited for is over).
    pub fn resume(&mut self, t: &mut Task) {
        if t.state != TaskState::Waiting {
            return;
        }
        if let Err(e) = self.resume_inner(t) {
            t.frames.clear();
            t.state = TaskState::Failed;
            t.error = e.0;
        }
    }

    fn resume_inner(&mut self, t: &mut Task) -> R<()> {
        t.ctl.borrow_mut().until = None;
        let then = t.ctl.borrow_mut().after_wait.take();
        if let Some(then) = then {
            // What the native that waited does now; a script call it asks for takes the place of the value the native
            // returned.
            let outer = self.current.replace(t.ctl.clone());
            let r = (|| -> R<()> {
                then(self)?;
                if t.has_chained() {
                    let mut v = Value::Nil;
                    let had = t.frames.last_mut().and_then(|f| f.stack.pop());
                    let had_stack = !t.frames.is_empty();
                    if let Some(x) = had {
                        v = x;
                    }
                    match self.push_chained(t, &mut v)? {
                        Some(fr) => t.frames.push(fr),
                        None => {
                            if had_stack {
                                if let Some(f) = t.frames.last_mut() {
                                    f.stack.push(v);
                                }
                            } else {
                                t.result = v;
                            }
                        }
                    }
                }
                Ok(())
            })();
            self.current = outer;
            r?;
            if t.waits() {
                return Ok(()); // it waits again
            }
        }
        if t.frames.is_empty() {
            t.state = TaskState::Done;
            Ok(())
        } else {
            self.run_task(t)
        }
    }

    /// For the program's functions, while a script calls them: the call that is running waits until `until` gives true
    /// (nothing happens in a call that cannot wait). `then` runs when the wait is over, before the script goes on: it may
    /// ask for a script call (then_call) or for another wait.
    pub fn wait(&mut self, until: WaitUntil, then: Option<AfterWait>) -> R<()> {
        if let Some(c) = &self.current {
            let mut b = c.borrow_mut();
            if b.can_wait {
                b.until = Some(until);
                b.after_wait = then;
                return Ok(());
            }
        }
        // In a call that must end at once nothing is waited for: what was to follow happens now.
        match then {
            Some(t) => t(self),
            None => Ok(()),
        }
    }

    /// After the native function returns, `callee` is called in its place, and `after` (when given) makes the value the
    /// script sees from the callee's. So a script function called by the program's side can wait like any other.
    pub fn then_call(&mut self, callee: &Value, args: Vec<Value>, after: Option<AfterCall>) -> R<()> {
        if let Some(c) = &self.current {
            c.borrow_mut().chained = Some(Chained { callee: callee.clone(), args, after });
            return Ok(());
        }
        // Outside any script call, the function is called here.
        let r = self.call(callee, &args)?;
        if let Some(a) = after {
            a(self, &r)?;
        }
        Ok(())
    }

    /// REQUIRE: a native module by name, or a script file ("/config/course").
    pub fn require(&mut self, name: &str, scope: Option<Rc<Module>>) -> R<()> {
        let scope = scope.unwrap_or_else(|| self.root.clone());
        if let Some(fill) = self.natives.get(name).cloned() {
            fill(self, &scope);
            return Ok(());
        }
        // A script: "/config/course" from the top; a bare name beside the scripts read so far.
        let mut file: Option<Vec<u8>> = None;
        let mut found = name.to_string();
        if let Some(loader) = self.loader.clone() {
            if !name.starts_with('/') {
                for dir in self.folders.clone().iter().rev() {
                    found = format!("{dir}{name}");
                    file = loader(&found);
                    if file.is_some() {
                        break;
                    }
                }
            }
            if file.is_none() {
                found = name.to_string();
                file = loader(&found);
            }
        }
        if let Some(file) = file {
            // Its folder is searched first from now on (Module.load and bare names name files beside it).
            let folder = found.rfind('/').map_or(String::new(), |s| found[..=s].to_string());
            self.folders.retain(|f| *f != folder);
            self.folders.push(folder);
            let s = Script::parse(&file).map_err(|e| ScriptError(e.to_string()))?;
            self.run(Rc::new(s.code), Some(scope.clone()))?;
            if let Some(a) = self.after_load.clone() {
                a(self, name, &scope);
            }
            return Ok(());
        }
        if !self.stub_natives {
            return script_error(format!("nothing provides \"{name}\""));
        }
        self.note_stub(&format!("require {name}"))?;
        if !name.contains('/') {
            scope.stubbed.set(true); // one of the program's modules
        }
        Ok(())
    }

    /// A name in reach of a frame: the object's own (in a method), what was imported, then each module from the innermost
    /// outward.
    fn find_name(&self, f: &Frame, name: &str) -> Option<Rc<Variable>> {
        for s in f.scopes.iter().rev() {
            let mut m = Some(s.clone());
            while let Some(mm) = m {
                if let Some(cell) = mm.find(name) {
                    return Some(cell);
                }
                m = mm.parent.borrow().upgrade();
            }
        }
        None
    }

    fn resolve(&mut self, f: &mut Frame, symbols: &[String]) -> R<Rc<dyn Reference>> {
        // The path's parts, then the whole ("menu", "MSound", "menu::MSound").
        let parts = symbols.len() - 1;
        let first = symbols[0].as_str();
        let mut at: Option<Rc<dyn Reference>> = None;
        if let Some(h) = f.self_.heap() {
            let me = f.self_.clone();
            at = h.member(self, &me, first)?;
        }
        if at.is_none() {
            at = f.imported.get(first).cloned();
        }
        'scopes: for s in f.scopes.iter().rev() {
            let mut m = Some(s.clone());
            while let Some(mm) = m {
                if let Some(cell) = mm.find(first) {
                    at = Some(cell);
                    break 'scopes;
                }
                if let Some(r) = mm.imported.borrow().get(first) {
                    at = Some(r.clone());
                    break 'scopes;
                }
                m = mm.parent.borrow().upgrade();
            }
        }
        if at.is_none() && first == self.root.name.borrow().as_str() {
            at = Some(Variable::new(Value::Module(self.root.clone())));
        }
        let mut i = 0;
        while at.is_none() && i < f.imports.len() {
            let imp = f.imports[i].clone();
            if let Some(h) = imp.heap() {
                at = h.member(self, &imp, first)?;
            }
            i += 1;
        }
        let mut at = match at {
            Some(a) => a,
            None => {
                // A stubbed module in reach stands for the name; otherwise the root does.
                if !self.stub_natives {
                    return script_error(format!("no \"{first}\" in reach"));
                }
                let mut found: Option<Rc<dyn Reference>> = None;
                'stubbed: for s in f.scopes.iter().rev() {
                    let mut m = Some(s.clone());
                    while let Some(mm) = m {
                        if mm.stubbed.get() {
                            let this = Value::Module(mm.clone());
                            found = Heap::member(&*mm, self, &this, first)?;
                            if found.is_some() {
                                break 'stubbed;
                            }
                        }
                        m = mm.parent.borrow().upgrade();
                    }
                }
                match found {
                    Some(a) => a,
                    None => {
                        let stub = self.make_stub(first)?;
                        self.root.define(first, stub)
                    }
                }
            }
        };
        for part in symbols.iter().take(parts).skip(1) {
            let g = at.get(self)?;
            let v = deref(self, g)?;
            match self.member(&v, part)? {
                Some(next) => at = next,
                None => return script_error(format!("no \"{part}\" in {}", v.to_text())),
            }
        }
        Ok(at)
    }

    /// MODULE_DEFINE's and CLASS_DEFINE's module: the one of that name in reach, or a new one in the current module.
    fn module_at(
        &mut self,
        f: &mut Frame,
        symbols: &[String],
        as_class: bool,
        class_name: &str,
        base: &[String],
    ) -> R<Rc<Module>> {
        let here = f.scopes.last().expect("a frame has a scope").clone();
        // (nothing there, or a stand-in: a module of the script's own takes its place)
        let child = |in_: &Rc<Module>, name: &str, cell: Option<Rc<Variable>>| -> Rc<Module> {
            if let Some(m) = cell.and_then(|c| c.get_value().as_module()) {
                return m;
            }
            let m = Module::new(name, Some(in_), false);
            in_.define(name, Value::Module(m.clone()));
            m
        };
        if as_class {
            let m = child(&here, class_name, here.find(class_name));
            m.is_class.set(true);
            if !base.is_empty() {
                let path: Vec<String> =
                    if base.len() == 1 { vec![base[0].clone(), base[0].clone()] } else { base.to_vec() };
                let r = self.resolve(f, &path)?;
                let g = r.get(self)?;
                let b = deref(self, g)?;
                if let Some(bm) = b.as_module()
                    && !Rc::ptr_eq(&bm, &m)
                {
                    *m.base.borrow_mut() = Some(bm);
                }
            }
            return Ok(m);
        }
        let parts = if symbols.len() > 1 { symbols.len() - 1 } else { 1 };
        let mut m;
        if symbols[0] == self.root.name.borrow().as_str() {
            m = self.root.clone();
        } else {
            let cell = self.find_name(f, &symbols[0]);
            m = match cell.and_then(|c| c.get_value().as_module()) {
                Some(found) => found,
                None => child(&here, &symbols[0], here.find(&symbols[0])),
            };
        }
        for part in symbols.iter().take(parts).skip(1) {
            let cell = m.find(part);
            m = child(&m, part, cell);
        }
        Ok(m)
    }
}

fn name_of(o: &Operand) -> &str {
    match o {
        Operand::Name(s) => s,
        Operand::Path(p) => p.last().map_or("", String::as_str),
        _ => "",
    }
}

fn word_of(o: &Operand) -> u32 {
    match o {
        Operand::Word(w) => *w,
        Operand::Byte(b) => *b as u32,
        Operand::Local(_, s) | Operand::Variable(_, s) => *s,
        _ => 0,
    }
}

fn path_of(o: &Operand) -> &[String] {
    match o {
        Operand::Path(p) | Operand::Variable(p, _) | Operand::Import(p, _) | Operand::Class(_, p) => p,
        _ => &[],
    }
}

impl Vm {
    /// EVAL: a reference on top of the stack becomes its value.
    fn eval_top(&mut self, f: &mut Frame, at: usize) -> R<()> {
        let Some(Value::Reference(r)) = f.stack.last() else {
            return if f.stack.is_empty() { script_error("the value stack is empty") } else { Ok(()) };
        };
        let r = r.clone();
        f.evaluated = Some(r.clone());
        f.evaluated_at = at;
        // A variable that holds a pointer gives the pointer (`*result = 1` assigns through it); everything else its value.
        if let Some(cell) = r.as_any().downcast_ref::<Variable>() {
            let held = cell.get_value();
            if is_pointer(&held) {
                *f.stack.last_mut().expect("checked") = held;
                return Ok(());
            }
        }
        let v = f.stack.pop().expect("checked");
        let v = deref(self, v)?;
        f.stack.push(v);
        Ok(())
    }

    fn execute(&mut self, t: &mut Task, f: &mut Frame) -> R<Step> {
        match self.exec_loop(t, f) {
            // The place, once: an error from a call below already names its own.
            Err(e) if !e.0.contains(".ad:") => Err(self.fail(f, f.pc, &e.0)),
            r => r,
        }
    }

    fn exec_loop(&mut self, t: &mut Task, f: &mut Frame) -> R<Step> {
        let code = f.code.clone();
        let ins = &code.instructions;
        f.stack.reserve(code.stack as usize + 4);
        let base_scopes = f.base_scopes;
        while f.pc < ins.len() {
            let pc = f.pc;
            let inst = &ins[pc];
            self.instructions += 1;
            if self.instructions > self.budget {
                return script_error("the script does not end");
            }
            match inst.op {
                op::NOP | op::SOURCE_FILE => {} // (SOURCE_FILE: where the next code was written: nothing to run)
                op::INT_CONST => f.stack.push(Value::Int(word_of(&inst.operand) as i32)),
                op::FLOAT_CONST => {
                    if let Operand::Float(x) = inst.operand {
                        f.stack.push(Value::Float(x));
                    }
                }
                op::STRING_CONST => f.stack.push(Value::string(name_of(&inst.operand))),
                op::NIL_CONST => f.stack.push(Value::Nil),
                op::VARIABLE_PUSH | op::VARIABLE_EVAL => {
                    let slot = word_of(&inst.operand) as usize;
                    if slot >= f.slots.len() {
                        f.slots.resize(slot + 1, None);
                    }
                    // One name: a variable of this block. A path: a name in reach, found once.
                    if f.slots[slot].is_none() {
                        let path = path_of(&inst.operand);
                        let r: Rc<dyn Reference> =
                            if path.len() < 2 { Variable::new(Value::Nil) } else { self.resolve(f, path)? };
                        f.slots[slot] = Some(r);
                    }
                    f.stack.push(reference(f.slots[slot].clone().expect("set")));
                    if inst.op == op::VARIABLE_EVAL {
                        self.eval_top(f, pc)?;
                    }
                }
                op::EVAL => self.eval_top(f, pc)?,
                op::ATTRIBUTE_PUSH | op::ATTRIBUTE_EVAL => {
                    let name = name_of(&inst.operand);
                    // `x.value` of a number or a string is the variable it was just read from (`count.value = 3` assigns
                    // `count`: in the program a number is an object and `value` what it holds).
                    if name == "value"
                        && f.evaluated.is_some()
                        && f.evaluated_at + 1 == pc
                        && !f.stack.is_empty()
                        && matches!(f.stack.last(), Some(Value::Nil | Value::Int(_) | Value::Float(_) | Value::Str(_)))
                    {
                        let ev = f.evaluated.clone().expect("checked");
                        *f.stack.last_mut().expect("checked") = reference(ev);
                        if inst.op == op::ATTRIBUTE_EVAL {
                            self.eval_top(f, pc)?;
                        }
                        f.pc += 1;
                        continue;
                    }
                    let top = f.pop()?;
                    let of = deref(self, top)?;
                    let mut r = match of.heap() {
                        Some(h) => h.dotted(self, &of, name)?,
                        None => None,
                    };
                    if r.is_none() {
                        r = self.member(&of, name)?;
                    }
                    let Some(r) = r else { return script_error(format!("no \"{name}\" in {}", of.to_text())) };
                    f.stack.push(reference(r));
                    if inst.op == op::ATTRIBUTE_EVAL {
                        self.eval_top(f, pc)?;
                    }
                }
                op::ASSIGN => {
                    let top = f.pop()?;
                    let mut v = keep_variable(self, top)?;
                    let to = f.pop()?;
                    let Value::Reference(to) = to else { return script_error("assignment to a value") };
                    // A pointer is kept only by a variable; anything else takes the value.
                    let pointer = matches!(v, Value::Reference(_));
                    if pointer && !is_variable(&to) {
                        v = deref(self, v)?;
                    }
                    to.set(self, &v)?;
                    let back = deref(self, v)?;
                    f.stack.push(back);
                }
                op::LIST_ASSIGN => {
                    // [a, b] = value
                    let n = word_of(&inst.operand) as usize;
                    let top = f.pop()?;
                    let v = deref(self, top)?;
                    if f.stack.len() < n {
                        return script_error("the value stack is short");
                    }
                    let items = v.items().map(|a| a.borrow().clone());
                    for i in 0..n {
                        let Value::Reference(to) = f.stack[f.stack.len() - n + i].clone() else {
                            return script_error("assignment to a value");
                        };
                        let item = match &items {
                            Some(list) => list.get(i).cloned().unwrap_or(Value::Nil),
                            None if is_stub(&v) => v.clone(),
                            None => Value::Nil,
                        };
                        to.set(self, &item)?;
                    }
                    let len = f.stack.len();
                    f.stack.truncate(len - n);
                    f.stack.push(v);
                }
                op::POP => {
                    let top = f.pop()?;
                    t.reg = deref(self, top)?;
                }
                op::CALL => {
                    let n = word_of(&inst.operand) as usize;
                    let raw = f.pop_raw(n)?;
                    let top = f.pop()?;
                    let callee = deref(self, top)?;
                    let heap = callee.heap().filter(|h| h.callable());
                    let Some(heap) = heap else { return script_error(format!("not a function: {}", callee.to_text())) };
                    // A script function takes a variable pushed as it is as a pointer to it; the program's own functions take
                    // values.
                    let script_fn = callee.as_function().filter(|func| func.native.is_none());
                    let mut args = Vec::with_capacity(raw.len());
                    for x in raw {
                        args.push(if script_fn.is_some() { keep_variable(self, x)? } else { deref(self, x)? });
                    }
                    // A script function: a frame of its own, so the call can wait.
                    if let Some(func) = script_fn {
                        f.pc += 1;
                        let fr = self.push_frame(t, &func, &func.self_.clone(), &args)?;
                        return Ok(Step::Called(fr));
                    }
                    if let Some(cls) = callee.as_module().filter(|c| c.is_class.get() && !c.native_class()) {
                        let this = cls.make_object();
                        let init = cls.find("__init__").and_then(|i| i.get_value().as_function());
                        if let Some(func) = &init
                            && func.native.is_none()
                        {
                            f.pc += 1;
                            let mut fr = self.push_frame(t, func, &this, &args)?;
                            fr.constructs = true;
                            fr.object = this;
                            return Ok(Step::Called(fr));
                        }
                        if let Some(func) = init
                            && let Some(native) = func.native.clone()
                        {
                            native(self, &this, &args)?;
                        }
                        f.stack.push(this);
                        f.pc += 1;
                        continue;
                    }
                    let mut result = heap.call(self, &args)?;
                    if t.has_chained() {
                        f.pc += 1;
                        if let Some(fr) = self.push_chained(t, &mut result)? {
                            return Ok(Step::Called(fr));
                        }
                        f.pc -= 1;
                    }
                    f.stack.push(result);
                    if t.waits() {
                        f.pc += 1;
                        return Ok(Step::Waiting);
                    }
                }
                op::BINARY_OPERATOR => {
                    let bt = f.pop()?;
                    let b = deref(self, bt)?;
                    let at = f.pop()?;
                    let a = deref(self, at)?;
                    let opn = name_of(&inst.operand);
                    if self.mixed_notes.is_some() {
                        self.note_mixed(f, pc, opn, &a, &b);
                    }
                    let v = self.binary(opn, &a, &b)?;
                    f.stack.push(v);
                }
                op::UNARY_OPERATOR => {
                    let top = f.pop()?;
                    let a = deref(self, top)?;
                    let v = self.unary(name_of(&inst.operand), &a)?;
                    f.stack.push(v);
                }
                op::BINARY_ASSIGN_OPERATOR => {
                    // a += b
                    let bt = f.pop()?;
                    let b = deref(self, bt)?;
                    let to = f.pop()?;
                    let Value::Reference(r) = to else { return script_error("assignment to a value") };
                    let g = r.get(self)?;
                    let was = deref(self, g)?;
                    let opn = name_of(&inst.operand);
                    if self.mixed_notes.is_some() {
                        self.note_mixed(f, pc, opn, &was, &b);
                    }
                    let v = self.binary(opn, &was, &b)?;
                    r.set(self, &v)?;
                    f.stack.push(v);
                }
                op::UNARY_ASSIGN_OPERATOR => {
                    // "@++" leaves the value before, "++@" the one after
                    let to = f.pop()?;
                    let Value::Reference(r) = to else { return script_error("assignment to a value") };
                    let g = r.get(self)?;
                    let before = deref(self, g)?;
                    let opn = name_of(&inst.operand);
                    let up = opn.contains("++");
                    let after = self.binary(if up { "+" } else { "-" }, &before, &Value::Int(1))?;
                    r.set(self, &after)?;
                    f.stack.push(if opn.starts_with('@') { before } else { after });
                }
                op::ARRAY_PUSH => {
                    let raw = f.pop_raw(word_of(&inst.operand) as usize)?;
                    let mut items = Vec::with_capacity(raw.len());
                    for x in raw {
                        items.push(deref(self, x)?);
                    }
                    f.stack.push(Value::array(items));
                }
                op::STRING_PUSH => {
                    let raw = f.pop_raw(word_of(&inst.operand) as usize)?;
                    let mut s = String::new();
                    for x in raw {
                        let v = deref(self, x)?;
                        if self.mixed_notes.is_some() && matches!(v, Value::Float(_)) {
                            self.note_test(f, pc, &v, Some("text of a float"));
                        }
                        s.push_str(&v.to_text());
                    }
                    f.stack.push(Value::string(s));
                }
                op::PRINT => {
                    let raw = f.pop_raw(word_of(&inst.operand) as usize)?;
                    let mut s = String::new();
                    for x in raw {
                        s.push_str(&deref(self, x)?.to_text());
                    }
                    self.output.push(s);
                    f.stack.push(Value::Nil);
                }
                op::JUMP => f.pc = (word_of(&inst.operand) as usize).wrapping_sub(1),
                op::JUMP_ZERO | op::JUMP_NOT_ZERO => {
                    let top = f.pop()?;
                    let v = deref(self, top)?;
                    if self.mixed_notes.is_some() {
                        self.note_test(f, pc, &v, None);
                    }
                    if v.truthy() == (inst.op == op::JUMP_NOT_ZERO) {
                        f.pc = (word_of(&inst.operand) as usize).wrapping_sub(1);
                    }
                }
                op::LOGICAL_AND | op::LOGICAL_OR => {
                    // a && b: a false value stays as the result; else POP and b follow
                    let Some(top) = f.stack.last().cloned() else { return script_error("the value stack is empty") };
                    let v = deref(self, top)?;
                    if self.mixed_notes.is_some() {
                        self.note_test(f, pc, &v, None);
                    }
                    if v.truthy() == (inst.op == op::LOGICAL_OR) {
                        f.pc = (word_of(&inst.operand) as usize).wrapping_sub(1);
                    }
                }
                op::MODULE_DEFINE => {
                    let m = self.module_at(f, path_of(&inst.operand), false, "", &[])?;
                    f.scopes.push(m);
                }
                op::CLASS_DEFINE => {
                    let Operand::Class(name, base) = &inst.operand else {
                        return script_error("a class without its name");
                    };
                    let m = self.module_at(f, &[], true, name, base)?;
                    f.scopes.push(m);
                }
                op::SET_STATE => {
                    // 0 ends a module's or class's block (the file's, at the top); 1 returns.
                    if word_of(&inst.operand) == 0 && f.scopes.len() > base_scopes {
                        f.scopes.pop();
                    } else {
                        return Ok(Step::Returned);
                    }
                }
                op::FUNCTION_DEFINE | op::METHOD_DEFINE => {
                    let Operand::Body(name, body) = &inst.operand else {
                        return script_error("a function without its body");
                    };
                    let scope = f.scopes.last().expect("a frame has a scope").clone();
                    let func = Function {
                        name: name.clone(),
                        code: Some(body.clone()),
                        scope: Some(scope.clone()),
                        method: inst.op == op::METHOD_DEFINE,
                        native: None,
                        self_: Value::Nil,
                    };
                    scope.define(name, Value::Function(Rc::new(func)));
                }
                op::STATIC_DEFINE => {
                    let scope = f.scopes.last().expect("a frame has a scope");
                    let name = name_of(&inst.operand);
                    if !scope.members.borrow().contains_key(name) {
                        scope.define(name, Value::Nil);
                    }
                }
                op::ATTRIBUTE_DEFINE => {
                    let scope = f.scopes.last().expect("a frame has a scope");
                    let name = name_of(&inst.operand);
                    let mut a = scope.attributes.borrow_mut();
                    if !a.iter().any(|x| x == name) {
                        a.push(name.to_string());
                    }
                }
                op::LOCAL_DEFINE => {
                    let slot = word_of(&inst.operand) as usize;
                    if slot >= f.slots.len() {
                        f.slots.resize(slot + 1, None);
                    }
                    f.slots[slot] = Some(Variable::new(Value::Nil));
                }
                op::IMPORT => {
                    // a module's path, then one name of it or "*"
                    let Operand::Import(path, name) = &inst.operand else {
                        return script_error("an import without its name");
                    };
                    let p: Vec<String> =
                        if path.len() == 1 { vec![path[0].clone(), path[0].clone()] } else { path.clone() };
                    let r = self.resolve(f, &p)?;
                    let g = r.get(self)?;
                    let m = deref(self, g)?;
                    if name == "*" {
                        f.imports.push(m);
                    } else if let Some(r) = self.member(&m, name)? {
                        // (In a module's body the name is in reach of the module's functions; so what one of its functions
                        // imports is in the others': Prologue's onLoad imports MMovieFace for its pages.)
                        if f.scopes.len() <= f.base_scopes {
                            f.imported.insert(name.clone(), r.clone());
                        }
                        f.scopes.last().expect("a frame has a scope").imported.borrow_mut().insert(name.clone(), r);
                    } else {
                        return script_error(format!("no \"{name}\" in {}", m.to_text()));
                    }
                }
                op::REQUIRE => {
                    let top = f.pop()?;
                    let name = deref(self, top)?;
                    let Value::Str(n) = &name else { return script_error(format!("REQUIRE of {}", name.to_text())) };
                    let scope = f.scopes.last().cloned();
                    self.require(n, scope)?;
                }
                op::THROW => {
                    let top = f.pop()?;
                    let v = deref(self, top)?;
                    return script_error(format!("thrown: {}", v.to_text()));
                }
                other => {
                    // No script on the discs has these.
                    let name = crate::adc::NAMES.get(other as usize).copied().unwrap_or("?");
                    return script_error(format!("{name} is not written"));
                }
            }
            f.pc += 1;
        }
        Ok(Step::Returned)
    }

    // -----------------------------------------------------------------------------------------
    // Operators
    // -----------------------------------------------------------------------------------------

    fn note(&mut self, f: &Frame, pc: usize, what: &str) {
        let line = f.code.instructions.get(pc).map_or(0, |i| i.line);
        if let Some(n) = self.mixed_notes.as_mut() {
            *n.entry(format!("{}:{} {}", f.code.source, line, what)).or_insert(0) += 1;
        }
    }

    fn note_mixed(&mut self, f: &Frame, pc: usize, op: &str, a: &Value, b: &Value) {
        if is_stub(a) || is_stub(b) || op == "[]" {
            return;
        }
        let fraction = matches!(b, Value::Float(x) if *x != x.trunc());
        let (ka, kb) = (a.kind(), b.kind());
        if (ka == Kind::Int && (fraction || matches!(kb, Kind::String | Kind::Array | Kind::Object | Kind::Module)))
            || (ka == Kind::String && kb != Kind::String && kb != Kind::Nil && op != "+")
            || (ka == Kind::String && kb == Kind::Float)
        {
            self.note(f, pc, &format!("{} {} {}", kind_word(a), op, kind_word(b)));
        }
    }

    fn note_test(&mut self, f: &Frame, pc: usize, v: &Value, what: Option<&str>) {
        if let Some(w) = what {
            return self.note(f, pc, w);
        }
        if matches!(v.kind(), Kind::Int | Kind::Nil) || is_stub(v) {
            return;
        }
        if matches!(v, Value::Float(x) if *x == x.trunc()) {
            return;
        }
        self.note(f, pc, &format!("test of a {}", kind_word(v)));
    }

    pub fn binary(&mut self, op: &str, a: &Value, b: &Value) -> R<Value> {
        if op == "[]" {
            if let (Value::Array(arr), Value::Int(i)) = (a, b) {
                return Ok(reference(Rc::new(Element { array: arr.clone(), index: *i })));
            }
            if let (Value::Str(s), Value::Int(i)) = (a, b) {
                if *i < 0 || *i as usize >= s.len() {
                    return script_error("index outside a string");
                }
                return Ok(bytes_to_value(&s.as_bytes()[*i as usize..*i as usize + 1]));
            }
            // An array's element by a text (the Online Public Beta's keyboard splits a key's name "0_5" at the "_" and
            // indexes with the parts): the text's integer, as the program's `[]` takes the right value's integer.
            if matches!(a, Value::Array(_)) && matches!(b, Value::Str(_)) {
                return self.binary(op, a, &Value::Int(value_int(b)));
            }
            // a member by name: page["open"], Root["Grid1"]
            if let (Some(h), Value::Str(name)) = (a.heap(), b) {
                let r = if matches!(a, Value::Module(_)) { h.element(self, a, name)? } else { self.member(a, name)? };
                if let Some(r) = r {
                    return Ok(reference(r));
                }
            }
            if is_stub(a)
                && let Some(h) = a.heap()
                && let Some(r) = h.member(self, a, "[]")?
            {
                return Ok(reference(r));
            }
            return script_error(format!("no [{}] in {}", b.to_text(), a.to_text()));
        }
        // The program asks the left value's class (each operator is a slot of its vtable, 22 to 49: the table 0x619CA8 the
        // loader reads an operator's name into, US v1.01); a nil on either side asks nil's, and nil's == is both nil.
        if is_stub(a) || is_stub(b) {
            // Nothing is known of a stand-in's value: it equals itself only, comparisons are false, arithmetic is another.
            match op {
                "==" => return Ok(Value::Int(a.same(b) as i32)),
                "!=" => return Ok(Value::Int(!a.same(b) as i32)),
                "<" | ">" | "<=" | ">=" => return Ok(Value::Int(0)),
                _ => return Ok(if is_stub(a) { a.clone() } else { b.clone() }),
            }
        }
        if a.is_nil() || b.is_nil() {
            // hNil 0x3008B8, 0x300938
            match op {
                "==" => return Ok(Value::Int((a.kind() == b.kind()) as i32)),
                "!=" => return Ok(Value::Int((a.kind() != b.kind()) as i32)),
                _ => return script_error(format!("no {} {} {}", a.to_text(), op, b.to_text())), // (the program calls through nothing)
            }
        }
        match a {
            Value::Int(x) => {
                // hInt (0x2FCA50...): the operator on the other value's integer, an integer (a float's truncated, a text's
                // strtol, an object's 0): the regulations compare a length limit with the car's getLength text
                // (share/regulation.ad).
                let (x, y) = (*x, value_int(b));
                let (ux, uy) = (x as u32, y as u32);
                let r = match op {
                    "+" => ux.wrapping_add(uy) as i32,
                    "-" => ux.wrapping_sub(uy) as i32,
                    "*" => ux.wrapping_mul(uy) as i32,
                    "/" | "%" => {
                        if y == 0 {
                            return script_error("division by zero"); // (the program traps: break 7)
                        }
                        if x == i32::MIN && y == -1 {
                            if op == "/" { x } else { 0 }
                        } else if op == "/" {
                            x / y
                        } else {
                            x % y
                        }
                    }
                    // powf of the two as floats, truncated (0x2FCDA8 -> 0x57D6C0); the host's powf here
                    "**" => ee::fast::to_int(value_float(a).powf(value_float(&Value::Int(y))).to_bits()),
                    "==" => (x == y) as i32,
                    "!=" => (x != y) as i32,
                    "<" => (x < y) as i32,
                    ">" => (x > y) as i32,
                    "<=" => (x <= y) as i32,
                    ">=" => (x >= y) as i32,
                    "&" => x & y,
                    "|" => x | y,
                    "^" => x ^ y,
                    "<<" => (ux << (uy & 31)) as i32,
                    ">>" => x >> (uy & 31),
                    _ => return script_error(format!("no operator {} for {} and {}", op, a.to_text(), b.to_text())),
                };
                Ok(Value::Int(r))
            }
            Value::Float(af) => {
                // hFloat (0x2F7D48...): the EE's arithmetic and comparisons with the other value's float; no bit operators.
                let x = ee::F::raw(af.to_bits());
                let y = ee::F::raw(value_float(b).to_bits());
                let number = |v: ee::F| Value::Float(f32::from_bits(v.bits));
                Ok(match op {
                    "+" => number(x + y),
                    "-" => number(x - y),
                    "*" => number(x * y),
                    "/" => number(x / y),
                    "%" => number(ee::F::raw(ee_fmod(x.bits, y.bits))),
                    "**" => Value::Float(af.powf(f32::from_bits(y.bits))), // the host's powf (0x57D6C0)
                    "==" => Value::Int((x == y) as i32),
                    "!=" => Value::Int((x != y) as i32),
                    "<" => Value::Int((x < y) as i32),
                    ">" => Value::Int((x > y) as i32),
                    "<=" => Value::Int((x <= y) as i32),
                    ">=" => Value::Int((x >= y) as i32),
                    _ => return script_error(format!("no operator {} for {} and {}", op, a.to_text(), b.to_text())),
                })
            }
            Value::Str(xs) => {
                // hString (0x3124F8...): the other value as text (an int "%d", a float "%f"): joined, taken out, compared.
                let x: &str = xs;
                let y = if let Value::Str(s) = b { s.to_string() } else { b.to_text() };
                match op {
                    "+" => Ok(Value::string(format!("{x}{y}"))),
                    "-" => {
                        // the first place it is found taken out; the text itself when it is not there
                        Ok(match find_bytes(x.as_bytes(), y.as_bytes(), 0) {
                            None => a.clone(),
                            Some(at) => {
                                let xb = x.as_bytes();
                                let mut out = xb[..at].to_vec();
                                out.extend_from_slice(&xb[at + y.len()..]);
                                bytes_to_value(&out)
                            }
                        })
                    }
                    _ => {
                        let c = x.as_bytes().cmp(y.as_bytes());
                        use std::cmp::Ordering::*;
                        match op {
                            "==" => Ok(Value::Int((c == Equal) as i32)),
                            "!=" => Ok(Value::Int((c != Equal) as i32)),
                            "<" => Ok(Value::Int((c == Less) as i32)),
                            ">" => Ok(Value::Int((c == Greater) as i32)),
                            "<=" => Ok(Value::Int((c != Greater) as i32)),
                            ">=" => Ok(Value::Int((c != Less) as i32)),
                            _ => script_error(format!("no operator {} for {} and {}", op, a.to_text(), b.to_text())),
                        }
                    }
                }
            }
            _ => {
                // Any other value (an array, an object, a module, a function): == and != are the same value or not
                // (hObject's, 0x309A50 / 0x309AD0).
                match op {
                    "==" => return Ok(Value::Int(equal(a, b) as i32)),
                    "!=" => return Ok(Value::Int(!equal(a, b) as i32)),
                    _ => {}
                }
                // Two arrays joined: the program's arrays have no + of their own (hObject's names one with no function).
                if op == "+"
                    && let (Value::Array(x), Value::Array(y)) = (a, b)
                {
                    let mut v = x.borrow().clone();
                    v.extend(y.borrow().iter().cloned());
                    return Ok(Value::array(v));
                }
                script_error(format!("no operator {} for {} and {}", op, a.to_text(), b.to_text()))
            }
        }
    }

    pub fn unary(&mut self, op: &str, a: &Value) -> R<Value> {
        if op == "!" {
            return Ok(Value::Int(!a.truthy() as i32));
        }
        if is_stub(a) {
            return Ok(a.clone());
        }
        match (op, a) {
            ("-@", Value::Int(i)) => Ok(Value::Int(i.wrapping_neg())),
            ("-@", Value::Float(f)) => Ok(Value::Float(-*f)),
            ("+@", v) if v.is_number() => Ok(v.clone()),
            ("~", Value::Int(i)) => Ok(Value::Int(!*i)),
            _ => script_error(format!("no operator {} for {}", op, a.to_text())),
        }
    }
}

fn kind_word(v: &Value) -> &'static str {
    match v.kind() {
        Kind::Nil => "nil",
        Kind::Int => "int",
        Kind::Float => "float",
        Kind::String => "text",
        Kind::Array => "array",
        Kind::Function => "function",
        Kind::Module => "module",
        _ => "object",
    }
}
