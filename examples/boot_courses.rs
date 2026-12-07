//! Runs the boot project's script on a disc image and prints a few of the courses it builds.
//!
//!     cargo run --release --example boot_courses -- "GT4-SPECII-1.10.iso"
//!
//! The game's own classes are not written yet, so names no script defines are stand-ins (`stub_natives`).

use gt4rs::disc::Disc;
use gt4rs::vm::Vm;
use std::rc::Rc;

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: boot_courses <disc.iso>");
        std::process::exit(2);
    };
    let disc = Rc::new(Disc::open(&path).expect("the disc opens"));

    // The interpreter asks for scripts by path ("/projects/boot/boot"); the disc keeps them as "projects/boot/boot.adc".
    let reader = disc.clone();
    let loader: gt4rs::vm::Loader =
        Rc::new(move |name| reader.read(&format!("{}.adc", name.trim_start_matches('/'))).ok());

    let mut vm = Vm::new(Some(loader));
    vm.stub_natives = true;
    vm.require("/projects/boot/boot", None).expect("the boot script runs");

    for code in ["akasaka", "tsukuba", "nurburgring"] {
        let course = vm.lookup(&format!("BootProject::CourseData::{code}")).expect("lookup");
        if course.is_nil() {
            println!("{code}: not defined");
            continue;
        }
        let length = vm.attribute(&course, "length").expect("length");
        println!("{code}: length {}", length.to_text());
    }
}
