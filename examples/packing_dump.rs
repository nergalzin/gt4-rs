//! Packs every page of four projects and prints each widget's rectangle (as float bits), in the format of
//! `tools/compare/probe_packing.cpp`, which does the same on GT4 Revisited's C++ port.
//!
//!     cargo run --release --example packing_dump -- "GT4-SPECII-1.10.iso" > rs.tsv

use gt4rs::disc::Disc;
use gt4rs::layout::parse_layout;
use gt4rs::packing::{PackHost, PackTree, pack_page};

fn dump(t: &PackTree, id: usize, path: &str) {
    let w = t.data(id);
    match w.rect("geometry") {
        Some(g) => println!(
            "{path}\t{}\t{:08x} {:08x} {:08x} {:08x}",
            w.ty,
            g.x.to_bits(),
            g.y.to_bits(),
            g.w.to_bits(),
            g.h.to_bits()
        ),
        None => println!("{path}\t{}\tnone", w.ty),
    }
    for (i, c) in t.children(id).into_iter().enumerate() {
        dump(t, c, &format!("{path}/{i}:{}", t.data(c).text("name", "")));
    }
}

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: packing_dump <disc.iso>");
        std::process::exit(2);
    };
    let disc = Disc::open(path).expect("the disc opens");
    for project in ["gtmode", "setting", "cursor", "quick-event"] {
        let data = disc.read(&format!("projects/{project}/{project}.mproject")).expect("the project is on the disc");
        let layout = parse_layout(&String::from_utf8_lossy(&data)).expect("the layout parses");
        for (p, page) in layout.children().iter().enumerate() {
            let mut t = PackTree::build(page);
            pack_page(&mut t, 0);
            dump(&t, 0, &format!("{project}#{p}"));
        }
    }
}
