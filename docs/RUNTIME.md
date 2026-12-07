# The menu runtime

Translated from GT4 Revisited's `src/gt4r/menu/runtime.cpp` (1,417 lines) and `runtime.h` into `src/runtime.rs`, with the part of
`project.cpp` it reads in `src/project.rs`.

The runtime is what makes the menus run: it holds the project's widgets and the pages that are open, moves the focus, turns the pad
into keys and gives them to the scripts, calls the scripts' event functions on an **event thread** (a call may wait: `context.sync`,
a dialog's own event loop), steps the actors, the transition and the watchers each frame, and answers the calls scripts make on
`context` (`startPage`, `pushPage`, `closePage`, `finish`, `sync`, ...).

## Using it

```rust
let (rt, mut vm) = Runtime::new(read_file, RuntimeConfig::default());   // read_file: the disc's files
rt.boot(&mut vm);                         // runs projects/GT4Application and loads the common project
rt.start_project(&mut vm, "boot", "")?;   // its layout as live widgets, its script, its onLoad
loop {                                    // once a picture (1/60 s)
    rt.set_pad(&mut vm, pad);             // the pad as held now; a button let go queues its release
    rt.key(&mut vm, Key::Down, false);    // a press (the app does the repeats)
    rt.update(&mut vm);
    if rt.finished() { if !rt.advance(&mut vm) { break; } }   // the next project the scripts asked for
}
```

`rt.pages()`, `rt.focused()`, `rt.fade_cover(&mut vm)` and the widgets' own attributes are what a drawing step reads.
`rt.start_layout(&mut vm, &layout)` runs a layout with no files behind it (the tests and the comparison use it).

## Shape of the Rust

- **The interpreter is the caller's.** The original's `Runtime` owns its `Vm`; here every method that may run a script takes the
  `&mut Vm`, and the natives a script calls are given it (so `RuntimeHooks::call_now` and `attribute_of` take it, and so does the
  writer of an attribute). This is what lets a shared `Rc<Runtime>` (the widgets and the natives hold it weakly) call scripts that
  call it back, without a borrow held across the call.
- **State is in cells, and no borrow is held while a script runs.** The event thread's calls (`Running`) are kept with their
  `Task` out of the cell while it is resumed.
- **What the original does with a lambda that calls itself** (a key going through the widgets up to the page, one after the other,
  each possibly waiting) is `key_step`, called again by the continuation each call is given.
- `add_menu_installer` is where the game's own objects (`install_game_natives`, the race's and the logger's) will be added to the
  `menu` module, as the original's `install_natives` calls them.

## Checked

- **Against the C++ port** (`tools/compare/probe_runtime.cpp` / `examples/runtime_dump.rs`): `tools/compare/runtime_script.txt`
  drives the runtime on `synthetic.mproject` with handlers it defines on the widgets (they log, return a number, wait with
  `sync`, open and close pages, enter and leave an event loop, queue calls, finish) and after every command prints what the runtime
  logged, what the handlers did, the pages, the focus, the frame, the pad, what is asked for next, the transition's cover and a
  digest of every widget. It covers: opening and closing pages, the focus events and the cursor's crossings, keys through the chain
  (a widget's class, its script, the page's accept / cancel / directions), the focus search with the page's own properties and long
  walks over two pages, the pad and its releases, the event mask, waits that hold the thread and keys dropped meanwhile, nested event
  loops, events a script pushes, queued calls, watchers (several, one removing another, one that waits), `startPage` while a colour
  transition covers the page, a cross transition and the hold while the next page is made ready, actors tracked once, and `finish`.
  Run as the retail game and as Prologue. Identical for 12,140 lines. A change in each of 55 places of `runtime.rs` (a limit, a
  sign, an order, a missing guard, a default): 48 show; the 7 that do not are in the list below.
- **What it found in `vm.rs`.** A native called at the top of a task that chains a script call (`then_call`) must stay the
  current task while the chained call runs; the first translation of `Vm::begin` restored it too early, so the call could not wait.
  The comparison with the scripts' top levels never reached it. Fixed.
- **By hand** (`tests/runtime.rs`, 4 tests, and one in `tests/vm.rs` for the fix above; the first of them translated from `tests/test_menu_run.cpp`): the event thread waits
  and nests, `startPage` opens its pages in turn, the page's own keys with and without focus, and `finish`.

## Not translated yet

Each needs a part of the game that is not here. Where the original calls it, the Rust has a comment saying so.

| Original | What it does | Why not yet |
|---|---|---|
| `install_game_natives`, `install_race_natives`, `install_logger_natives`, `install_fallback_world` | `main::game`, `MGame`, `MSystem`, the race and logger objects | the game's objects: next step of the roadmap |
| `GameState` (most of it), `options_changed`, `save_options`, `load_options` | the game's state and the options file | with the game's objects |
| `card_answer`, `autosave`, `load_saved_game`, `reword_card_texts` (`no_card.h`) | the saved-games dialogs answered without a console card | the saves step |
| `answer_photo_destination`, the film's `develop`, `play_list_next`, `start_quick_work`, `complete_race_request`, the car faces' models in `open_page` | the photo lab, the replay list, the race request | outside the Spec II / Arcade scope, or with the race's objects |
| `Project`'s pictures and `RT03` text tables | `existGpbBinary`, `loadGpb`, `translate` find nothing | stage 4 (pictures and text) |

So `boot` runs the main script as far as the missing game objects let it (stand-ins answer for them), and the four scripts that
stopped before still stop.

## Not reached by the comparison

The 7 changes that did not show, by what they touch:

- `ScaleBar` and `ListBox` keys after the script did not take them (the synthetic page's list has no rows, and it has no scale bar).
- Which of two focus candidates wins on the cross-axis tie-break, the topmost-focusable rule and the clip angle's exact boundary
  (equal as numbers on the pages used).
- `finish` with events queued (what is queued is dropped; nothing observable follows, as the thread stops).
- The pump leaving its loop when a watcher's function queued an event (`watcher queued break`): the next turn does what the
  loop would have done, in the same order.
- The enter and leave events being held back while a cross transition runs (`transition_defers_focus`): the transitions' own
  phases are compared in `ACTORS.md`.
