//! The program's actors, transitions and watchers (`actors.rs`) driven by `tools/compare/actor_script.txt` on a page made for it
//! (`tools/compare/actors.mproject`), printing what each command answered and a digest of the page after it, in the format of
//! `tools/compare/probe_actors.cpp` (the same on GT4 Revisited's C++ port, with its runtime). Run twice: as the retail game and as
//! Prologue.
//!
//!     GT4_ACTORS_LAYOUT=tools/compare/actors.mproject GT4_ACTORS_SCRIPT=tools/compare/actor_script.txt \
//!         cargo run --release --example actor_dump > rs.txt

use gt4rs::actors::*;
use gt4rs::classes::{scroll_into_view, widget_set_index};
use gt4rs::layout::{Property, parse_layout};
use gt4rs::native::Object;
use gt4rs::vm::{Module, Value, Vm};
use gt4rs::widget::{ACTIVE, LiveWidget, RuntimeHooks, widget_value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::rc::{Rc, Weak};

type W = Rc<LiveWidget>;

struct Stand {
    sounds: RefCell<Vec<String>>,
    context: Value,
    prologue: std::cell::Cell<bool>,
}

impl RuntimeHooks for Stand {
    fn is_prologue(&self) -> bool {
        self.prologue.get()
    }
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

fn arg(page: &W, t: &str) -> Value {
    if t == "nil" {
        return Value::Nil;
    }
    if let Some(path) = t.strip_prefix('@') {
        return widget_value(widget_at(page, path).as_ref());
    }
    match t.parse::<f64>() {
        Ok(d) if t.contains(['.', 'e']) => Value::Float(d as f32),
        Ok(d) => Value::Int(d as i32),
        Err(_) => Value::string(t),
    }
}

fn widget_at(page: &W, path: &str) -> Option<W> {
    let mut cur = Some(page.clone());
    for part in path.split('/') {
        cur = cur.and_then(|c| c.child(part));
    }
    cur
}

fn main() {
    let layout_text =
        std::fs::read(std::env::var("GT4_ACTORS_LAYOUT").expect("GT4_ACTORS_LAYOUT")).expect("the layout");
    let script_text =
        std::fs::read_to_string(std::env::var("GT4_ACTORS_SCRIPT").expect("GT4_ACTORS_SCRIPT")).expect("the script");
    for mode in 0..2 {
        let stand = Rc::new(Stand {
            sounds: RefCell::new(Vec::new()),
            context: Value::Nil,
            prologue: std::cell::Cell::new(mode == 1),
        });
        let hooks: Rc<dyn RuntimeHooks> = stand.clone();
        let weak: Weak<dyn RuntimeHooks> = Rc::downgrade(&hooks);
        let mut vm = Vm::new(None);
        vm.stub_natives = true;
        let layout = parse_layout(&String::from_utf8_lossy(&layout_text)).expect("the layout parses");
        let page = LiveWidget::build(&layout.children()[0], None, Some(weak.clone()));
        let module = Module::new("menu", None, false);
        install_actor_natives(weak.clone(), &module);
        let mut objs: BTreeMap<String, Value> = BTreeMap::new();
        let mut attached: Vec<Value> = Vec::new();
        let digest = |page: &W| {
            let mut s = String::new();
            state(page, &mut s);
            format!("state={:016x}", fnv(&s))
        };
        let mut frame = 0;
        for line in script_text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let t: Vec<&str> = line.split_whitespace().collect();
            let cmd = t[0];
            let mut run = || -> Result<String, ()> {
                let shown = |v: Value| v.to_text();
                Ok(match cmd {
                    "make" => {
                        let args: Vec<Value> = t[3..].iter().map(|x| arg(&page, x)).collect();
                        let class = module.find(t[2]).ok_or(())?.get_value();
                        let v = vm.call(&class, &args).map_err(|_| ())?;
                        objs.insert(t[1].to_string(), v.clone());
                        shown(v)
                    }
                    "attach" => {
                        let w = widget_at(&page, t[2]).ok_or(())?;
                        attach_actor(&w, &objs[t[1]]);
                        attached.push(objs[t[1]].clone());
                        "ok".to_string()
                    }
                    "set" => {
                        let r = vm.member(&objs[t[1]], t[2]).map_err(|_| ())?;
                        match r {
                            Some(r) => {
                                r.set(&mut vm, &arg(&page, t[3])).map_err(|_| ())?;
                                shown(vm.attribute(&objs[t[1]], t[2]).map_err(|_| ())?)
                            }
                            None => "none".to_string(),
                        }
                    }
                    "get" => shown(vm.attribute(&objs[t[1]], t[2]).map_err(|_| ())?),
                    "call" => {
                        let args: Vec<Value> = t[3..].iter().map(|x| arg(&page, x)).collect();
                        let f = vm.attribute(&objs[t[1]], t[2]).map_err(|_| ())?;
                        shown(vm.call(&f, &args).map_err(|_| ())?)
                    }
                    "focus" => {
                        let w = widget_at(&page, t[1]);
                        hooks.set_focus(&page, w.as_ref());
                        String::new()
                    }
                    "put" => {
                        let w = widget_at(&page, t[1]).ok_or(())?;
                        w.set_num("x", t[2].parse::<f64>().unwrap() as f32);
                        w.set_num("y", t[3].parse::<f64>().unwrap() as f32);
                        String::new()
                    }
                    "activate" => {
                        widget_at(&page, t[1]).ok_or(())?.set_state(ACTIVE, t[2] != "0");
                        String::new()
                    }
                    "insens" => {
                        widget_at(&page, t[1]).ok_or(())?.set("insensitive", &Value::Int((t[2] != "0") as i32));
                        String::new()
                    }
                    "topen" => {
                        transition_page_opened(&objs[t[1]]);
                        String::new()
                    }
                    _ => String::new(),
                })
            };
            match cmd {
                "step" => {
                    for _ in 0..t[1].parse::<i32>().unwrap() {
                        for a in &attached {
                            if let Some(h) = a.heap() {
                                step_actor(&mut vm, &*h);
                            }
                        }
                        frame += 1;
                        println!("f\t{mode}\t{frame}\t{}", digest(&page));
                    }
                    continue;
                }
                "tstep" => {
                    let v = objs[t[1]].clone();
                    let (may, shown) = (t[2] != "0", t[3] != "0");
                    for _ in 0..t[4].parse::<i32>().unwrap() {
                        step_transition(&v, may, shown);
                        let p = transition_picture(&v);
                        let mut blocks: u64 = 1469598103934665603;
                        let mut count = 0;
                        if let Some(b) = &p.blocks {
                            count = b.len();
                            for f in b {
                                for c in hex_float(*f).bytes() {
                                    blocks = (blocks ^ c as u64).wrapping_mul(1099511628211);
                                }
                            }
                        }
                        println!(
                            "t\t{mode}\t{}\tphase={} cover={} holds={} defers={} pic={},{},{} blocks={count}:{blocks:016x} cap={} trail={}{}{} {},{}",
                            t[1],
                            transition_phase(&v),
                            hex_float(transition_cover(&v)),
                            transition_holds_pages(&v, may) as i32,
                            transition_defers_focus(&v) as i32,
                            hex_float(p.cover),
                            hex_float(p.page_opacity),
                            hex_float(p.page_scale),
                            p.capture as i32,
                            p.trail as i32,
                            p.trail_black as i32,
                            p.frozen as i32,
                            hex_float(p.trail_ratio),
                            hex_float(p.trail_diff)
                        );
                    }
                    continue;
                }
                "wstep" => {
                    let v = objs[t[1]].clone();
                    let h = v.heap().expect("a watcher");
                    for i in 0..t[2].parse::<i32>().unwrap() {
                        let due = step_watcher(&*h);
                        let mut call = (Value::Nil, Value::Nil);
                        let mut has = false;
                        if due {
                            if let Some(c) = watcher_call(&*h) {
                                call = c;
                                has = true;
                            }
                            watcher_called(&*h);
                        }
                        println!(
                            "w\t{mode}\t{}\t{i} due={} call={} fn={} ctx={} count={}",
                            t[1],
                            due as i32,
                            has as i32,
                            call.0.to_text(),
                            call.1.to_text(),
                            vm.attribute(&v, "count").map(|c| c.to_text()).unwrap_or_default()
                        );
                    }
                    continue;
                }
                _ => {}
            }
            let result = run().unwrap_or_else(|_| "ERR".to_string());
            println!("c\t{mode}\t{line}\t=> {result}\t{}", digest(&page));
        }
    }
    let _ = Object::new("unused");
    let _ = Property::default();
}
