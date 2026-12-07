//! Builds the pages of four projects as live widgets, reads their attributes the way a script does, then packs, resizes, copies and
//! appends, and prints what each step leaves, in the format of `tools/compare/probe_widgets.cpp` (the same on GT4 Revisited's C++
//! port).
//!
//!     cargo run --release --example widget_dump -- "GT4-SPECII-1.10.iso" > rs.txt

use gt4rs::disc::Disc;
use gt4rs::layout::parse_layout;
use gt4rs::packing::Rules;
use gt4rs::vm::Value;
use gt4rs::widget::LiveWidget;
use std::collections::BTreeSet;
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

fn show(v: &Value) -> String {
    match v {
        Value::Nil => "nil".into(),
        Value::Int(i) => format!("i:{i}"),
        Value::Float(f) => format!("f:{:08x}", f.to_bits()),
        Value::Str(s) => format!("s:\"{}\"", esc(s)),
        Value::Array(a) => {
            let mut o = String::from("[");
            for x in a.borrow().iter() {
                o += &show(x);
                o.push(',');
            }
            o + "]"
        }
        _ => "other".into(),
    }
}

const NAMES: &[&str] = &[
    "x",
    "y",
    "w",
    "h",
    "width",
    "height",
    "active",
    "insensitive",
    "can_focus",
    "visible",
    "alpha",
    "opacity",
    "scale_x",
    "text",
    "key",
    "value",
    "index",
    "image_path",
    "rotate_v",
    "sx",
    "navigate_source",
    "step",
    "min",
];

fn dump(w: &LiveWidget, path: &str, tag: &str) {
    let mut names: BTreeSet<String> = NAMES.iter().map(|s| s.to_string()).collect();
    for p in &w.data.borrow().properties {
        if p.name != "children" {
            names.insert(p.name.clone());
        }
    }
    println!("{tag}\t{path}\t{}\tstate={}\tdescribe={}", w.ty(), w.state.get(), gt4rs::vm::Heap::describe(w));
    for n in &names {
        println!("  {n} = {}", show(&w.get(n)));
    }
    for (i, c) in w.children.borrow().iter().enumerate() {
        dump(c, &format!("{path}/{i}:{}", c.name()), tag);
    }
}

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: widget_dump <disc.iso>");
        std::process::exit(2);
    };
    let disc = Disc::open(path).expect("the disc opens");
    for project in ["cursor", "quick-event", "setting", "gtmode"] {
        let data = disc.read(&format!("projects/{project}/{project}.mproject")).expect("the project is on the disc");
        let layout = parse_layout(&String::from_utf8_lossy(&data)).expect("the layout parses");
        for (p, page) in layout.children().iter().enumerate() {
            let id = format!("{project}#{p}");
            let live = LiveWidget::build(page, None, None);
            dump(&live, &id, "built");
            live.pack(Rules::Retail);
            dump(&live, &id, "packed");
            live.set("w", &Value::Float(700.0));
            live.set("h", &Value::Float(500.0));
            dump(&live, &id, "resized");
            dump(&live.copy(), &id, "copy");
            // Append copies of a child under it, in the middle: the names that come out and their order.
            let first = live.children.borrow().first().cloned();
            if let Some(first) = first {
                live.append(&first.copy(), None);
                live.append(&first.copy(), Some(&first));
                let order: String = live.children.borrow().iter().map(|c| format!("{},", c.name())).collect();
                println!("append\t{id}\t{order}");
                live.rename("Renamed");
                println!("rename\t{id}\t{}", gt4rs::vm::Heap::describe(&*live));
            }
        }
    }
    let _: Option<Rc<()>> = None;
}
