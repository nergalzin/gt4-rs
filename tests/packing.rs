// Translated from GT4 Revisited tests/test_menu_run.cpp (disc_menu_packing_keeps_the_layouts); the other tests are written
// here, with the numbers worked out by hand from the packing rules in docs/formats/menu.md.
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).

use gt4rs::disc::Disc;
use gt4rs::layout::{Rect, Widget, parse_layout};
use gt4rs::packing::{PackHost, PackTree, Rules, faces_follow, pack_page, pack_page_with};

fn tree(text: &str) -> PackTree {
    PackTree::build(&parse_layout(text).expect("the layout parses"))
}

fn rect(t: &PackTree, id: usize) -> (f32, f32, f32, f32) {
    let r: Rect = t.data(id).rect("geometry").expect("it has a rectangle");
    (r.x, r.y, r.w, r.h)
}

// An HBox of three: the middle one expands and fills, so it takes the room the others leave (300 - (50 + 60 + 40 + 2 * 10)).
#[test]
fn hbox_shares_the_room_left() {
    let mut t = tree(
        r#"RootWindow { name string {"Top"} children [1] {
  HBox { name string {"Row"} geometry rectangle {10 10 300 40} spacing digit {10} children [3] {
    Composite { name string {"A"} geometry rectangle {0 0 50 20} }
    Composite { name string {"B"} geometry rectangle {0 0 60 30} pack_expand_x digit {1} pack_fill_x digit {1} }
    Composite { name string {"C"} geometry rectangle {0 0 40 10} }
  } } } }"#,
    );
    pack_page(&mut t, 0);
    assert_eq!(rect(&t, 1), (10.0, 10.0, 300.0, 40.0)); // the box itself is not packed by its parent
    assert_eq!(rect(&t, 2), (0.0, 0.0, 50.0, 20.0));
    assert_eq!(rect(&t, 3), (60.0, 0.0, 190.0, 30.0));
    assert_eq!(rect(&t, 4), (260.0, 0.0, 40.0, 10.0));
}

// A VBox with pads: one child from the end, one expanding on both axes (filling along, centered across).
#[test]
fn vbox_with_pads_and_a_child_from_the_end() {
    let mut t = tree(
        r#"RootWindow { children [1] {
  VBox { geometry rectangle {0 0 100 200} spacing digit {4} border_width digit {5} border_height digit {7} children [2] {
    Composite { name string {"X"} geometry rectangle {0 0 30 20} pack_end digit {1} }
    Composite { name string {"Y"} geometry rectangle {0 0 50 40} pack_expand_y digit {1} pack_fill_y digit {1} pack_expand_x digit {1} }
  } } } }"#,
    );
    pack_page(&mut t, 0);
    assert_eq!(rect(&t, 2), (5.0, 173.0, 30.0, 20.0));
    assert_eq!(rect(&t, 3), (25.0, 7.0, 50.0, 162.0));
}

// An MBox of two columns and three children. As the program counts, a last row of one child leaves the gaps out (the column
// count is read where the last row stopped): that is kept.
#[test]
fn mbox_grid() {
    let mut t = tree(
        r#"RootWindow { children [1] {
  MBox { geometry rectangle {0 0 200 100} column digit {2} column_spacing digit {4} row_spacing digit {6} children [3] {
    Composite { geometry rectangle {0 0 30 10} }
    Composite { geometry rectangle {0 0 50 20} }
    Composite { geometry rectangle {0 0 40 30} }
  } } } }"#,
    );
    pack_page(&mut t, 0);
    assert_eq!(rect(&t, 2), (0.0, 0.0, 30.0, 10.0));
    assert_eq!(rect(&t, 3), (40.0, 0.0, 50.0, 20.0));
    assert_eq!(rect(&t, 4), (0.0, 20.0, 40.0, 30.0));
}

// A face keeps its rectangle as a share of its parent's, so it follows a parent that grows.
#[test]
fn a_face_follows_its_parent() {
    let mut t = tree(
        r#"RootWindow { children [1] {
  FBox { name string {"Panel"} geometry rectangle {0 0 100 100} children [1] {
    ImageFace { name string {"Img"} geometry rectangle {10 10 50 50} }
  } } } }"#,
    );
    pack_page(&mut t, 0); // notes the share
    assert_eq!(rect(&t, 2), (10.0, 10.0, 50.0, 50.0));
    t.set_number(1, "w", 200.0);
    t.set_number(1, "h", 200.0);
    faces_follow(&mut t, 1); // at once, as a script that sets a size and reads the face's
    assert_eq!(rect(&t, 2), (20.0, 20.0, 100.0, 100.0));
    pack_page(&mut t, 0); // and a picture later it is the same
    assert_eq!(rect(&t, 2), (20.0, 20.0, 100.0, 100.0));
}

// A widget that is not visible takes no part and is left as it is.
#[test]
fn an_invisible_child_is_left_out() {
    let mut t = tree(
        r#"RootWindow { children [1] {
  HBox { geometry rectangle {0 0 100 20} children [2] {
    Composite { geometry rectangle {0 0 30 10} visible digit {0} }
    Composite { geometry rectangle {0 0 40 10} }
  } } } }"#,
    );
    pack_page(&mut t, 0);
    assert_eq!(rect(&t, 3), (0.0, 0.0, 40.0, 10.0)); // first in the line
}

fn disc() -> Option<Disc> {
    let p = std::env::var("GT4RS_DISC").ok()?;
    Some(Disc::open(p).expect("the disc opens"))
}

/// Packs each page of a project and counts the widgets whose rectangle is not the one the file has (more than 0.02 off).
fn pack_project(d: &Disc, project: &str, rules: Rules) -> (usize, usize, Vec<String>) {
    let data = d.read(&format!("projects/{project}/{project}.mproject")).unwrap();
    let layout = parse_layout(&String::from_utf8_lossy(&data)).unwrap();
    let (mut widgets, mut moved, mut shown) = (0, 0, Vec::new());
    for page in layout.children() {
        let mut t = PackTree::build(page);
        pack_page_with(&mut t, 0, rules);
        fn compare(t: &PackTree, id: usize, file: &Widget, path: &str, out: &mut (usize, usize, Vec<String>)) {
            out.0 += 1;
            let name = file.name();
            let here = if path.is_empty() { name.clone() } else { format!("{path}::{name}") };
            if let (Some(a), Some(b)) = (t.data(id).rect("geometry"), file.rect("geometry"))
                && ((a.x - b.x).abs() > 0.02
                    || (a.y - b.y).abs() > 0.02
                    || (a.w - b.w).abs() > 0.02
                    || (a.h - b.h).abs() > 0.02)
            {
                out.1 += 1;
                if out.2.len() < 3 {
                    out.2.push(format!(
                        "{here}: {} {} {} {}, the file {} {} {} {}",
                        a.x, a.y, a.w, a.h, b.x, b.y, b.w, b.h
                    ));
                }
            }
            let kids = t.children(id);
            for (i, c) in kids.iter().enumerate() {
                if let Some(f) = file.children().get(i) {
                    compare(t, *c, f, &here, out);
                }
            }
        }
        let mut out = (0, 0, Vec::new());
        compare(&t, 0, page, "", &mut out);
        widgets += out.0;
        moved += out.1;
        shown.extend(out.2);
    }
    (widgets, moved, shown)
}

// A box without `packing` set: the retail rules pack its children all the same, the Beta's leave them where the file has them.
#[test]
fn beta_boxes_need_packing() {
    let text = r#"RootWindow { children [1] {
  VBox { %PACKING% geometry rectangle {0 0 100 200} children [2] {
    Composite { geometry rectangle {30 30 30 20} }
    Composite { geometry rectangle {40 90 50 40} }
  } } } }"#;
    let mut retail = tree(&text.replace("%PACKING%", ""));
    pack_page_with(&mut retail, 0, Rules::Retail);
    assert_eq!(rect(&retail, 2), (0.0, 0.0, 30.0, 20.0));
    assert_eq!(rect(&retail, 3), (0.0, 20.0, 50.0, 40.0));
    let mut beta = tree(&text.replace("%PACKING%", ""));
    pack_page_with(&mut beta, 0, Rules::Beta);
    assert_eq!(rect(&beta, 2), (30.0, 30.0, 30.0, 20.0));
    assert_eq!(rect(&beta, 3), (40.0, 90.0, 50.0, 40.0));
    // With `packing` set on the box and its children (and `pack_beta`, which the layout reader sets on a Beta widget so that it asks
    // for the size it was made with), the Beta's rules pack as the retail ones.
    let packed = text
        .replace("%PACKING%", "packing digit {1}")
        .replace("Composite {", "Composite { packing digit {1} pack_beta digit {1}");
    let mut b = tree(&packed);
    pack_page_with(&mut b, 0, Rules::Beta);
    assert_eq!(rect(&b, 2), (0.0, 0.0, 30.0, 20.0));
    assert_eq!(rect(&b, 3), (0.0, 20.0, 50.0, 40.0));
}

fn counts(d: &Disc, rules: Rules) -> Vec<(&'static str, usize, usize)> {
    let mut got = Vec::new();
    for project in ["gtmode", "setting", "cursor", "quick-event"] {
        let (widgets, moved, shown) = pack_project(d, project, rules);
        eprintln!("{rules:?} {project}: {widgets} widgets, {moved} moved");
        for s in &shown {
            eprintln!("  {s}");
        }
        got.push((project, widgets, moved));
    }
    got
}

// The program packs every picture, so a page packed at once should be as its file has it. On Spec II 1.10 (the numbers are
// the disc's own; no text is measured, as no font is read yet):
//   - by the retail rules, which are the C++ port's, the counts are the C++ port's too (`gt4r_tests
//     disc_menu_packing_keeps_the_layouts` on the same disc): quick-event is exact, the other three are not;
//   - by the Beta rules gtmode has 3 widgets left, setting none, cursor 11. Those 14 are dialogs whose size comes from a
//     measured text (ConfirmDialog, ProgressDialog, GetCourseDialog): they need the fonts of step 4.
#[test]
fn spec2_packing_against_the_layouts() {
    let Some(d) = disc() else { return };
    assert_eq!(
        counts(&d, Rules::Retail),
        [("gtmode", 2329, 66), ("setting", 1268, 83), ("cursor", 67, 11), ("quick-event", 191, 0)]
    );
    assert_eq!(
        counts(&d, Rules::Beta),
        [("gtmode", 2329, 3), ("setting", 1268, 0), ("cursor", 67, 11), ("quick-event", 191, 0)]
    );
}
