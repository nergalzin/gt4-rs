//! The menu runtime (`runtime.rs`) driven by `tools/compare/runtime_script.txt` on `tools/compare/synthetic.mproject`, printing what each command
//! did in the format of `tools/compare/probe_runtime.cpp` (the same on GT4 Revisited's C++ port). Run twice: as the retail game and as
//! Prologue.
//!
//!     GT4_RT_LAYOUT=tools/compare/synthetic.mproject GT4_RT_SCRIPT=tools/compare/runtime_script.txt \
//!         cargo run --release --example runtime_dump > rs.txt

use gt4rs::actors::{attach_actor, install_actor_natives};
use gt4rs::layout::{Property, parse_layout};
use gt4rs::native::Object;
use gt4rs::runtime::{Pad, Runtime, RuntimeConfig, key_by_name, keysym};
use gt4rs::vm::{Module, Value, Vm};
use gt4rs::widget::{LiveWidget, RuntimeHooks, widget_value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::rc::Rc;

type W = Rc<LiveWidget>;
type Finder = Rc<dyn Fn(&str) -> Option<W>>;
type Hlog = Rc<RefCell<Vec<String>>>;

thread_local! {
    static OBJS: RefCell<BTreeMap<String, Value>> = const { RefCell::new(BTreeMap::new()) };
}

fn obj(id: &str) -> Value {
    OBJS.with(|o| o.borrow().get(id).cloned().expect("an object made"))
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

/// What a handler the script defined does, step by step; a sync step waits and the rest goes on after it.
fn exec(
    rt: &Rc<Runtime>,
    v: &mut Vm,
    steps: &Rc<Vec<String>>,
    from: usize,
    hlog: &Hlog,
    name: &str,
    at: &Finder,
) -> Value {
    let mut ret = Value::Nil;
    let ctx = rt.context();
    let call = |v: &mut Vm, of: &Value, m: &str, args: Vec<Value>| {
        let f = v.attribute(of, m).map_err(|e| e.0)?;
        v.call(&f, &args).map_err(|e| e.0)
    };
    for i in from..steps.len() {
        let s = &steps[i];
        let (op, arg) = s.split_once(':').unwrap_or((s.as_str(), ""));
        let _ = match op {
            "log" => {
                hlog.borrow_mut().push(format!("f{} {name} {arg}", rt.frame()));
                Ok(Value::Nil)
            }
            "ret" => {
                ret = Value::integer(arg.parse().unwrap_or(0));
                Ok(Value::Nil)
            }
            "sync" => {
                let frames = ((arg.parse::<f32>().unwrap_or(0.0) * 60.0) as i32).max(1);
                let until = rt.frame() + frames as u64;
                let r2 = rt.clone();
                let (steps, hlog, name, at) = (steps.clone(), hlog.clone(), name.to_string(), at.clone());
                let r3 = rt.clone();
                let _ = v.wait(
                    Box::new(move || r2.frame() >= until),
                    Some(Box::new(move |v2| {
                        exec(&r3, v2, &steps, i + 1, &hlog, &name, &at);
                        Ok(())
                    })),
                );
                return ret;
            }
            "push" | "start" => {
                let pages: Vec<Value> = arg.split(',').map(|p| widget_value(at(p).as_ref())).collect();
                if op == "start" {
                    if let Ok(f) = v.attribute(&ctx, "startPage") {
                        let _ = v.then_call(&f, pages, None);
                    }
                    return ret;
                }
                call(v, &ctx, "pushPage", pages)
            }
            "close" => {
                call(v, &ctx, "closePage", if arg.is_empty() { vec![] } else { vec![widget_value(at(arg).as_ref())] })
            }
            "finish" => call(v, &ctx, "finish", vec![]),
            "loop" => {
                let u = call(v, &ctx, "getUpdateContext", vec![]).unwrap_or_default();
                if let Ok(f) = v.attribute(&u, "enterEventLoop") {
                    let _ = v.then_call(&f, vec![], None);
                }
                return ret;
            }
            "leave" => {
                let u = call(v, &ctx, "getUpdateContext", vec![]).unwrap_or_default();
                call(v, &u, "leaveEventLoop", vec![])
            }
            "focus" => {
                if let Some(w) = at(arg)
                    && let Some(p) = w.page()
                {
                    RuntimeHooks::set_focus(&**rt, &p, Some(&w));
                }
                Ok(Value::Nil)
            }
            "queue" => {
                let (path, f) = arg.split_once(':').unwrap_or((arg, ""));
                if let Some(w) = at(path) {
                    RuntimeHooks::queue_call(&**rt, &w, f, vec![]);
                }
                Ok(Value::Nil)
            }
            "key" => {
                if let Some(k) = key_by_name(arg) {
                    rt.key(v, k, false);
                }
                Ok(Value::Nil)
            }
            "take" => {
                if let Some(k) = key_by_name(arg) {
                    hlog.borrow_mut().push(format!("took {}", rt.take_key(k) as i32));
                }
                Ok(Value::Nil)
            }
            "flush" => call(v, &ctx, "flushKeyEvent", vec![]),
            "ctxsync" => {
                let args = if arg.is_empty() { vec![] } else { vec![Value::Float(arg.parse().unwrap_or(0.0))] };
                if let Ok(f) = v.attribute(&ctx, "sync") {
                    let _ = v.then_call(&f, args, None);
                }
                return ret;
            }
            "wremove" => call(v, &obj(arg), "remove", vec![]),
            "wappend" => call(v, &obj(arg), "append", vec![]),
            "transition" => call(v, &ctx, "getCurrentPage", vec![]),
            _ => Ok(Value::Nil),
        };
    }
    ret
}

fn split_path(path: &str) -> Vec<String> {
    path.split('/').map(str::to_string).collect()
}

fn main() {
    let layout_text = std::fs::read(std::env::var("GT4_RT_LAYOUT").expect("GT4_RT_LAYOUT")).expect("the layout");
    let script_text =
        std::fs::read_to_string(std::env::var("GT4_RT_SCRIPT").expect("GT4_RT_SCRIPT")).expect("the script");
    for mode in 0..2 {
        // In Prologue mode the reader has the Prologue's config script and not the retail's (Runtime::prologue).
        let (rt, mut vm) = Runtime::new(
            Rc::new(
                move |name: &str| {
                    if mode == 1 && name == "config/config-prologue.adc" { Some(vec![1, 2, 3]) } else { None }
                },
            ),
            RuntimeConfig::default(),
        );
        let layout = parse_layout(&String::from_utf8_lossy(&layout_text)).expect("the layout parses");
        let module = Module::new("menu", None, false);
        let hooks: Rc<dyn RuntimeHooks> = rt.clone();
        install_actor_natives(Rc::downgrade(&hooks), &module);
        OBJS.with(|o| o.borrow_mut().clear());
        let ready = Rc::new(std::cell::Cell::new(true));
        let shown = Rc::new(std::cell::Cell::new(true));
        let r2 = ready.clone();
        *rt.transition_ready.borrow_mut() = Some(Box::new(move || r2.get()));
        let s2 = shown.clone();
        *rt.transition_shown.borrow_mut() = Some(Box::new(move || s2.get()));
        let project = rt.start_layout(&mut vm, &layout);
        let root = project.clone();
        let at: Finder = Rc::new(move |path: &str| {
            let mut cur = Some(root.clone());
            for part in split_path(path) {
                cur = cur.and_then(|c| c.child(&part));
            }
            cur
        });
        let hlog: Hlog = Rc::new(RefCell::new(Vec::new()));
        let mut logged = 0usize;
        let mut handled = 0usize;
        let report = |rt: &Rc<Runtime>, vm: &mut Vm, head: &str, logged: &mut usize, handled: &mut usize| {
            println!("> {head}");
            let log = rt.log();
            while *logged < log.len() {
                println!("  log {}", log[*logged]);
                *logged += 1;
            }
            let h = hlog.borrow();
            while *handled < h.len() {
                println!("  h {}", h[*handled]);
                *handled += 1;
            }
            let pages: String = rt.pages().iter().map(|p| format!("{} ", p.name())).collect();
            let mut st = String::new();
            state(&project, &mut st);
            println!(
                "  pages [{pages}] focus {} idle {} finished {} frame {} repeat {} pad {:x} wanted '{}' state={:016x}",
                rt.focused().map_or("-".to_string(), |f| path_of(&f)),
                rt.idle() as i32,
                rt.finished() as i32,
                rt.frame(),
                rt.key_repeated() as i32,
                rt.pad().buttons,
                rt.wanted_project(),
                fnv(&st)
            );
            println!("  motion {} cover {}", rt.motion_frame(), hex_float(rt.fade_cover(vm)));
        };
        println!("== mode {mode}");
        report(&rt, &mut vm, "start", &mut logged, &mut handled);
        for line in script_text.lines() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let t: Vec<&str> = line.split_whitespace().collect();
            let ctx = rt.context();
            let call = |vm: &mut Vm, m: &str, args: Vec<Value>| -> Result<Value, String> {
                let f = vm.attribute(&ctx, m).map_err(|e| e.0)?;
                vm.call(&f, &args).map_err(|e| e.0)
            };
            let result: Result<(), String> = (|| {
                match t[0] {
                    "def" => {
                        let w = at(t[1]).ok_or(format!("no widget {}", t[1]))?;
                        let steps: Rc<Vec<String>> = Rc::new(t[3..].iter().map(|s| s.to_string()).collect());
                        let name = format!("{}.{}", t[1], t[2]);
                        let (rt2, hlog2, at2, name2) = (rt.clone(), hlog.clone(), at.clone(), name.clone());
                        w.module.define(
                            t[2],
                            Vm::native(&name, move |v, _, a| {
                                let mut seen = format!("{name2}({})", a.len());
                                for x in a {
                                    seen.push(' ');
                                    seen.push_str(&x.to_text());
                                    if let Some(o) = x.object_as::<Object>()
                                        && !o.get("keysym").is_nil()
                                    {
                                        let _ = write!(seen, "[{}]", o.get("keysym").to_text());
                                    }
                                }
                                hlog2.borrow_mut().push(format!("f{} call {seen}", rt2.frame()));
                                Ok(exec(&rt2, v, &steps, 0, &hlog2, &name2, &at2))
                            }),
                        );
                    }
                    "open" => {
                        let w = at(t[1]).ok_or(format!("no widget {}", t[1]))?;
                        call(
                            &mut vm,
                            if t.get(2) == Some(&"push") { "pushPage" } else { "startPage" },
                            vec![widget_value(Some(&w))],
                        )?;
                    }
                    "close" => {
                        let args = if t.len() > 1 { vec![widget_value(at(t[1]).as_ref())] } else { vec![] };
                        call(&mut vm, "closePage", args)?;
                    }
                    "finish" => {
                        call(&mut vm, "finish", vec![])?;
                    }
                    "focus" => {
                        let w = at(t[1]).ok_or(format!("no widget {}", t[1]))?;
                        let p = w.page().ok_or(format!("no widget {}", t[1]))?;
                        RuntimeHooks::set_focus(&*rt, &p, Some(&w));
                    }
                    "key" => {
                        let k = key_by_name(t[1]).ok_or(format!("no key {}", t[1]))?;
                        rt.key(&mut vm, k, t.get(2) == Some(&"repeat"));
                    }
                    "take" => {
                        let k = key_by_name(t[1]).unwrap();
                        hlog.borrow_mut().push(format!("took {}", rt.take_key(k) as i32));
                    }
                    "pad" => {
                        let mut p = Pad { buttons: u32::from_str_radix(t[1], 16).unwrap_or(0), sticks: [0.0; 4] };
                        if t.len() > 2 {
                            p.sticks[0] = t[2].parse().unwrap_or(0.0);
                        }
                        rt.set_pad(&mut vm, p);
                    }
                    "update" => {
                        for _ in 0..t[1].parse::<i32>().unwrap_or(0) {
                            rt.update(&mut vm);
                        }
                    }
                    "settle" => {
                        let n = t.get(1).and_then(|x| x.parse().ok()).unwrap_or(600);
                        let r = rt.settle(&mut vm, n);
                        hlog.borrow_mut().push(format!("settled {}", r as i32));
                    }
                    "event" => {
                        let w = at(t[2]);
                        let e = Object::new(t[1]);
                        e.set("widget", widget_value(w.as_ref()));
                        e.set("context", rt.context());
                        e.set(
                            "keysym",
                            Value::integer(if t.len() > 3 { keysym(key_by_name(t[3]).unwrap()) } else { 0 }),
                        );
                        rt.push_event(Value::Object(e));
                    }
                    "scripted" => {
                        let e = Object::new("MScriptEvent");
                        e.set("context", rt.context());
                        e.set("module", widget_value(at(t[1]).as_ref()));
                        e.set("function", Value::string(t[2]));
                        e.set("args", Value::array(vec![Value::integer(7), Value::string("x")]));
                        rt.push_event(Value::Object(e));
                    }
                    "ctx" => {
                        let r = vm.member(&ctx, t[1]).map_err(|e| e.0)?.ok_or("no member")?;
                        r.set(&mut vm, &Value::integer(t[2].parse().unwrap_or(0))).map_err(|e| e.0)?;
                    }
                    "ready" => ready.set(t[1] != "0"),
                    "shown" => shown.set(t[1] != "0"),
                    "prop" => {
                        let w = at(t[1]).ok_or(format!("no widget {}", t[1]))?;
                        let mut d = w.data.borrow_mut();
                        d.properties.retain(|p| p.name != t[2]);
                        d.properties.push(Property {
                            name: t[2].to_string(),
                            ty: t[3].to_string(),
                            values: vec![if t[4] == "-" { String::new() } else { t[4].to_string() }],
                            ..Property::default()
                        });
                    }
                    "unfocus" => {
                        let w = at(t[1]).ok_or(format!("no widget {}", t[1]))?;
                        RuntimeHooks::set_focus(&*rt, &w, None);
                    }
                    "defval" => {
                        let w = at(t[1]).ok_or(format!("no widget {}", t[1]))?;
                        w.module.define(t[2], Value::integer(t[3].parse().unwrap_or(0)));
                    }
                    "ctxf" => {
                        let r = vm.member(&ctx, t[1]).map_err(|e| e.0)?.ok_or("no member")?;
                        r.set(&mut vm, &Value::Float(t[2].parse().unwrap_or(0.0))).map_err(|e| e.0)?;
                    }
                    "make" | "call" | "callctx" | "setctx" | "attach" => {
                        let arg_of = |x: &str| -> Value {
                            if x == "nil" {
                                return Value::Nil;
                            }
                            if let Some(path) = x.strip_prefix('@') {
                                return widget_value(at(path).as_ref());
                            }
                            if let Some(id) = x.strip_prefix('$') {
                                return obj(id);
                            }
                            match x.parse::<f64>() {
                                Ok(d) if x.contains(['.', 'e']) => Value::Float(d as f32),
                                Ok(d) => Value::Int(d as i32),
                                Err(_) => Value::string(x),
                            }
                        };
                        match t[0] {
                            "make" => {
                                let args: Vec<Value> = t[3..].iter().map(|x| arg_of(x)).collect();
                                let class = module.find(t[2]).ok_or("no class")?.get_value();
                                let v = vm.call(&class, &args).map_err(|e| e.0)?;
                                hlog.borrow_mut().push(format!("made {} {}", t[1], v.to_text()));
                                OBJS.with(|o| o.borrow_mut().insert(t[1].to_string(), v));
                            }
                            "call" | "callctx" => {
                                let first = if t[0] == "call" { 3 } else { 2 };
                                let args: Vec<Value> = t[first..].iter().map(|x| arg_of(x)).collect();
                                let of = if t[0] == "call" { obj(t[1]) } else { ctx.clone() };
                                let name = t[first - 1];
                                let f = vm.attribute(&of, name).map_err(|e| e.0)?;
                                let r = vm.call(&f, &args).map_err(|e| e.0)?;
                                hlog.borrow_mut().push(format!("{name} => {}", r.to_text()));
                            }
                            "setctx" => {
                                let r = vm.member(&ctx, t[1]).map_err(|e| e.0)?.ok_or("no member")?;
                                r.set(&mut vm, &arg_of(t[2])).map_err(|e| e.0)?;
                            }
                            _ => {
                                let w = at(t[2]).ok_or(format!("no widget {}", t[2]))?;
                                attach_actor(&w, &obj(t[1]));
                            }
                        }
                    }
                    "watch" => {
                        let w = at(t[2]).ok_or(format!("no widget {}", t[2]))?;
                        let class = module.find("MScriptWatcher").ok_or("no class")?.get_value();
                        let function = vm.attribute(&widget_value(Some(&w)), t[3]).map_err(|e| e.0)?;
                        let v = vm.call(&class, &[rt.context(), function]).map_err(|e| e.0)?;
                        let r = vm.member(&v, "interval").map_err(|e| e.0)?.ok_or("no member")?;
                        r.set(&mut vm, &Value::integer(t[4].parse().unwrap_or(0))).map_err(|e| e.0)?;
                        let f = vm.attribute(&v, "append").map_err(|e| e.0)?;
                        vm.call(&f, &[]).map_err(|e| e.0)?;
                        OBJS.with(|o| o.borrow_mut().insert(t[1].to_string(), v));
                    }
                    "wremove" | "wappend" => {
                        let v = obj(t[1]);
                        let f =
                            vm.attribute(&v, if t[0] == "wremove" { "remove" } else { "append" }).map_err(|e| e.0)?;
                        vm.call(&f, &[]).map_err(|e| e.0)?;
                    }
                    "ask" => {
                        let v = vm.attribute(&ctx, t[1]).map_err(|e| e.0)?;
                        hlog.borrow_mut().push(format!("ask {} = {}", t[1], v.to_text()));
                    }
                    other => return Err(format!("unknown command {other}")),
                }
                Ok(())
            })();
            match result {
                Ok(()) => report(&rt, &mut vm, line, &mut logged, &mut handled),
                Err(e) => report(&rt, &mut vm, &format!("{line} => ERR {e}"), &mut logged, &mut handled),
            }
        }
    }
}
