// Written here: the actors, transitions and watchers as a script makes and drives them, with values worked out by hand from the
// original's rules (GT4 Revisited `src/gt4r/menu/actors.cpp`). They are also compared with the C++ port, command by command, by
// `tools/compare/compare.sh` (about 5,900 lines); these run without it.

use gt4rs::actors::*;
use gt4rs::layout::parse_layout;
use gt4rs::vm::{Module, Value, Vm};
use gt4rs::widget::{ACTIVE, LiveWidget, RuntimeHooks, widget_value};
use std::rc::{Rc, Weak};

struct Mock;
impl RuntimeHooks for Mock {}

const LAYOUT: &str = r#"RootWindow { name string {"P"} geometry rectangle {0 0 640 480} children [3] {
  ColorFace { name string {"F"} geometry rectangle {10 20 100 50} color [1] { RGBA {200 100 50 255} } }
  ImageFace { name string {"I"} geometry rectangle {30 40 60 30} }
  TextFace { name string {"T"} geometry rectangle {0 100 200 20} text string {"aéb"} } } }"#;

struct World {
    _hooks: Rc<dyn RuntimeHooks>,
    page: Rc<LiveWidget>,
    module: Rc<Module>,
    vm: Vm,
}

fn world() -> World {
    let hooks: Rc<dyn RuntimeHooks> = Rc::new(Mock);
    let weak: Weak<dyn RuntimeHooks> = Rc::downgrade(&hooks);
    let page = LiveWidget::build(&parse_layout(LAYOUT).unwrap(), None, Some(weak.clone()));
    let module = Module::new("menu", None, false);
    install_actor_natives(weak, &module);
    let mut vm = Vm::new(None);
    vm.stub_natives = true;
    World { _hooks: hooks, page, module, vm }
}

impl World {
    fn make(&mut self, class: &str, args: &[Value]) -> Value {
        let c = self.module.find(class).unwrap_or_else(|| panic!("no {class}")).get_value();
        self.vm.call(&c, args).unwrap()
    }
    fn set(&mut self, of: &Value, name: &str, v: Value) {
        self.vm.member(of, name).unwrap().expect("a member").set(&mut self.vm, &v).unwrap();
    }
    fn get(&mut self, of: &Value, name: &str) -> Value {
        self.vm.attribute(of, name).unwrap()
    }
    fn call(&mut self, of: &Value, name: &str) {
        let f = self.vm.attribute(of, name).unwrap();
        self.vm.call(&f, &[]).unwrap();
    }
    fn widget(&self, name: &str) -> Rc<LiveWidget> {
        self.page.child(name).unwrap()
    }
    fn step(&mut self, actor: &Value, n: usize) {
        for _ in 0..n {
            step_actor(&mut self.vm, &*actor.heap().unwrap());
        }
    }
}

// The fade starts at its destination (0) and, coming in, climbs to the source (1) by 1/30 a picture, then stops.
#[test]
fn a_fade_climbs_to_its_source_and_stops() {
    let mut w = world();
    let f = w.widget("F");
    let actor = w.make("MFadeActor", &[widget_value(Some(&f))]);
    assert_eq!(f.num("opacity"), 0.0);
    attach_actor(&f, &actor);
    w.step(&actor, 1);
    assert!((f.num("opacity") - 1.0 / 30.0).abs() < 1e-6);
    w.step(&actor, 40);
    assert_eq!(f.num("opacity"), 1.0);
    // `out` makes it go back to the destination, and `period` says how many seconds that takes
    w.set(&actor, "period", Value::Int(1));
    w.set(&actor, "out", Value::Int(1));
    w.step(&actor, 30);
    assert!((f.num("opacity") - 0.5).abs() < 1e-4, "{}", f.num("opacity")); // 30 of 60 pictures
    assert_eq!(w.get(&actor, "period").as_float(), 1.0);
}

// A move goes to where `out` says by `ratio` of what is left (the widget's own place is the source).
#[test]
fn a_move_eases_toward_its_destination() {
    let mut w = world();
    let i = w.widget("I");
    let actor = w.make("MMoveActor", &[widget_value(Some(&i)), Value::Int(200), Value::Int(300)]);
    attach_actor(&i, &actor);
    w.step(&actor, 3); // `out` is off: it stays at its source
    assert_eq!(i.rect().unwrap().x, 30.0);
    w.set(&actor, "out", Value::Int(1));
    w.step(&actor, 1);
    let r = i.rect().unwrap();
    assert_eq!((r.x, r.y), (30.0 + 170.0 * 0.2, 40.0 + 260.0 * 0.2));
    w.call(&actor, "warp");
    let r = i.rect().unwrap();
    assert_eq!((r.x, r.y), (200.0, 300.0));
}

// Only the widget's own actor steps: one that was replaced does nothing.
#[test]
fn an_actor_steps_only_while_it_is_the_widgets() {
    let mut w = world();
    let f = w.widget("F");
    let first = w.make("MFadeActor", &[widget_value(Some(&f))]);
    let second = w.make("MFadeActor", &[widget_value(Some(&f))]);
    attach_actor(&f, &first);
    attach_actor(&f, &second);
    w.step(&first, 5);
    assert_eq!(f.num("opacity"), 0.0);
    w.step(&second, 5);
    assert!(f.num("opacity") > 0.0);
    attach_actor(&f, &Value::Nil);
    let before = f.num("opacity");
    w.step(&second, 5);
    assert_eq!(f.num("opacity"), before);
}

// The text actor shows a byte more each picture. A cut inside a letter of two bytes shows as the replacement character here (the
// original keeps the stray byte, which a `String` cannot), and the whole text comes when the count reaches its length.
#[test]
fn a_text_is_shown_a_letter_more_each_picture() {
    let mut w = world();
    let t = w.widget("T");
    let actor = w.make("MTextActor", &[widget_value(Some(&t))]);
    attach_actor(&t, &actor);
    let text = |t: &Rc<LiveWidget>| t.data.borrow().text("text", "");
    let mut seen = Vec::new();
    for _ in 0..5 {
        w.step(&actor, 1);
        seen.push(text(&t));
    }
    // (the text is 4 bytes: the whole of it comes on the picture that shows the third)
    assert_eq!(seen, ["", "a", "a\u{fffd}", "aéb", "aéb"]);
    w.step(&actor, 3);
    assert_eq!(text(&t), "aéb"); // done: start and end are -1
}

// A watcher is due every `interval` frames, one call at a time; `count` is how many were made.
#[test]
fn a_watcher_is_due_every_interval_frames() {
    let mut w = world();
    let watcher = w.make("MScriptWatcher", &[Value::Nil, Value::Nil]);
    w.set(&watcher, "interval", Value::Int(3));
    let h = watcher.heap().unwrap();
    let due: Vec<bool> = (0..4).map(|_| step_watcher(&*h)).collect();
    assert_eq!(due, [false, false, true, false]); // waiting for the call that was made
    watcher_called(&*h);
    assert_eq!(w.get(&watcher, "count").as_float(), 1.0);
    let due: Vec<bool> = (0..3).map(|_| step_watcher(&*h)).collect();
    assert_eq!(due, [false, false, true]);
}

// A colour transition covers by 1/15 a picture, waits covered, and uncovers when the page is ready.
#[test]
fn a_colour_transition_covers_and_uncovers() {
    let mut w = world();
    let t = w.make("MColorTransition", &[]);
    assert_eq!(transition_phase(&t), -1); // not started
    w.call(&t, "panOutIn");
    assert_eq!(transition_phase(&t), 0);
    step_transition(&t, false, true);
    assert!((transition_cover(&t) - 1.0 / 15.0).abs() < 1e-6);
    for _ in 0..20 {
        step_transition(&t, false, true);
    }
    assert_eq!((transition_phase(&t), transition_cover(&t)), (1, 1.0)); // covered, waiting for the page
    assert!(transition_holds_pages(&t, false));
    assert!(!transition_holds_pages(&t, true));
    step_transition(&t, true, true);
    assert_eq!(transition_phase(&t), 2);
    for _ in 0..20 {
        step_transition(&t, true, true);
    }
    assert_eq!(transition_phase(&t), -1); // done
    assert_eq!(transition_cover(&t), 0.0);
}

// A block transition keeps 32 x 24 timers, each from 1 plus its column's delay (slope 2: 0 .. 2) plus a part of `range`, falling by 2/15.
#[test]
fn a_block_transition_holds_blocks_that_run_out() {
    let mut w = world();
    let t = w.make("MBlockTransition", &[]);
    w.call(&t, "panOut");
    let p = transition_picture(&t);
    assert!(p.capture, "the screen as it was is taken once");
    let blocks = p.blocks.unwrap();
    assert_eq!(blocks.len(), 32 * 24);
    // column 0 has no delay: 1 + random x 0.125; the last column 31/32 x 2 more
    assert!(blocks[0] >= 1.0 && blocks[0] < 1.125);
    assert!(blocks[31] >= 1.0 + 31.0 / 32.0 * 2.0 && blocks[31] < 1.0 + 31.0 / 32.0 * 2.0 + 0.125);
    assert!(!transition_picture(&t).capture);
    step_transition(&t, true, false); // not shown yet: it waits
    assert_eq!(transition_phase(&t), 0);
    step_transition(&t, true, true);
    assert_eq!(transition_phase(&t), 1);
    let _ = ACTIVE;
}
