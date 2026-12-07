# Live widgets (`src/widget.rs`, `src/native.rs`)

A widget as the game's scripts see it: an object with the layout's properties as attributes (`widget.visible = 0`,
`label.text = "..."`), its children as members by name, and the functions the program's widget classes give it (`appendChild`,
`doCopy`, `setColor`, ...). Translated from GT4 Revisited's `menu/widgets.cpp`, `menu/native.h` and the widget part of
`menu/runtime.h`.

## What is here

| Part | What it does |
|---|---|
| `LiveWidget::build` | The widgets of a layout, each child a member of its parent by name |
| `get` / `set` / `set_property` | Attributes as the classes give them: the registered floats as floats, the rest as the number they are written as; defaults for what the layout leaves out; `x y w h` from the geometry; `active` and `insensitive` from the state bits |
| `append` / `remove` / `copy` / `rename` | The tree. A name a sibling already has is made its own: its letters without the digits at its end, then the first free number from 0 (`Item`, `Item0`, `Item1`) |
| `Heap` impl (`member`, `element`, `dotted`) | What a script reaches by `.`, by `["name"]` and by `::`: script functions and children first, then the widget's own members, the class's, the layout properties, built-ins, and last a stand-in that keeps a value assigned to it |
| `pack`, `note_face_sizes`, `faces_follow` | [Packing](PACKING.md) on a copy of the widgets' data, then kept |
| `native.rs` | `Object` (an object of one of the program's classes: attributes, methods, accessors; a member not written is a stand-in), `Accessor`, `arg_number`, `arg_int`, `arg_text` |

## What is not here: `RuntimeHooks`

The original's widget reaches the menu runtime through a `Runtime*`. The runtime is not translated yet, so what a widget asks of
it is a trait, `RuntimeHooks`, with an answer for every call (a widget with no runtime is a page only drawn):

| Call | For |
|---|---|
| `is_prologue` | Prologue's layout reader has no `visible` |
| `context` | `widget.context` |
| `class_member` | The members of the widget's own class: select box, option menu, scale bar, list box, root window, ... |
| `set_index`, `children_changed`, `select_box_layout` | What the classes do when an index or the children change |
| `attach_actor` | `widget.actor = actor` |

Until the runtime exists, a widget's class members come out as stand-ins (when `Vm::stub_natives` is on) or nil.

Not translated yet, and fields that go with them are not in `LiveWidget` yet: the model face's turning, and the actors.

## Checked against the C++ port

`tools/compare/compare.sh` builds every page of four projects (`gtmode`, `setting`, `cursor`, `quick-event`) as live widgets on both,
reads every attribute a script can read (the layout's own and 23 the classes register), then packs, resizes, copies, appends and
renames, and compares what each step leaves: identical for 448,308 lines. A deliberate change to the name numbering shows in 61
lines and one to the list of registered floats in 4.

What this does not cover: `RuntimeHooks` (there is nothing on the C++ side to compare it with), a script setting a property by a
name the layout does not have, and the tree functions called from a script (they are checked by `tests/widget.rs` with values
worked out by hand).

## Tests

`tests/widget.rs`: attributes as the classes give them, a widget without a rectangle, faces following a size set by a script, text
and values assigned, the tree by script (`appendChild`, name numbering, `countChild`, `getChild`, `removeChild`, `replaceChild`),
by-name access and stand-ins, a copy, `setColor`, and the runtime's hooks.

## The classes' own behaviour (`src/classes.rs`)

Translated from the first part of GT4 Revisited's `menu/widget_classes.cpp` (about 1,000 of its 2,216 lines). What a class asks of the
runtime (a sound, calling a script function now or queued, the focus, whether a key is held) is `RuntimeHooks` too.

| Part | Where |
|---|---|
| Option menu: open, close, move over the sensitive rows, the popup fading in, a list taller than the page's band scrolling | `option_open`, `option_close`, `option_move`, `step_option_menu`, `arrange_option_menu`, `option_point` |
| Slider and scale bars: the range, the step, the popup, keys, the pinch sliding after the value | `bar_key`, `scale_bar_key_after`, `arrange_slider`, `scale_focus_entered` |
| List box: rows with a place and size each, the scroll easing, the rows in range, `visible_callback`, `focus_callback`, `update_callback` | `arrange_list`, `lb_step`, `lb_widget`, `list_set_focus`, `list_cursor_row` |
| Scroll window: where its `space` goes so a widget shows | `scroll_window_target` |
| Select box: the rows' sizes and places, the slide | `select_box_layout`, `select_box_more` |
| The focus search: what can take the focus, the candidates with their navigate regions and clips, the first focus | `collect_focusable`, `focus_candidates`, `first_focus`, `condition_holds` |

Not translated yet from that file: setting an index (`widget_set_index`), the classes' keys (`widget_key`), the scroll window's bars,
the progress face and the picture edges, the per-picture step of all of them (`step_widgets`), `scroll_into_view`, and the table of
members the classes register (`widget_class_member`, about 860 lines: what a script reaches as `select_box.index`, `list.setItemCount()`
and the like).

### Checked

- Against the C++ port (`tools/compare/compare.sh`, `probe_classes.cpp` / `examples/class_dump.rs`): the select boxes' layout over three
  steps (the layout, an index past the end, an index of 1) on every select box of four projects, the focusable widgets, the first
  focus, every widget's visible condition, and the focus candidates with the focus nowhere and on each of the first three focusable
  widgets, clipped and not: identical for 605 lines (338 candidate lists with widgets in them, 3 with a scroll window's second group).
  A change of the select box's slide and one of a navigate region show in 96 lines.
- By hand (`tests/classes.rs`, 10 tests, values worked out from the original's rules): the slider, the scale bar, the option menu
  (opening, closing both ways, skipping a row that is insensitive), the list box (rows in range, the callbacks, the scroll easing, the
  focus stepping over insensitive rows), the scroll window and the focus dropped when its widget leaves the page.

The option menu, the bars and the list box are **not** compared with the C++ port yet: they need keys and frames driven the same way
on both sides, which is the runtime's job. Their tests are only as good as the hand derivation.
