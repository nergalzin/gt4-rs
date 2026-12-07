//! Runs every readable script's top level and dumps what it leaves: one line per script on stdout, and the full state of
//! the interpreter in `<outdir>/<script>.txt`. `tools/compare/probe.cpp` does the same on GT4 Revisited's C++ interpreter
//! with the same format, so the two can be compared (`tools/compare/compare.sh`).
//!
//!     cargo run --release --example script_dump -- "GT4-SPECII-1.10.iso" out/

use gt4rs::adc::Script;
use gt4rs::disc::Disc;
use gt4rs::vm::{Instance, Module, Stub, Value, Vm};
use std::collections::{BTreeSet, HashSet};
use std::fmt::Write;
use std::rc::Rc;

fn esc(s: &str) -> String {
    let mut o = String::new();
    for &c in s.as_bytes() {
        if (32..127).contains(&c) && c != b'\\' {
            o.push(c as char);
        } else {
            let _ = write!(o, "\\x{c:02x}");
        }
    }
    o
}

fn dump(v: &Value, depth: i32) -> String {
    match v {
        Value::Nil => "nil".into(),
        Value::Int(i) => format!("i:{i}"),
        Value::Float(f) => format!("f:{:08x}", f.to_bits()),
        Value::Str(s) => format!("s:\"{}\"", esc(s)),
        Value::Array(a) => {
            if depth <= 0 {
                return "[...]".into();
            }
            let mut o = String::from("[");
            for x in a.borrow().iter() {
                o += &dump(x, depth - 1);
                o.push(',');
            }
            o + "]"
        }
        Value::Object(_) => {
            if let Some(s) = v.object_as::<Stub>() {
                return format!("stub:{}", s.path);
            }
            if let Some(i) = v.object_as::<Instance>() {
                if depth <= 0 {
                    return format!("obj:{}{{...}}", i.cls.path());
                }
                let mut o = format!("obj:{}{{", i.cls.path());
                for (k, c) in i.attributes.borrow().iter() {
                    let _ = write!(o, "{k}={};", dump(&c.get_value(), depth - 1));
                }
                return o + "}";
            }
            "object".into()
        }
        Value::Module(_) => format!("mod:{}", v.as_module().map(|m| m.path()).unwrap_or_default()),
        Value::Function(f) => format!("fn:{}", f.name),
        Value::Reference(_) => "ref".into(),
    }
}

fn walk(m: &Rc<Module>, seen: &mut HashSet<*const Module>, out: &mut String) {
    if !seen.insert(Rc::as_ptr(m)) {
        return;
    }
    let base = m.base.borrow().as_ref().map(|b| format!(" base={}", b.path())).unwrap_or_default();
    let _ = writeln!(out, "# {}{}{}", m.path(), if m.is_class.get() { " class" } else { " module" }, base);
    for a in m.attributes.borrow().iter() {
        let _ = writeln!(out, "  attribute {a}");
    }
    let members: Vec<_> = m.members.borrow().iter().map(|(k, c)| (k.clone(), c.get_value())).collect();
    for (k, v) in &members {
        let _ = writeln!(out, "  {k} = {}", dump(v, 4));
    }
    for (_, v) in &members {
        if let Value::Module(_) = v {
            if let Some(sub) = v.as_module() {
                if sub.parent.upgrade().is_some_and(|p| Rc::ptr_eq(&p, m)) {
                    walk(&sub, seen, out);
                }
            }
        }
    }
}

fn fnv(s: &str) -> u64 {
    let mut h: u64 = 1469598103934665603;
    for &c in s.as_bytes() {
        h = (h ^ c as u64).wrapping_mul(1099511628211);
    }
    h
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: script_dump <disc.iso> <outdir>");
        std::process::exit(2);
    }
    let disc = Rc::new(Disc::open(&args[1]).expect("the disc opens"));
    let outdir = &args[2];
    std::fs::create_dir_all(outdir).expect("outdir");
    let reader = disc.clone();
    let loader: gt4rs::vm::Loader =
        Rc::new(move |name| reader.read(&format!("{}.adc", name.trim_start_matches('/'))).ok());

    let paths: BTreeSet<String> = disc
        .paths()
        .into_iter()
        .filter(|p| p.ends_with(".adc"))
        .filter(|p| Script::readable(Script::version_of(&disc.read(p).unwrap())))
        .map(String::from)
        .collect();
    for p in &paths {
        let mut vm = Vm::new(Some(loader.clone()));
        vm.stub_natives = true;
        vm.budget = 5_000_000;
        let r = vm.require(&format!("/{}", &p[..p.len() - 4]), None);
        let (ok, err) = match &r {
            Ok(()) => (true, String::new()),
            Err(e) => (false, e.0.clone()),
        };
        let mut out = String::new();
        walk(vm.root(), &mut HashSet::new(), &mut out);
        let mut uses = String::new();
        let mut total = 0u64;
        for (k, n) in &vm.stub_uses {
            let _ = writeln!(uses, "{k}={n}");
            total += *n as u64;
        }
        let name = p.replace('/', "_");
        let mut file = format!("{out}## stub uses\n{uses}## output\n");
        for l in &vm.output {
            file += l;
            file.push('\n');
        }
        std::fs::write(format!("{outdir}/{name}.txt"), file).expect("write");
        println!(
            "{p}\t{}\t{}\t{total}\t{}\t{}\t{:016x}\t{err}",
            if ok { "OK" } else { "ERR" },
            vm.instructions,
            vm.stub_uses.len(),
            vm.output.len(),
            fnv(&format!("{out}{uses}"))
        );
    }
}
