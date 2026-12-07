# Layout packing (`src/packing.rs`)

How the menus' boxes place their children. Translated from GT4 Revisited's `menu/packing.cpp`; the rules are written up in its
`docs/formats/menu.md` ("Boxes"). Needs only a [layout](../src/layout.rs); no fonts, no scripts.

## What it does

The program packs every box on every picture. This does the same for a page at once:

1. **Request, bottom up.** Each box works out the size it asks for from its children.
2. **Allocation, top down.** Each box gives its children their rectangles, sharing out the room it has.

A widget takes part in its box's packing when it is no face (`Widget::is_face`: the `...Face` classes, unless the layout says
`is_face`), is visible, and its `packing` equals the box's. Boxes by kind:

| Kind | Classes | Places its children |
|---|---|---|
| Line | `HBox`, `VBox` | One after another, `spacing` between two or more, pads from `border_width`/`border_height` or `pad_*`. The room left is shared by the children that expand (`pack_expand_*`, `x_expand`); a filling one (`pack_fill_*`) takes its share, else it sits in its middle. `pack_end` / `pack_reverse` pack from the far end |
| Free | `FBox`, `RootWindow` (a page), `ScaleBar`, `OptionMenu`, `SliderBar` | Each by itself: an expanding child is put at the pad and filled or centred |
| Grid | `MBox` | `column` columns (2), `column_spacing`, `row_spacing`; a column or row expands when a child of it does |
| Others | any other composite | Each packing child gets the size it asks for |

A face keeps its rectangle as fractions of its parent's size (noted before any packing), so it follows a box that grows.
`note_face_sizes` and `faces_follow` are the two moments the original does this.

## Using it

```rust
use gt4rs::layout::parse_layout;
use gt4rs::packing::{PackHost, PackTree, Rules, pack_page_with};

let layout = parse_layout(&text)?;            // a .mproject, or one page of it
let mut tree = PackTree::build(&layout);       // the widgets of a page; the root is 0
pack_page_with(&mut tree, 0, Rules::Beta);     // Rules::Retail is the C++ port's, Rules::Beta is for Spec II
let rect = tree.data(1).rect("geometry");      // a widget's rectangle after packing
```

`PackHost` is what packing needs of a widget tree (a widget's layout data, its children and parent, setting a number). The
`PackTree` here is a host made of a layout alone. The menu runtime's own widget (the next step) is meant to be another, so
the packing code does not change.

## Two sets of rules

| | `Rules::Retail` | `Rules::Beta` |
|---|---|---|
| Source | The C++ port, which reproduces the retail layouts | A reading of the Spec II layouts |
| An HBox, VBox or MBox with no `packing` set | Packs its children when their `packing` equals its own (both 0) | Leaves its children where the file puts them |

Spec II is built on the Online Public Beta, and its layouts do not fit the retail rule. In `gtmode`, `setting`, `cursor` and
`quick-event` (3,855 widgets) the saved rectangle is the oracle: a page packed at once should give every widget the rectangle
its file has. Widgets that land more than 0.02 away:

| Project | Widgets | Retail rules | Beta rules |
|---|---|---|---|
| gtmode | 2,329 | 66 | 3 |
| setting | 1,268 | 83 | 0 |
| cursor | 67 | 11 | 11 |
| quick-event | 191 | 0 | 0 |

The Beta rules are a change made here, not a translation: it is a conclusion from what the layouts do, not from the program's
code (which has not been read). Use `Rules::Retail` to get what the C++ port does.

## What is left

The 14 widgets that still land elsewhere under the Beta rules are dialogs whose size comes from a measured text:
`ConfirmDialog` (124 high where the file has 136), `ProgressDialog`, `ProcessDialog` and `GetCourseDialog`. A text face asks the
size its text measures, and no font is read yet, so it asks for 0. This is a reading of the cases, not proven: it should be
checked once fonts exist (step 4 of the [roadmap](ROADMAP.md)), by measuring the text through `PackHost::measure_text`.

## Tests

`tests/packing.rs`: an HBox, a VBox with pads, an MBox, a face following its parent, an invisible child, and the Beta rule, each
with numbers worked out by hand from the rules. With `GT4RS_DISC` set, the four projects above. `tools/compare/compare.sh` also
packs every page on the C++ port and on this crate and compares every rectangle to the bit (retail rules): identical for all
3,855 widgets.
