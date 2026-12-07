# Notice

gt4rs contains Rust translations of source code from these projects, both MIT licensed. Their copyright notices and
license texts are in [LICENSE](LICENSE), as the license requires.

- **GT4 Revisited**, Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors:
  https://github.com/matt-pulsipher/GT4-revisited
- **GT3 Revisited** (its shared engine), Copyright (c) 2026 Matthew Pulsipher and the GT3 Revisited contributors:
  https://github.com/matt-pulsipher/GT3-revisited

## Translated so far

| File here | Translated from |
|---|---|
| `src/float_text.rs` | GT4 Revisited `src/gt4r/script/float_text.{h,cpp}` |
| `src/vm.rs` | GT4 Revisited `src/gt4r/script/vm.{h,cpp}` (ownership redesigned for Rust) |
| `tests/runtime.rs` | GT4 Revisited `tests/test_menu_run.cpp` (the first test, the event thread; the others are written here) |
| `tests/vm.rs` | GT4 Revisited `tests/test_vm.cpp` |
| `src/widget.rs` | GT4 Revisited `src/gt4r/menu/widgets.cpp` and the widget part of `src/gt4r/menu/runtime.h` (the module held inside the widget, `RuntimeHooks` and the packing on a copy are ours) |
| `src/runtime.rs` | GT4 Revisited `src/gt4r/menu/runtime.{h,cpp}` (the interpreter is the caller's here; the parts that need the game's objects are not translated yet) |
| `src/project.rs` | GT4 Revisited `src/gt4r/menu/project.{h,cpp}` (the layout, the text table and `translate`) |
| `src/actors.rs` | GT4 Revisited `src/gt4r/menu/actors.cpp` |
| `src/members.rs` | GT4 Revisited `src/gt4r/menu/widget_classes.cpp` (the second part: `widget_class_member`) |
| `src/classes.rs` | GT4 Revisited `src/gt4r/menu/widget_classes.cpp` (the first part: option menu, bars, list box, select box, scroll window target, the focus search) |
| `src/native.rs` | GT4 Revisited `src/gt4r/menu/native.h` |
| `tests/widget.rs`, `tests/classes.rs`, `tests/members.rs`, `tests/actors.rs` | Written here |
| `src/packing.rs` | GT4 Revisited `src/gt4r/menu/packing.cpp` (the host trait and the `Beta` rules are ours) |
| `tests/packing.rs` | GT4 Revisited `tests/test_menu_run.cpp` (`disc_menu_packing_keeps_the_layouts`); the other tests are ours |
| `src/layout.rs` | GT4 Revisited `src/gt4r/menu/layout.{h,cpp}` (the Spec II / Beta packing names in it are ours; `Widget::is_face`, `visible` and `set_number` are from `widgets.cpp` and `runtime.h`) |
| `src/ee_float.rs` | GT3 Revisited `engine/gt3r/src/base/ee_float.{h,cpp}` |

## What is a translation

A source file that is one starts with a comment naming the file it was translated from (`// Translated from GT4 Revisited
src/gt4r/...`). Files without it are written here: the disc layer (`iso.rs`, `vol.rs`, `elf.rs`, `disc.rs`) and the script
reader (`adc.rs`) were written from the documented formats, and checked against a disc.

The translations keep the original's structure, names and comments where Rust allows. Changes made in this project (for
example the Spec II / Online Public Beta support) are ours.
