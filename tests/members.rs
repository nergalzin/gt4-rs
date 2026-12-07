// Written here: the classes' members as a script reaches them, with values worked out by hand from the original's rules
// (GT4 Revisited `src/gt4r/menu/widget_classes.cpp`, `widget_class_member`). Every member is also compared with the C++ port on a real
// disc's pages by `tools/compare/compare.sh` (204,000 lines); these run without a disc.

use gt4rs::layout::parse_layout;
use gt4rs::members::widget_class_member;
use gt4rs::vm::{Value, Vm};
use gt4rs::widget::{LiveWidget, RuntimeHooks, widget_value};
use std::cell::RefCell;
use std::rc::{Rc, Weak};

#[derive(Default)]
struct Mock {
    focus: RefCell<Vec<String>>,
}

impl RuntimeHooks for Mock {
    fn set_focus(&self, _page: &Rc<LiveWidget>, w: Option<&Rc<LiveWidget>>) {
        self.focus.borrow_mut().push(w.map_or("none".into(), |w| w.name()));
    }
    fn set_index(&self, w: &Rc<LiveWidget>, index: i32, notify: bool) {
        gt4rs::classes::widget_set_index(self, None, w, index, notify);
    }
}

fn page(text: &str) -> (Rc<Mock>, Rc<LiveWidget>) {
    let m = Rc::new(Mock::default());
    let hooks: Rc<dyn RuntimeHooks> = m.clone();
    let weak: Weak<dyn RuntimeHooks> = Rc::downgrade(&hooks);
    (m, LiveWidget::build(&parse_layout(text).unwrap(), None, Some(weak)))
}

fn call(vm: &mut Vm, w: &Rc<LiveWidget>, name: &str, args: &[Value]) -> Value {
    let f = widget_class_member(w, name).unwrap_or_else(|| panic!("no member {name}")).get(vm).unwrap();
    vm.call(&f, args).unwrap()
}

fn read(vm: &mut Vm, w: &Rc<LiveWidget>, name: &str) -> Value {
    widget_class_member(w, name).unwrap_or_else(|| panic!("no member {name}")).get(vm).unwrap()
}

fn write(vm: &mut Vm, w: &Rc<LiveWidget>, name: &str, v: Value) {
    widget_class_member(w, name).unwrap_or_else(|| panic!("no member {name}")).set(vm, &v).unwrap();
}

const LAYOUT: &str = r#"RootWindow { name string {"P"} geometry rectangle {0 0 640 480} children [6] {
  SelectBox { name string {"S"} geometry rectangle {0 0 300 40} direction digit {0} spacing digit {6} has_script digit {1} children [3] {
    Button { name string {"r0"} geometry rectangle {0 0 60 40} }
    Button { name string {"r1"} geometry rectangle {0 0 60 40} }
    Button { name string {"r2"} geometry rectangle {0 0 60 40} } } }
  ScaleBar { name string {"B"} geometry rectangle {0 0 100 10} min digit {0} max digit {10} step digit {4} value digit {9} }
  ListBox { name string {"L"} geometry rectangle {0 0 100 50} direction digit {1} spacing digit {2} }
  InputTextFace { name string {"In"} geometry rectangle {0 0 100 20} value string {"aéb"} max_input_length digit {6} }
  ImageFace { name string {"Pic"} geometry rectangle {0 0 30 30} }
  Composite { name string {"Pack"} geometry rectangle {0 0 200 60} children [3] {
    Composite { name string {"a"} geometry rectangle {0 0 20 20} }
    Composite { name string {"b"} geometry rectangle {0 0 30 10} }
    Composite { name string {"c"} geometry rectangle {0 0 25 15} } } } } }"#;

// incIndex / decIndex move the chosen row and answer whether it moved; Count and getItem read the rows.
#[test]
fn a_select_box_moves_and_counts() {
    let (_m, p) = page(LAYOUT);
    let (mut vm, s) = (Vm::new(None), p.child("S").unwrap());
    assert_eq!(call(&mut vm, &s, "Count", &[]).as_float(), 3.0);
    assert_eq!(call(&mut vm, &s, "incIndex", &[]).as_float(), 1.0);
    assert_eq!(s.index(), 1);
    assert_eq!(call(&mut vm, &s, "decIndex", &[]).as_float(), 1.0);
    assert_eq!(call(&mut vm, &s, "decIndex", &[]).as_float(), 0.0); // held at the start: no `repeat`
    assert_eq!(s.index(), 0);
    let row = call(&mut vm, &s, "getItem", &[Value::Int(2)]);
    assert_eq!(row.to_text(), widget_value(Some(&s.child("r2").unwrap())).to_text());
    assert!(call(&mut vm, &s, "getItem", &[Value::Int(7)]).is_nil());
}

// callFocus puts the page's focus on the chosen row; outFocus takes it off when it is on one of the box's.
#[test]
fn a_select_box_takes_and_gives_the_focus() {
    let (m, p) = page(LAYOUT);
    let (mut vm, s) = (Vm::new(None), p.child("S").unwrap());
    call(&mut vm, &s, "incIndex", &[]);
    call(&mut vm, &s, "callFocus", &[widget_value(Some(&p))]);
    assert_eq!(m.focus.borrow().last().unwrap(), "r1");
    p.focus.borrow_mut().focus = Rc::downgrade(&s.child("r1").unwrap());
    call(&mut vm, &s, "outFocus", &[widget_value(Some(&p))]);
    assert_eq!(m.focus.borrow().last().unwrap(), "none");
}

// A scale bar's value is held to its range when set; incValue goes a step (the bar's own, or the one given).
#[test]
fn a_scale_bar_holds_its_value_to_its_range() {
    let (_m, p) = page(LAYOUT);
    let (mut vm, b) = (Vm::new(None), p.child("B").unwrap());
    write(&mut vm, &b, "value", Value::Int(40));
    assert_eq!(read(&mut vm, &b, "value").as_float(), 10.0);
    write(&mut vm, &b, "value", Value::Float(2.5));
    call(&mut vm, &b, "incValue", &[]); // + step 4
    assert_eq!(read(&mut vm, &b, "value").as_float(), 6.5);
    call(&mut vm, &b, "decValue", &[Value::Int(10)]);
    assert_eq!(read(&mut vm, &b, "value").as_float(), 0.0);
    write(&mut vm, &b, "value", Value::Float(2.5));
    assert_eq!(read(&mut vm, &b, "index").as_float(), 3.0); // rounded half away from zero
}

// A list box: its rows are counted, kept up to the count, and have flags of their own.
#[test]
fn a_list_box_keeps_its_rows_and_their_flags() {
    let (_m, p) = page(LAYOUT);
    let (mut vm, l) = (Vm::new(None), p.child("L").unwrap());
    call(&mut vm, &l, "setItemCount", &[Value::Int(4)]);
    assert_eq!(call(&mut vm, &l, "getItemCount", &[]).as_float(), 4.0);
    call(&mut vm, &l, "setItemVisible", &[Value::Int(2), Value::Int(1)]);
    call(&mut vm, &l, "setItemInsensitive", &[Value::Int(2)]); // no value: set
    assert_eq!(call(&mut vm, &l, "getItemVisible", &[Value::Int(2)]).as_float(), 1.0);
    assert_eq!(call(&mut vm, &l, "getItemInsensitive", &[Value::Int(2)]).as_float(), 1.0);
    assert_eq!(call(&mut vm, &l, "getItemVisible", &[Value::Int(1)]).as_float(), 0.0);
    assert_eq!(call(&mut vm, &l, "getItemVisible", &[Value::Int(9)]).as_float(), 0.0); // no such row
    call(&mut vm, &l, "setItemCount", &[Value::Int(2)]);
    assert_eq!(call(&mut vm, &l, "getItemCount", &[]).as_float(), 2.0);
    call(&mut vm, &l, "enterDragMode", &[]);
    assert_eq!(read(&mut vm, &l, "drag_index").as_float(), l.num_or("focus_index", -1.0));
    call(&mut vm, &l, "leaveDragMode", &[]);
    assert_eq!(read(&mut vm, &l, "drag_index").as_float(), -1.0);
}

// The typed text goes in at the place, at most `max_input_length` bytes of it; backspace takes a whole letter.
#[test]
fn an_input_face_types_and_deletes_whole_letters() {
    let (_m, p) = page(LAYOUT);
    let (mut vm, f) = (Vm::new(None), p.child("In").unwrap());
    let text = |f: &Rc<LiveWidget>| f.data.borrow().text("value", "");
    call(&mut vm, &f, "left", &[]); // before the b
    call(&mut vm, &f, "backspace", &[]); // takes the é, both of its bytes
    assert_eq!(text(&f), "ab");
    call(&mut vm, &f, "putString", &[Value::string("xyzw")]); // room for 4 more: it holds six
    assert_eq!(text(&f), "axyzwb");
    call(&mut vm, &f, "putString", &[Value::string("q")]); // full
    assert_eq!(text(&f), "axyzwb");
}

// texcoord edges: the whole picture until set; setting one moves the two corners on that side.
#[test]
fn a_picture_edge_moves_its_two_corners() {
    let (_m, p) = page(LAYOUT);
    let (mut vm, f) = (Vm::new(None), p.child("Pic").unwrap());
    assert_eq!(read(&mut vm, &f, "texcoord_right").as_float(), 1.0);
    assert_eq!(read(&mut vm, &f, "texcoord_top").as_float(), 0.0);
    write(&mut vm, &f, "texcoord_right", Value::Float(0.25));
    assert_eq!(read(&mut vm, &f, "texcoord_right").as_float(), 0.25);
    let d = f.data.borrow();
    let t = d.find("texcoord").unwrap();
    // clockwise from the top left: the right edge is the corners 1 and 2, their u
    assert_eq!((t.items[1].values[0].as_str(), t.items[2].values[0].as_str()), ("0.25", "0.25"));
    assert_eq!((t.items[0].values[0].as_str(), t.items[3].values[0].as_str()), ("0", "0"));
}

// arrangeColAuto(per row, x gap, y gap): the children in rows of that many; a child's place is its column (row) times its OWN size plus
// the gap (not the column's widest), the box as tall as the lowest bottom.
#[test]
fn a_box_arranges_its_children_in_rows() {
    let (_m, p) = page(LAYOUT);
    let (mut vm, b) = (Vm::new(None), p.child("Pack").unwrap());
    call(&mut vm, &b, "arrangeColAuto", &[Value::Int(2), Value::Int(5), Value::Int(3)]);
    let at = |n: &str| {
        let r = b.child(n).unwrap().rect().unwrap();
        (r.x, r.y)
    };
    assert_eq!((at("a"), at("b"), at("c")), ((0.0, 0.0), (35.0, 0.0), (0.0, 18.0))); // 1 * (30 + 5); 1 * (15 + 3)
    assert_eq!(b.rect().unwrap().h, 33.0); // 18 + 15
}
