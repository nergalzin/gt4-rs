//! Tests that need a disc image run when GT4RS_DISC names one (a Spec II 1.10 image: the numbers are its own).

use gt4rs::adc::Script;
use gt4rs::disc::Disc;

fn disc() -> Option<Disc> {
    let p = std::env::var("GT4RS_DISC").ok()?;
    Some(Disc::open(p).expect("the disc opens"))
}

#[test]
fn spec2_files_and_program() {
    let Some(d) = disc() else { return };
    assert_eq!(d.info.serial, "SCUS_974.36");
    assert_eq!(d.file_count(), 26891);
    assert_eq!(d.volumes[0].files.iter().filter(|f| f.packed).count(), 16558);
    let img = d.program().unwrap();
    assert_eq!((img.load_address, img.entry, img.bytes.len()), (0x100000, 0x100008, 6_504_956));
}

#[test]
fn spec2_every_script_reads() {
    let Some(d) = disc() else { return };
    let (mut read, mut instructions, mut functions) = (0, 0, 0);
    for p in d.paths().into_iter().filter(|p| p.ends_with(".adc")) {
        let data = d.read(p).unwrap();
        if !Script::readable(Script::version_of(&data)) {
            continue;
        }
        let s = Script::parse(&data).unwrap_or_else(|e| panic!("{p}: {e}"));
        let (i, f) = s.code.totals();
        read += 1;
        instructions += i;
        functions += f;
    }
    assert_eq!((read, instructions, functions), (615, 605_394, 6_471));
}

#[test]
fn spec2_every_layout_parses() {
    let Some(d) = disc() else { return };
    let (mut n, mut widgets) = (0, 0);
    for p in d.paths().into_iter().filter(|p| p.ends_with(".mproject") || p.ends_with(".mwidget")) {
        let data = d.read(p).unwrap();
        let text = String::from_utf8_lossy(&data);
        let w = gt4rs::layout::parse_layout(&text).unwrap_or_else(|e| panic!("{p}: {e}"));
        n += 1;
        widgets += w.count();
    }
    println!("{n} layouts, {widgets} widgets");
    assert_eq!((n, widgets), (77, 17_041));
}
