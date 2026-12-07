// Written here: the widgets as the scripts reach them. The values in `tests/widget.rs` are worked out from the original's rules
// (GT4 Revisited `src/gt4r/menu/widgets.cpp`); the whole of a real disc's pages is compared with the C++ port by
// `tools/compare/compare.sh`.

use gt4rs::layout::parse_layout;
use gt4rs::native::Object;
use gt4rs::vm::{Reference, Value, Vm};
use gt4rs::widget::{ACTIVE, LiveWidget, RuntimeHooks, widget_of};
use std::rc::{Rc, Weak};

const PAGE: &str = r#"RootWindow { name string {"Top"} geometry rectangle {0 0 640 480} children [3] {
  Composite { name string {"Box"} geometry rectangle {10 20 100 50} children [2] {
    TextFace { name string {"label"} geometry rectangle {0 0 50 20} key string {"hello"} text_color RGBA {0 0 0 255} }
    ColorFace { name string {"bg"} color [1] { RGBA {1 2 3 128} } }
  } }
  Button { name string {"Ok"} geometry rectangle {200 20 80 24} active digit {1} scale_x digit {2} step digit {3} }
  Composite { name string {"Empty"} }
} }"#;

fn page() -> Rc<LiveWidget> {
    LiveWidget::build(&parse_layout(PAGE).unwrap(), None, None)
}

fn get(vm: &mut Vm, of: &Value, name: &str) -> Value {
    vm.attribute(of, name).unwrap()
}

fn call(vm: &mut Vm, of: &Value, method: &str, args: &[Value]) -> Value {
    let f = vm.attribute(of, method).unwrap();
    vm.call(&f, args).unwrap()
}

fn set(vm: &mut Vm, of: &Value, name: &str, v: Value) {
    let r = vm.member(of, name).unwrap().expect("a member");
    r.set(vm, &v).unwrap();
}

fn int(v: &Value) -> i32 {
    match v {
        Value::Int(i) => *i,
        other => panic!("not an int: {}", other.to_text()),
    }
}

fn flt(v: &Value) -> f32 {
    match v {
        Value::Float(f) => *f,
        other => panic!("not a float: {}", other.to_text()),
    }
}

// Layout properties are read as the program's classes give them: the registered floats as floats, the others as the number they
// are written as, and what is not written has the class's default.
#[test]
fn attributes_read_as_the_classes_give_them() {
    let (mut vm, p) = (Vm::new(None), page());
    let ok = get(&mut vm, &p.value(), "Ok");
    assert_eq!(flt(&get(&mut vm, &ok, "x")), 200.0);
    assert_eq!(flt(&get(&mut vm, &ok, "scale_x")), 2.0); // a registered float, though written `2`
    assert_eq!(int(&get(&mut vm, &ok, "step")), 3); // written 3, not a registered float
    assert_eq!(int(&get(&mut vm, &ok, "active")), 1);
    assert!(Rc::ptr_eq(&widget_of(&ok).unwrap(), &p.child("Ok").unwrap()));
    assert_eq!(p.child("Ok").unwrap().state.get() & ACTIVE, ACTIVE);
    assert_eq!(flt(&get(&mut vm, &ok, "opacity")), 1.0); // not written: the default
    assert_eq!(int(&get(&mut vm, &ok, "visible")), 1);
    assert_eq!(int(&get(&mut vm, &ok, "can_focus")), 1); // a Button takes the focus by itself
    let boxed = get(&mut vm, &p.value(), "Box");
    let label = get(&mut vm, &boxed, "label");
    assert_eq!(get(&mut vm, &label, "key").as_string(), "hello");
    assert_eq!(get(&mut vm, &label, "value").as_string(), "hello"); // a text face without a value gives its key
    assert_eq!(get(&mut vm, &label, "text").as_string(), "");
    let bg = get(&mut vm, &boxed, "bg");
    assert_eq!(flt(&get(&mut vm, &bg, "alpha")), 128.0 / 255.0);
}

// A rectangle's parts are read from the geometry; without one `w` and `h` are the parent's, and setting one makes the rectangle.
#[test]
fn a_widget_without_a_rectangle_fills_its_parent() {
    let (mut vm, p) = (Vm::new(None), page());
    let empty = get(&mut vm, &p.value(), "Empty");
    assert_eq!((flt(&get(&mut vm, &empty, "w")), flt(&get(&mut vm, &empty, "h"))), (640.0, 480.0));
    assert_eq!(flt(&get(&mut vm, &empty, "x")), 0.0);
    set(&mut vm, &empty, "x", Value::Float(5.0));
    let rect = p.child("Empty").unwrap().data.borrow().rect("geometry").unwrap();
    assert_eq!((rect.x, rect.y, rect.w, rect.h), (5.0, 0.0, 640.0, 480.0)); // it keeps the size it filled
}

// A face's rectangle is a share of its parent's: it follows when a script sets the parent's size.
#[test]
fn faces_follow_a_size_set_by_a_script() {
    let (mut vm, p) = (Vm::new(None), page());
    let b = get(&mut vm, &p.value(), "Box");
    let label = get(&mut vm, &b, "label");
    assert_eq!(flt(&get(&mut vm, &label, "w")), 50.0);
    set(&mut vm, &b, "w", Value::Float(200.0)); // the box's 100 becomes 200
    assert_eq!(flt(&get(&mut vm, &label, "w")), 100.0);
}

// The text a number is given is the number's text; nil empties it.
#[test]
fn text_and_values_assigned() {
    let (mut vm, p) = (Vm::new(None), page());
    let boxed = get(&mut vm, &p.value(), "Box");
    let label = get(&mut vm, &boxed, "label");
    set(&mut vm, &label, "text", Value::Int(42));
    assert_eq!(get(&mut vm, &label, "text").as_string(), "42");
    set(&mut vm, &label, "text", Value::Float(1.5));
    assert_eq!(get(&mut vm, &label, "text").as_string(), "1.499999"); // the game's own %f prints 1.5 so (docs/SCRIPTS.md)
    set(&mut vm, &label, "text", Value::Nil);
    assert_eq!(get(&mut vm, &label, "text").as_string(), "");
    set(&mut vm, &label, "points", Value::array(vec![Value::Int(1), Value::Float(2.5)]));
    let pts = get(&mut vm, &label, "points");
    assert_eq!(pts.to_text(), "[1, 2.499999]"); // read back: 1 an integer, 2.5 a float, printed the game's way
}

// The tree: appendChild, a name a sibling has is made its own, countChild, getChild, removeChild, replaceChild.
#[test]
fn the_tree_by_script() {
    let (mut vm, p) = (Vm::new(None), page());
    let top = p.value();
    let ok = get(&mut vm, &top, "Ok");
    let c1 = call(&mut vm, &ok, "doCopy", &[]);
    let c2 = call(&mut vm, &ok, "doCopy", &[]);
    let append = get(&mut vm, &top, "appendChild");
    vm.call(&append, std::slice::from_ref(&c1)).unwrap();
    vm.call(&append, std::slice::from_ref(&c2)).unwrap();
    let names: Vec<String> = p.children.borrow().iter().map(|c| c.name()).collect();
    assert_eq!(names, vec!["Box", "Ok", "Empty", "Ok0", "Ok1"]);
    assert_eq!(int(&call(&mut vm, &top, "countChild", &[])), 5);
    let third = call(&mut vm, &top, "getChild", &[Value::Int(3)]);
    assert_eq!(get(&mut vm, &third, "name").as_string(), "Ok0");
    assert!(call(&mut vm, &top, "getChild", &[Value::Int(9)]).is_nil());
    // by name afterwards
    assert!(widget_of(&get(&mut vm, &top, "Ok1")).is_some());
    call(&mut vm, &top, "removeChild", std::slice::from_ref(&c2));
    assert!(p.child("Ok1").is_none());
    assert!(vm.attribute(&top, "Ok1").unwrap().is_nil());
    // replaceChild(new, old)
    let empty = get(&mut vm, &top, "Empty");
    call(&mut vm, &top, "replaceChild", &[c2.clone(), empty]);
    let names: Vec<String> = p.children.borrow().iter().map(|c| c.name()).collect();
    // the new widget keeps the name it had (`Ok1`, free since it was removed) and goes where the old one was
    assert_eq!(names, vec!["Box", "Ok", "Ok1", "Ok0"]);
}

// `w["name"]` gives nil for a name the widget has nothing of; the same name by `.` is a stand-in when they are on.
#[test]
fn by_name_and_stand_ins() {
    let (mut vm, p) = (Vm::new(None), page());
    let top = p.value();
    let r = vm.binary("[]", &top, &Value::string("nothing")).unwrap();
    let Value::Reference(r) = r else { panic!("a reference") };
    assert!(r.get(&mut vm).unwrap().is_nil());
    vm.stub_natives = true;
    let stub = vm.attribute(&top, "somethingTheProgramHas").unwrap();
    assert_eq!(stub.kind(), gt4rs::vm::Kind::Object);
    assert!(vm.stub_uses.contains_key("RootWindow.somethingTheProgramHas"));
    // a value assigned to a name the program keeps stays
    vm.stub_natives = false;
    set(&mut vm, &top, "scratch", Value::Int(7));
    assert_eq!(int(&get(&mut vm, &top, "scratch")), 7);
}

// A copy has the script's functions and values but not the children as members of the original; its children are copies.
#[test]
fn a_copy_is_its_own() {
    let (mut vm, p) = (Vm::new(None), page());
    p.module.define("onLoad", Vm::native("onLoad", |_, _, _| Ok(Value::Int(1))));
    let c = p.copy();
    assert_eq!(c.children.borrow().len(), 3);
    assert!(!Rc::ptr_eq(&c.children.borrow()[0], &p.children.borrow()[0]));
    assert_eq!(c.name(), "Top");
    let f = vm.attribute(&c.value(), "onLoad").unwrap();
    assert_eq!(int(&vm.call(&f, &[]).unwrap()), 1);
    // the copy's children are its members, the original's are its own
    let a = get(&mut vm, &c.value(), "Ok");
    let b = get(&mut vm, &p.value(), "Ok");
    assert!(!Rc::ptr_eq(&widget_of(&a).unwrap(), &widget_of(&b).unwrap()));
}

// setColor with an object that has r, g, b, a in 0..1.
#[test]
fn set_color() {
    let (mut vm, p) = (Vm::new(None), page());
    let boxed = get(&mut vm, &p.value(), "Box");
    let bg = get(&mut vm, &boxed, "bg");
    let color = Object::new("MColorObject");
    color.set("r", Value::Float(1.0));
    color.set("g", Value::Float(0.5));
    color.set("b", Value::Float(0.0));
    color.set("a", Value::Float(2.0)); // clamped to 1
    let f = get(&mut vm, &bg, "setColor");
    vm.call(&f, &[Value::Object(color)]).unwrap();
    let c = widget_of(&bg).unwrap().data.borrow().colors("color")[0];
    assert_eq!((c.r, c.g, c.b, c.a), (255, 128, 0, 255));
}

struct Hooks;

impl RuntimeHooks for Hooks {
    fn context(&self) -> Value {
        Value::string("the context")
    }
    fn special_member(&self, w: &Rc<LiveWidget>, name: &str) -> Option<Rc<dyn Reference>> {
        (name == "classTrick" && w.is("Button")).then(|| gt4rs::vm::Variable::new(Value::Int(99)) as Rc<dyn Reference>)
    }
}

// What the runtime gives a widget: the context, and the members of the widget's class.
#[test]
fn the_runtime_answers_for_a_widget() {
    let hooks: Rc<dyn RuntimeHooks> = Rc::new(Hooks);
    let weak: Weak<dyn RuntimeHooks> = Rc::downgrade(&hooks);
    let p = LiveWidget::build(&parse_layout(PAGE).unwrap(), None, Some(weak));
    let mut vm = Vm::new(None);
    assert_eq!(get(&mut vm, &p.value(), "context").as_string(), "the context");
    let ok = get(&mut vm, &p.value(), "Ok");
    assert_eq!(int(&get(&mut vm, &ok, "classTrick")), 99);
    assert!(get(&mut vm, &p.value(), "classTrick").is_nil()); // not a Button: no such member
}
