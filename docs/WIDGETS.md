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

Translated from the first part of GT4 Revisited's `menu/widget_classes.cpp` (about 1,350 of its 2,216 lines); the members are the second part, below. What a class asks of the
runtime (a sound, calling a script function now or queued, the focus, whether a key is held) is `RuntimeHooks` too.

| Part | Where |
|---|---|
| Option menu: open, close, move over the sensitive rows, the popup fading in, a list taller than the page's band scrolling | `option_open`, `option_close`, `option_move`, `step_option_menu`, `arrange_option_menu`, `option_point` |
| Slider and scale bars: the range, the step, the popup, keys, the pinch sliding after the value | `bar_key`, `scale_bar_key_after`, `arrange_slider`, `scale_focus_entered` |
| List box: rows with a place and size each, the scroll easing, the rows in range, `visible_callback`, `focus_callback`, `update_callback` | `arrange_list`, `lb_step`, `lb_widget`, `list_set_focus`, `list_cursor_row` |
| Scroll window: where its `space` goes so a widget shows | `scroll_window_target` |
| Select box: the rows' sizes and places, the slide | `select_box_layout`, `select_box_more` |
| Setting an index, and the keys of each class: select box, option menu, bars, list box | `widget_set_index`, `widget_key`, `list_key_after`, `class_key_after` |
| Scroll boxes and windows each picture: arrows, pinch, the content following the focus, the bars' parts and pinches; `scroll_into_view` | `step_widgets`, `arrange_scroll_bar`, `scroll_into_view` |
| Progress bar: the shown value following the real one, the picture's right edge (`texcoord`) | `step_progress_face` |
| The focus search: what can take the focus, the candidates with their navigate regions and clips, the first focus | `collect_focusable`, `focus_candidates`, `first_focus`, `condition_holds` |

### The members (`src/members.rs`)

`widget_class_member`, the table of the members a script reaches on a widget by its class (about 860 lines of the original; `select_box.index`,
`list.setItemCount()`, `page.setFocus()`, `input.putString()`): the page, select box, option menu, slider and scale bars, list box, scroll
window and box, text, tool tip and input faces, the picture edges (`texcoord_*`), the colour chip, the model, movie, slide show, flash and
graph faces, and the boxes' `adjustSize` and automatic rows and columns. The widget calls it after its own members and before its layout
properties, as the original does.

What needs the parts that are not written is asked of the runtime (`RuntimeHooks`), and a runtime that has none answers nothing, so the
member is the plain one or a stand-in:

| Hook | For |
|---|---|
| `special_member` | the photo mode's widgets, the camera face (`device`, `processor`), a car face's `car_data`, `car_garage`, `car_code` (with the model placed), `car_model`, `loadModelMotion`, `loadModelOptionMotion` |
| `picture_size` | `adjustSize` of a picture face and of a box of them (needs pictures: step 4) |
| `text_measure` | `getTextSize` (needs fonts: step 4; without it, the original's guess of 8 x 16 a character) |
| `translate` | a text face's `value` from its `key` (needs the project's texts) |
| `open_pages`, `load_extra_pack`, `attribute_of` | `isClosed`, `setExtraGpbName`, a colour object's `r g b a` |

Not translated from that file: `car_model_of` and `picture_size`'s own body (the 3D side and the pictures), and the logger, model and
camera faces' steps.

### Checked

- Against the C++ port (`tools/compare/compare.sh`, `probe_classes.cpp` / `examples/class_dump.rs`): the select boxes' layout over three
  steps (the layout, an index past the end, an index of 1) on every select box of four projects, the focusable widgets, the first
  focus, every widget's visible condition, and the focus candidates with the focus nowhere and on each of the first three focusable
  widgets, clipped and not: identical for 605 lines (338 candidate lists with widgets in them, 3 with a scroll window's second group).
  A change of the select box's slide and one of a navigate region show in 96 lines.
- By hand (`tests/classes.rs`, 10 tests, values worked out from the original's rules): the slider, the scale bar, the option menu
  (opening, closing both ways, skipping a row that is insensitive), the list box (rows in range, the callbacks, the scroll easing, the
  focus stepping over insensitive rows), the scroll window and the focus dropped when its widget leaves the page.

- Keys and frames against the C++ port (`probe_keys.cpp` / `examples/key_dump.rs`): ten keys then fourteen more on the first six focusable
  widgets of each page, every select box, and the first three focusable widgets inside each scroll box and scroll window, three pictures
  after each key, on the four projects and on `tools/compare/synthetic.mproject`; the digest of every widget's properties, the list rows,
  the sounds and the key's answer: identical for 4,968 steps. A change in each of these shows: the option menu's fade, the scroll box's
  and the scroll window's easing, the progress bar's rate, the bars' pinch, `scroll_into_view` (the top and the bottom), the select box's
  wrapping and disabled key, the scroll box's pinch, and the option menu's accept and cancel.
- Numbers written into layout properties: `%.9g` and `%g` as the C library writes them (`float_text::c_g`; `print_double` is the
  program's own printf and is not the same: it writes 0.0 for 0). The comparison found this, with the fade writing 0.3 where the
  original wrote 0.300000012.

- Members against the C++ port (`probe_members.cpp` / `examples/member_dump.rs`, the names in `member_names.txt`): every name the original's
  function mentions, on every widget of the four projects and of a made page (`synthetic.mproject`: select boxes with rows, a scroll
  box and window, a list box, an option menu, a slider, input faces with multi-byte text, the faces); each is read, written twice, or
  called with eight sets of arguments (numbers, a widget, the script's own comparisons, long text, a list of flags, pairs); after each
  the digest of the widget and its parts, and after each page that of the whole page: identical for 204,350 lines, 120 members.
  A change in each of 30 places of `members.rs` shows (a step's sign, a sort's order, where an insert goes, a letter's bytes, a row's
  rounding, ...).
- Numbers written into layout properties: `%.9g` and `%g` as the C library writes them (`float_text::c_g`; `print_double` is the
  program's own printf and is not the same: it writes 0.0 for 0). The comparison found this, with the fade writing 0.3 where the
  original wrote 0.300000012.

**Not reached by the comparisons:** the list box's key and its `lb_*` over rows with widgets (no layout on the disc has a list box; the made
page has one without rows from a template), a slider's `index = n` and `range = [a, b]` from a script (the probe writes numbers), a colour
object written to a text face's `color`, `outFocus` when the focus is on a widget that is not the box's row, ties in `sort` (the sort here
is a merge sort and the original's is `std::stable_sort`: the same for a comparison that is strict, and not proven for one that is not),
and everything behind the hooks above. These have only the hand-derived tests of `tests/classes.rs` and `tests/members.rs`.
