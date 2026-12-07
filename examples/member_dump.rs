//! Calls every member the classes register (`widget_class_member`) on every widget of four projects and of a page made for it
//! (`tools/compare/synthetic.mproject`) and prints what each answered and a digest of the page after it, in the format of
//! `tools/compare/probe_members.cpp` (the same on GT4 Revisited's C++ port, with its runtime). The names are
//! `tools/compare/member_names.txt` (GT4_NAMES): every name the original's function mentions.
//!
//!     GT4_NAMES=tools/compare/member_names.txt GT4_SYNTHETIC=tools/compare/synthetic.mproject \
//!         cargo run --release --example member_dump -- "GT4-SPECII-1.10.iso" > rs.txt

use gt4rs::classes::*;
use gt4rs::disc::Disc;
use gt4rs::layout::{Property, parse_layout};
use gt4rs::members::widget_class_member;
use gt4rs::vm::{Kind, Value, Vm};
use gt4rs::widget::{LiveWidget, RuntimeHooks, widget_of, widget_value};
use std::cell::RefCell;
use std::fmt::Write;
use std::rc::{Rc, Weak};

type W = Rc<LiveWidget>;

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
    let _ = write!(
        o,
        "{} {} st={} sc={:.6},{:.6}",
        path_of(w),
        w.ty(),
        w.state.get(),
        w.scroll.get() as f64,
        w.scroll_target.get() as f64
    );
    let focus = w.focus.borrow().focus.upgrade();
    if let Some(f) = focus {
        let _ = write!(o, " focus={}", path_of(&f));
    }
    o.push('\n');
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
        eprintln!("usage: member_dump <disc.iso>");
        std::process::exit(2);
    };
    let disc = Disc::open(path).expect("the disc opens");
    let names: Vec<String> = std::fs::read_to_string(std::env::var("GT4_NAMES").expect("GT4_NAMES"))
        .expect("the names")
        .lines()
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect();
    let stand = Rc::new(Stand { sounds: RefCell::new(Vec::new()), context: Value::Nil });
    let hooks: Rc<dyn RuntimeHooks> = stand.clone();
    let weak: Weak<dyn RuntimeHooks> = Rc::downgrade(&hooks);
    let mut vm = Vm::new(None);
    vm.stub_natives = true; // as the runtime sets it: what is not written stands in and is counted
    for project in ["cursor", "quick-event", "setting", "gtmode", "synthetic"] {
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
            for w in all.iter().filter(|w| w.is("ScrollBox")) {
                w.scroll_target.set(-17.0);
            }
            for w in &all {
                let mut hit = false;
                for name in &names {
                    let Some(r) = widget_class_member(w, name) else { continue };
                    let mut out = String::new();
                    hit = true;
                    let mut step = |what: &str, result: &str| {
                        let _ = writeln!(out, "m\t{id}\t{}\t{name}\t{what}\t{result}", path_of(w));
                    };
                    let shown = |v: Result<Value, _>| v.map_or("ERR".to_string(), |v| v.to_text());
                    match r.get(&mut vm) {
                        Ok(v) if v.kind() == Kind::Function => {
                            // The page's last child, unless it is the widget or holds it (appending that would make a loop in the tree).
                            let mut other = page.children.borrow().last().cloned();
                            let mut up = Some(w.clone());
                            while let Some(u) = up {
                                if other.as_ref().is_some_and(|l| Rc::ptr_eq(l, &u)) {
                                    other = None;
                                }
                                up = u.parent_widget();
                            }
                            // A new widget for the sorts' inserts: a copy of the first leaf, named so it sorts before the rows.
                            let fresh =
                                all.iter().find(|l| l.children.borrow().is_empty() && !Rc::ptr_eq(l, w)).map(|l| {
                                    let c = l.copy();
                                    c.rename("aa_new");
                                    c
                                });
                            // The script's own comparisons, for the sorts: by the widgets' names.
                            let name_of = |x: &Value| widget_of(x).map(|y| y.name()).unwrap_or_default();
                            let less = Vm::native("less", move |_, _, a| {
                                Ok(Value::Int((name_of(&a[0]) < name_of(&a[1])) as i32))
                            });
                            let same = Vm::native("same", move |_, _, a| {
                                Ok(Value::Int((name_of(&a[0]) == name_of(&a[1])) as i32))
                            });
                            let flags = Value::array(vec![Value::Int(1), Value::Int(0), Value::Int(1), Value::Int(1)]);
                            let pairs = Value::array(vec![
                                Value::array(vec![Value::Float(1.25), Value::Float(2.5)]),
                                Value::array(vec![Value::Int(3), Value::Int(4)]),
                            ]);
                            let sets: Vec<(&str, Vec<Value>)> = vec![
                                ("callA", vec![Value::Int(2), Value::Float(1.5), Value::string("x\u{e9}")]),
                                ("callB", vec![widget_value(other.as_ref()), Value::Int(1), Value::Int(0)]),
                                ("callC", vec![widget_value(fresh.as_ref()), less.clone(), same]),
                                ("callD", vec![less]),
                                ("callE", vec![Value::string("abcd\u{e9}f")]),
                                ("callF", vec![flags]),
                                ("callG", vec![pairs, Value::Int(1)]),
                                ("callH", vec![Value::string("piece/x.mdl"), Value::Int(1), Value::Int(0)]),
                            ];
                            for (what, args) in &sets {
                                let res = shown(vm.call(&v, args));
                                step(what, &res);
                            }
                        }
                        Ok(v) => {
                            step("read", &v.to_text());
                            let _ = r.set(&mut vm, &Value::Float(0.57));
                            let now = shown(r.get(&mut vm));
                            step("write.57", &now);
                            let _ = r.set(&mut vm, &Value::Int(2));
                            let now = shown(r.get(&mut vm));
                            step("write2", &now);
                        }
                        Err(_) => step("ERR", ""),
                    }
                    {
                        let mut s = String::new();
                        state(w, &mut s);
                        let _ = writeln!(out, "w\t{id}\t{}\t{name}\tstate={:016x}", path_of(w), fnv(&s));
                    }
                    print!("{out}");
                }
                // The widget after all its members (a digest of every property of it and below it).
                if hit {
                    let mut s = String::new();
                    state(w, &mut s);
                    println!("near\t{id}\t{}\tstate={:016x} len={}", path_of(w), fnv(&s), s.len());
                }
            }
            let mut whole = String::new();
            state(&page, &mut whole);
            println!("page\t{id}\tstate={:016x} len={}", fnv(&whole), whole.len());
        }
    }
}
