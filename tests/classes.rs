// Written here: the widget classes' behaviour with values worked out by hand from the original's rules
// (GT4 Revisited `src/gt4r/menu/widget_classes.cpp` and the program addresses it cites). The select boxes and the focus search are
// also compared with the C++ port on a real disc's pages by `tools/compare/compare.sh`; the option menu, the bars and the list box
// are not yet (they need the runtime's keys and frames to be driven the same way on both sides).

use gt4rs::classes::*;
use gt4rs::layout::parse_layout;
use gt4rs::vm::{Value, Variable, Vm};
use gt4rs::widget::{INSENSITIVE, Key, ListItem, LiveWidget, RuntimeHooks};
use std::cell::RefCell;
use std::rc::{Rc, Weak};

/// A runtime that writes down what the classes ask of it.
#[derive(Default)]
struct Mock {
    log: RefCell<Vec<String>>,
    repeated: bool,
}

impl RuntimeHooks for Mock {
    fn context(&self) -> Value {
        Value::string("ctx")
    }
    fn sound(&self, _o: &str, _m: &str, args: &[Value]) {
        self.log.borrow_mut().push(format!("sound:{}", args[0].as_string()));
    }
    fn call_now(&self, _vm: &mut Vm, w: &Rc<LiveWidget>, name: &str, args: Vec<Value>) {
        let a: Vec<String> = args.iter().map(Value::to_text).collect();
        self.log.borrow_mut().push(format!("call:{}:{name}({})", w.name(), a.join(",")));
    }
    fn queue_call(&self, w: &Rc<LiveWidget>, name: &str, args: Vec<Value>) {
        self.log.borrow_mut().push(format!("queue:{}:{name}/{}", w.name(), args.len()));
    }
    fn set_focus(&self, _page: &Rc<LiveWidget>, w: Option<&Rc<LiveWidget>>) {
        self.log.borrow_mut().push(format!("focus:{}", w.map_or("none".into(), |w| w.name())));
    }
    fn key_repeated(&self) -> bool {
        self.repeated
    }
    fn queue_function(&self, _f: Value, args: Vec<Value>, label: String) {
        let a: Vec<String> = args.iter().map(Value::to_text).collect();
        self.log.borrow_mut().push(format!("function:{label}({})", a.join(",")));
    }
}

fn mock() -> (Rc<Mock>, Rc<dyn RuntimeHooks>) {
    let m = Rc::new(Mock::default());
    (m.clone(), m)
}

fn page(text: &str, hooks: &Rc<dyn RuntimeHooks>) -> Rc<LiveWidget> {
    let weak: Weak<dyn RuntimeHooks> = Rc::downgrade(hooks);
    LiveWidget::build(&parse_layout(text).unwrap(), None, Some(weak))
}

fn log(m: &Mock) -> Vec<String> {
    m.log.borrow().clone()
}

// ---- the slider and scale bars

const SLIDER: &str = r#"RootWindow { name string {"P"} geometry rectangle {0 0 640 480} children [1] {
  SliderBar { name string {"S"} geometry rectangle {0 0 100 10} range [2] { digit {1} digit {5} } index digit {3} has_script digit {1} step digit {2} children [1] {
    Composite { name string {"pinch"} geometry rectangle {0 0 20 10} } } } } }"#;

// A slider holds a whole index in its range, moves by `step`, tells the script at once and plays a sound.
#[test]
fn a_slider_moves_by_its_step_and_tells_the_script() {
    let mut vm = Vm::new(None);
    let (m, h) = mock();
    let p = page(SLIDER, &h);
    let s = p.child("S").unwrap();
    assert!(bar_key(&*h, &mut vm, &s, Key::Right)); // 3 + 2
    assert_eq!(s.index(), 5);
    assert_eq!(log(&m), ["sound:param", "call:S:onValueChanged(ctx,5)"]);
    assert!(!bar_key(&*h, &mut vm, &s, Key::Right)); // held at the end: the key goes on
    assert_eq!(s.index(), 5);
    assert_eq!(log(&m).len(), 2);
    s.set_int("repeat", 1);
    assert!(bar_key(&*h, &mut vm, &s, Key::Right)); // wraps: 1 + ((7 - 1) % 5)
    assert_eq!(s.index(), 2);
    assert_eq!(s.num("min"), 1.0); // the range was read once
    assert_eq!(s.num("max"), 5.0);
}

// The pinch slides after the value: 0.4 of what is left each picture, placed along the bar's room.
#[test]
fn the_pinch_slides_after_the_value() {
    let (_m, h) = mock();
    let p = page(SLIDER, &h);
    let s = p.child("S").unwrap();
    arrange_slider(&s); // shown starts at the index: 3
    assert_eq!(s.num("bar_shown"), 3.0);
    s.set_int("index", 5);
    arrange_slider(&s); // 3 + (5 - 3) * 0.4 = 3.8
    assert!((s.num("bar_shown") - 3.8).abs() < 1e-6);
    // room = 100 - 20 = 80, over 4 steps: 20 per step; (3.8 - 1) * 20 = 56
    let x = s.child("pinch").unwrap().rect().unwrap().x;
    assert!((x - 56.0).abs() < 1e-4, "{x}");
}

const SCALE: &str = r#"RootWindow { name string {"P"} geometry rectangle {0 0 640 480} children [1] {
  ScaleBar { name string {"B"} geometry rectangle {0 0 100 10} min digit {0} max digit {10} step digit {4} value digit {9} } } }"#;

// A scale bar's value moves a step along the key (held to its range), and the value and the step are told (queued).
#[test]
fn a_scale_bar_moves_a_step() {
    let mut vm = Vm::new(None);
    let (m, h) = mock();
    let p = page(SCALE, &h);
    let b = p.child("B").unwrap();
    assert!(!bar_key(&*h, &mut vm, &b, Key::Right)); // the script's own handling has the key first
    assert_eq!(log(&m), ["queue:B:onStepChanged/2"]); // a press along it starts a hold
    assert!(scale_bar_key_after(&*h, &b, Key::Right)); // 9 + 4, held to 10
    assert_eq!(b.num("value"), 10.0);
    assert_eq!(
        log(&m),
        ["queue:B:onStepChanged/2", "sound:param", "queue:B:onValueChanged/2", "queue:B:onStepChanged/2"]
    );
    assert!(!scale_bar_key_after(&*h, &b, Key::Right)); // no change: the key goes on
    assert!(scale_bar_key_after(&*h, &b, Key::Left)); // 10 - 4
    assert_eq!(b.num("value"), 6.0);
}

// ---- the option menu

const OPTION: &str = r#"RootWindow { name string {"P"} geometry rectangle {0 0 640 480} children [1] {
  OptionMenu { name string {"Menu"} geometry rectangle {0 0 100 20} index digit {0} has_script digit {1} children [1] {
    Composite { name string {"popup"} geometry rectangle {0 0 100 100} children [1] {
      VBox { name string {"vbox"} geometry rectangle {0 0 100 100} children [3] {
        Composite { name string {"a"} geometry rectangle {0 0 100 20} }
        Composite { name string {"b"} geometry rectangle {0 0 100 20} insensitive digit {1} }
        Composite { name string {"c"} geometry rectangle {0 0 100 20} }
      } } } } } } } }"#;

fn visible(m: &LiveWidget, row: &str) -> f32 {
    m.child("popup").unwrap().child("vbox").unwrap().child(row).unwrap().num_or("visible", 1.0)
}

// Closed, the chosen row shows alone.
#[test]
fn a_closed_option_menu_shows_the_chosen_row() {
    let (_m, h) = mock();
    let menu = page(OPTION, &h).child("Menu").unwrap();
    arrange_option_menu(&menu);
    assert_eq!((visible(&menu, "a"), visible(&menu, "b"), visible(&menu, "c")), (1.0, 0.0, 0.0));
}

// Up and down move the index over the sensitive rows only.
#[test]
fn the_index_skips_insensitive_rows() {
    let (_m, h) = mock();
    let menu = page(OPTION, &h).child("Menu").unwrap();
    assert!(option_move(&menu, 1));
    assert_eq!(menu.index(), 2); // b is insensitive
    assert!(!option_move(&menu, 1)); // held at the end
    assert_eq!(menu.index(), 2);
    assert!(option_move(&menu, -1));
    assert_eq!(menu.index(), 0);
}

// Opening stacks the rows, keeps the list inside the page's band (a twentieth off each edge), puts the focus on the chosen row,
// and fades the popup in; closing with cancel puts the old index back.
#[test]
fn opening_and_closing_an_option_menu() {
    let mut vm = Vm::new(None);
    let (m, h) = mock();
    let p = page(OPTION, &h); // (the page holds its widgets' parents: it must stay)
    let menu = p.child("Menu").unwrap();
    option_open(&*h, &mut vm, &menu);
    let list = menu.child("popup").unwrap().child("vbox").unwrap();
    assert_eq!(menu.num("is_popuped"), 1.0);
    assert_eq!((visible(&menu, "a"), visible(&menu, "b"), visible(&menu, "c")), (1.0, 1.0, 1.0));
    assert_eq!(menu.num("om_total"), 60.0); // three rows of 20
    assert_eq!(list.rect().unwrap().h, 60.0);
    // the band is 24 .. 456 on a page of 480: the list that started at 0 is moved down to 24
    assert_eq!((menu.num("om_min"), menu.num("om_max")), (24.0, 456.0));
    assert_eq!(list.rect().unwrap().y, 24.0);
    assert_eq!(menu.child("popup").unwrap().opacity(), 0.0);
    assert_eq!(log(&m), ["sound:cursor", "call:Menu:onPopupOpen(ctx)", "focus:a"]);
    // the popup fades in by 0.1 a picture
    step_option_menu(&menu);
    assert!((menu.child("popup").unwrap().opacity() - 0.1).abs() < 1e-6);
    // move to the third row, then cancel: the index goes back
    option_move(&menu, 1);
    assert_eq!(menu.index(), 2);
    m.log.borrow_mut().clear();
    option_close(&*h, &mut vm, &menu, true);
    assert_eq!(menu.index(), 0);
    assert_eq!(menu.num("is_popuped"), 0.0);
    assert_eq!(visible(&menu, "c"), 0.0);
    assert_eq!(log(&m), ["sound:cursor", "focus:Menu", "call:Menu:onPopupClosed(ctx)"]);
    // closing with accept keeps the choice and tells the script
    option_open(&*h, &mut vm, &menu);
    option_move(&menu, 1);
    m.log.borrow_mut().clear();
    option_close(&*h, &mut vm, &menu, false);
    assert_eq!(menu.index(), 2);
    assert_eq!(
        log(&m),
        ["sound:cursor", "focus:Menu", "call:Menu:onValueChanged(ctx,2)", "call:Menu:onPopupClosed(ctx)"]
    );
}

// ---- the list box

const LIST: &str = r#"RootWindow { name string {"P"} geometry rectangle {0 0 640 480} children [1] {
  ListBox { name string {"L"} geometry rectangle {0 0 100 50} direction digit {1} spacing digit {2} focus_index digit {0} } } }"#;

fn list_with(items: usize, h: &Rc<dyn RuntimeHooks>) -> Rc<LiveWidget> {
    let l = page(LIST, h).child("L").unwrap();
    for _ in 0..items {
        l.list.borrow_mut().items.push(ListItem::default());
    }
    l
}

// Rows 16 high one pitch (18) apart in a box 50 high: the focused row at the top with a row's room after it is rows 0 to 2.
#[test]
fn a_list_box_puts_the_rows_in_range_and_tells_the_script() {
    let (m, h) = mock();
    let l = list_with(5, &h);
    l.extras
        .borrow_mut()
        .insert("visible_callback".into(), Variable::new(Vm::native("visible_callback", |_, _, _| Ok(Value::Nil))));
    arrange_list(&*h, &l);
    {
        let li = l.list.borrow();
        assert_eq!((li.first, li.last), (0, 2));
        let ys: Vec<f32> = li.items[..3].iter().map(|i| i.y).collect();
        assert_eq!(ys, [0.0, 18.0, 36.0]);
        assert!(li.items[0].active && !li.items[1].active);
        assert!(li.items[..3].iter().all(|i| i.visible) && !li.items[3].visible);
        assert_eq!(li.items[0].w, 16.0); // an item with no size takes the box's row size
    }
    // (the module path leaves the page's own name off, as the original's does)
    assert_eq!(log(&m), ["function:L::visible_callback(ctx,[0, 1, 2])"]);
    // told once: a second picture changes nothing
    m.log.borrow_mut().clear();
    arrange_list(&*h, &l);
    assert!(log(&m).is_empty());
    // the focus on the last row: the list scrolls (eased: 0.2 of the way to -38), the rows in range move
    gt4rs_list_focus(&l, 4);
    arrange_list(&*h, &l);
    assert!((l.scroll.get() - (-7.6)).abs() < 1e-5, "{}", l.scroll.get());
    assert!((l.scroll_target.get() - (-38.0)).abs() < 1e-5);
}

fn gt4rs_list_focus(l: &LiveWidget, i: i32) {
    list_set_focus(l, i);
}

// Rows are passed without counting when insensitive.
#[test]
fn a_list_box_focus_steps_over_insensitive_rows() {
    let (_m, h) = mock();
    let l = list_with(5, &h);
    l.list.borrow_mut().items[1].insensitive = true;
    assert!(lb_step(&l, 1, true));
    assert_eq!(l.num("focus_index"), 2.0);
    assert!(lb_step(&l, 1, false)); // back over 1 to 0
    assert_eq!(l.num("focus_index"), 0.0);
    assert!(!lb_step(&l, 1, false)); // no `repeat`: the move does not happen
    l.set_int("repeat", 1);
    assert!(lb_step(&l, 1, false)); // wraps to the last
    assert_eq!(l.num("focus_index"), 4.0);
    let _ = INSENSITIVE;
}

// ---- the scroll window, and the focus when something goes

#[test]
fn a_scroll_window_keeps_a_widget_in_the_middle_of_its_clip() {
    let (_m, h) = mock();
    let p = page(
        r#"RootWindow { geometry rectangle {0 0 640 480} children [1] {
  ScrollWindow { name string {"W"} geometry rectangle {0 0 100 100} children [1] {
    Composite { name string {"clip"} geometry rectangle {0 0 100 100} children [1] {
      Composite { name string {"space"} geometry rectangle {0 0 100 300} children [1] {
        Button { name string {"b"} geometry rectangle {10 200 40 20} } } } } } } } } }"#,
        &h,
    );
    let w = p.child("W").unwrap();
    let b = w.child("clip").unwrap().child("space").unwrap().child("b").unwrap();
    // along x the space does not exceed the clip: 0; along y (100 - 20) / 2 - 200 = -160, kept within -200 .. 0
    assert_eq!(scroll_window_target(&w, &b), Some((0.0, -160.0)));
    assert_eq!(scroll_window_target(&w, &w), None); // not inside the space
}

#[test]
fn a_focus_on_a_widget_that_is_gone_is_dropped() {
    let (m, h) = mock();
    let p = page(SCALE, &h);
    let b = p.child("B").unwrap();
    p.focus.borrow_mut().focus = Rc::downgrade(&b);
    widget_children_changed(&*h, &p);
    assert!(log(&m).is_empty()); // still inside the page
    // moved to another page: the focus is outside this one
    let other = page(SCALE, &h);
    other.append(&b, None);
    widget_children_changed(&*h, &p);
    assert_eq!(log(&m), ["focus:none"]);
}
