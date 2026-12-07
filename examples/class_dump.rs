//! Select boxes, the focus search and visible conditions on the live widgets of four projects, in the format of
//! `tools/compare/probe_classes.cpp` (the same on GT4 Revisited's C++ port).
//!
//!     cargo run --release --example class_dump -- "GT4-SPECII-1.10.iso" > rs.txt

use gt4rs::classes::{collect_focusable, condition_holds, first_focus, focus_candidates, select_box_layout};
use gt4rs::disc::Disc;
use gt4rs::layout::{Rect, parse_layout};
use gt4rs::vm::Value;
use gt4rs::widget::{LiveWidget, is_select_box};
use std::rc::Rc;

type W = Rc<LiveWidget>;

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

fn all(w: &W, out: &mut Vec<W>) {
    out.push(w.clone());
    for c in w.children.borrow().iter() {
        all(c, out);
    }
}

fn rect(r: &Rect) -> String {
    format!(" {:08x},{:08x},{:08x},{:08x}", r.x.to_bits(), r.y.to_bits(), r.w.to_bits(), r.h.to_bits())
}

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: class_dump <disc.iso>");
        std::process::exit(2);
    };
    let disc = Disc::open(path).expect("the disc opens");
    for project in ["cursor", "quick-event", "setting", "gtmode"] {
        let data = disc.read(&format!("projects/{project}/{project}.mproject")).expect("the project is on the disc");
        let layout = parse_layout(&String::from_utf8_lossy(&data)).expect("the layout parses");
        for (p, page_layout) in layout.children().iter().enumerate() {
            let id = format!("{project}#{p}");
            let page = LiveWidget::build(page_layout, None, None);
            let mut widgets = Vec::new();
            all(&page, &mut widgets);
            for w in &widgets {
                if !is_select_box(w) {
                    continue;
                }
                let n = w.children.borrow().len() as i32;
                for step in 0..3 {
                    if step == 1 {
                        w.set("index", &Value::Int(n));
                    }
                    if step == 2 {
                        w.set("index", &Value::Int(1));
                    }
                    for k in 0..4 {
                        select_box_layout(w, k == 0);
                    }
                    let mut line = format!(
                        "sel\t{id}\t{}\tstep={step} scroll={:08x} target={:08x} rows:",
                        path_of(w),
                        w.scroll.get().to_bits(),
                        w.scroll_target.get().to_bits()
                    );
                    for c in w.children.borrow().iter() {
                        if c.is_composite() {
                            if let Some(g) = c.rect() {
                                line += &rect(&g);
                            }
                            line += &format!(" st={}", c.state.get());
                        }
                    }
                    println!("{line}");
                }
            }
            let mut foc = Vec::new();
            collect_focusable(&page, &mut foc);
            println!("focusable\t{id}\t{}", foc.iter().map(|w| format!(" {}", path_of(w))).collect::<String>());
            println!("first\t{id}\t{}", first_focus(&page).map_or("none".into(), |w| path_of(&w)));
            println!(
                "cond\t{id}\t{}",
                widgets.iter().map(|w| if condition_holds(w) { '1' } else { '0' }).collect::<String>()
            );
            let mut starts: Vec<Option<W>> = vec![None];
            starts.extend(foc.iter().take(3).cloned().map(Some));
            for start in &starts {
                page.focus.borrow_mut().focus = start.as_ref().map(Rc::downgrade).unwrap_or_default();
                for clipped in [false, true] {
                    let mut line = format!(
                        "cand\t{id}\tfocus={} clipped={}:",
                        start.as_ref().map_or("none".into(), path_of),
                        clipped as i32
                    );
                    for c in focus_candidates(&page, clipped) {
                        line += &format!(" [{} g{}", path_of(&c.widget), c.group);
                        line += &rect(&c.rect);
                        line += &rect(&c.source);
                        line += &rect(&c.target);
                        line += "]";
                    }
                    println!("{line}");
                }
            }
        }
    }
}
