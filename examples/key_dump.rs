//! Drives the classes' keys and frames on the live widgets of four projects and prints a digest of every widget's properties after
//! each step, in the format of `tools/compare/probe_keys.cpp` (the same on GT4 Revisited's C++ port, with its runtime). The runtime
//! here is a small stand-in that does what the original's does with these calls when no script is behind the widgets.
//!
//!     cargo run --release --example key_dump -- "GT4-SPECII-1.10.iso" > rs.txt
//! With GT4_DUMP_DIR set the whole state of each step is written there too.

use gt4rs::classes::*;
use gt4rs::disc::Disc;
use gt4rs::layout::{Property, parse_layout};
use gt4rs::native::{Object, object_value};
use gt4rs::vm::{Value, Variable, Vm};
use gt4rs::widget::{Key, ListItem, LiveWidget, RuntimeHooks};
use std::cell::RefCell;
use std::fmt::Write;
use std::rc::{Rc, Weak};

type W = Rc<LiveWidget>;

/// What the original's runtime does with the classes' calls when no script is behind the widgets: the focus is the page's (and a
/// widget focused is scrolled into view), a sound is written down, a call finds no function to call.
struct Stand {
    sounds: RefCell<Vec<String>>,
    context: Value,
}

impl RuntimeHooks for Stand {
    fn context(&self) -> Value {
        self.context.clone()
    }
    fn sound(&self, object: &str, method: &str, args: &[Value]) {
        let mut s = format!("{object}.{method}(");
        for a in args {
            let _ = write!(s, "{},", a.to_text());
        }
        s.push(')');
        self.sounds.borrow_mut().push(s);
    }
    fn set_focus(&self, page: &W, w: Option<&W>) {
        let before = page.focus.borrow().focus.upgrade();
        let same = match (&before, w) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        };
        if same {
            return;
        }
        page.focus.borrow_mut().focus = w.map(Rc::downgrade).unwrap_or_default();
        if let Some(w) = w {
            scroll_into_view(w);
        }
    }
    fn set_index(&self, w: &W, index: i32, notify: bool) {
        widget_set_index(self, None, w, index, notify);
    }
    fn navigate_sound(&self, page: &W) {
        let name =
            if page.has("navigate_sound") { page.data.borrow().text("navigate_sound", "") } else { "cursor".into() };
        if !name.is_empty() {
            self.sound("sound", "play", &[Value::string(name)]);
        }
    }
}

fn path_of(w: &W) -> String {
    let mut p = String::new();
    let mut x = Some(w.clone());
    while let Some(w) = x {
        let up = w.parent_widget();
        let i = up.as_ref().map_or(0, |u| u.children.borrow().iter().position(|c| Rc::ptr_eq(c, &w)).unwrap_or(0));
        p = format!("{}{p}", if up.is_some() { format!("/{i}") } else { String::new() });
        x = up;
    }
    if p.is_empty() { "/".into() } else { p }
}

fn prop(o: &mut String, p: &Property) {
    let _ = write!(o, "{}|{}|", p.name, p.ty);
    for v in &p.values {
        let _ = write!(o, "{v},");
    }
    if p.is_list {
        o.push('L');
    }
    for i in &p.items {
        o.push('{');
        prop(o, i);
        o.push('}');
    }
}

/// C's `%a` of a float made a double.
fn hex_float(v: f32) -> String {
    let d = v as f64;
    if d == 0.0 {
        return if d.is_sign_negative() { "-0x0p+0".into() } else { "0x0p+0".into() };
    }
    let bits = d.to_bits();
    let sign = if bits >> 63 != 0 { "-" } else { "" };
    let exp = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    let mut m = format!("{frac:013x}");
    while m.ends_with('0') {
        m.pop();
    }
    let (lead, e) = if exp == 0 { (0, -1022) } else { (1, exp - 1023) };
    format!("{sign}0x{lead}{}{m}p{}{e}", if m.is_empty() { "" } else { "." }, if e >= 0 { "+" } else { "" })
}

fn state(w: &W, o: &mut String) {
    let _ = writeln!(
        o,
        "{} {} st={} sc={:.6},{:.6}",
        path_of(w),
        w.ty(),
        w.state.get(),
        w.scroll.get() as f64,
        w.scroll_target.get() as f64
    );
    for p in w.data.borrow().properties.iter().filter(|p| p.name != "children") {
        prop(o, p);
        o.push(';');
    }
    o.push('\n');
    for it in &w.list.borrow().items {
        let _ = write!(
            o,
            " item {} {} {} {} {}{}{}{} u{}",
            hex_float(it.x),
            hex_float(it.y),
            hex_float(it.w),
            hex_float(it.h),
            it.visible as i32,
            it.active as i32,
            it.insensitive as i32,
            it.widget.is_some() as i32,
            it.update
        );
    }
    o.push('\n');
    let kids: Vec<W> = w.children.borrow().clone();
    for c in &kids {
        state(c, o);
    }
}

fn fnv(s: &str) -> u64 {
    let mut h: u64 = 1469598103934665603;
    for &c in s.as_bytes() {
        h = (h ^ c as u64).wrapping_mul(1099511628211);
    }
    h
}

fn collect_all(w: &W, out: &mut Vec<W>) {
    out.push(w.clone());
    for c in w.children.borrow().iter() {
        collect_all(c, out);
    }
}

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: key_dump <disc.iso>");
        std::process::exit(2);
    };
    let disc = Disc::open(path).expect("the disc opens");
    let dir = std::env::var("GT4_DUMP_DIR").ok();
    let stand = Rc::new(Stand { sounds: RefCell::new(Vec::new()), context: Value::Object(Object::new("context")) });
    let hooks: Rc<dyn RuntimeHooks> = stand.clone();
    let weak: Weak<dyn RuntimeHooks> = Rc::downgrade(&hooks);
    let mut vm = Vm::new(None);
    vm.stub_natives = true;
    let keys = [
        Key::Right,
        Key::Left,
        Key::Down,
        Key::Up,
        Key::Accept,
        Key::Down,
        Key::Cancel,
        Key::Accept,
        Key::Down,
        Key::Accept,
        Key::Up,
        Key::Up,
        Key::Down,
        Key::Down,
        Key::Down,
        Key::Down,
        Key::Down,
        Key::Down,
        Key::Right,
        Key::Right,
        Key::Right,
        Key::Right,
        Key::Right,
        Key::Right,
    ];
    for project in ["cursor", "quick-event", "setting", "gtmode", "synthetic"] {
        // "synthetic" is tools/compare/synthetic.mproject, given by GT4_SYNTHETIC: the scrolling classes with the parts a script gives
        // them in the game (rows in the select boxes, a clip and a space), which no layout on the disc has.
        let data = if project == "synthetic" {
            std::fs::read(std::env::var("GT4_SYNTHETIC").expect("GT4_SYNTHETIC")).expect("the synthetic project")
        } else {
            disc.read(&format!("projects/{project}/{project}.mproject")).expect("the project is on the disc")
        };
        let layout = parse_layout(&String::from_utf8_lossy(&data)).expect("the layout parses");
        for (p, page_layout) in layout.children().iter().enumerate() {
            let id = format!("{project}#{p}");
            let page = LiveWidget::build(page_layout, None, Some(weak.clone()));
            let mut all = Vec::new();
            collect_all(&page, &mut all);
            for w in all.iter().filter(|w| w.is("ListBox")) {
                {
                    let mut l = w.list.borrow_mut();
                    l.items.resize_with(8, ListItem::default);
                    l.items[3].insensitive = true;
                }
                w.set_int("focus_index", 0);
            }
            // The things a script sets and the layouts do not: how far a scroll box's list is to go, a progress bar's value.
            for w in &all {
                if w.is("ScrollBox") {
                    w.scroll_target.set(-17.0);
                }
                if w.is("ProgressFace") {
                    let bar = Object::new("MProgress");
                    bar.set("value", Value::Float(0.5));
                    w.extras.borrow_mut().insert("progress".into(), Variable::new(object_value(bar)));
                }
            }
            let mut focusable = Vec::new();
            collect_focusable(&page, &mut focusable);
            let mut foc: Vec<W> = Vec::new();
            let add = |w: &W, foc: &mut Vec<W>| {
                if !foc.iter().any(|f| Rc::ptr_eq(f, w)) {
                    foc.push(w.clone());
                }
            };
            for w in focusable.iter().take(6) {
                add(w, &mut foc);
            }
            for w in all.iter().filter(|w| w.is("ListBox") || w.is("SelectBox") || w.is("SelectBar")) {
                add(w, &mut foc);
            }
            // Inside each scroll window and scroll box: the first three widgets that take the focus (the window follows the focus).
            for c in all.iter().filter(|c| c.is("ScrollWindow") || c.is("ScrollBox")) {
                let mut taken = 0;
                for f in &focusable {
                    let mut inside = false;
                    let mut u = f.parent_widget();
                    while let Some(x) = u {
                        inside |= Rc::ptr_eq(&x, c);
                        u = x.parent_widget();
                    }
                    if inside {
                        taken += 1;
                        if taken <= 3 {
                            add(f, &mut foc);
                        }
                    }
                }
            }
            let mut sounds_seen = 0;
            for (done, w) in foc.iter().enumerate() {
                hooks.set_focus(&page, Some(w));
                for (n, &k) in keys.iter().enumerate() {
                    let r = if w.is("ListBox") {
                        list_key_after(&*hooks, w, k)
                    } else {
                        let mut r = widget_key(&*hooks, &mut vm, w, k);
                        if !r && w.is("ScaleBar") {
                            r = scale_bar_key_after(&*hooks, w, k);
                        }
                        r
                    };
                    for _ in 0..3 {
                        step_widgets(&*hooks, &page);
                    }
                    let mut s = String::new();
                    state(&page, &mut s);
                    let mut snd = String::new();
                    for c in stand.sounds.borrow().iter().skip(sounds_seen) {
                        snd += c;
                    }
                    sounds_seen = stand.sounds.borrow().len();
                    println!(
                        "step\t{id}\t{}\tf{done} k{n} r={}\tstate={:016x} len={}\tsounds={snd}",
                        path_of(w),
                        r as i32,
                        fnv(&s),
                        s.len()
                    );
                    if let Some(d) = &dir {
                        std::fs::write(format!("{d}/{id}_f{done}_k{n}_rs.txt"), &s).expect("write");
                    }
                }
            }
        }
    }
}
