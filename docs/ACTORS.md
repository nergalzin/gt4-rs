# Actors, transitions and watchers

Translated from GT4 Revisited's `src/gt4r/menu/actors.cpp` (930 lines) into `src/actors.rs`.

An **actor** is an object a script makes (`menu::MFadeActor(widget)`), sets attributes on (`actor.period = 2`), and gives to a widget
(`widget.actor = actor`). The runtime steps it each picture while it is that widget's actor. A **transition** is the colour (or the
held picture) that covers a page while it changes. A **watcher** calls a script function every so many frames.

| Class | What it does each picture |
|---|---|
| `MFadeActor` | the widget's opacity between two values; `out`, `period`, `over` (overshoot), `repeat` |
| `MMoveActor` | the widget's place (and scale) toward a destination, by a part of what is left or by a fixed stride (`linear`) |
| `MBlinkActor` | the face's alpha as a wave: `period`, `wave_form`, `flick`, `reverse_phase` |
| `MRotateActor` | `rotate` toward a destination the way round `cw` says, by a part of the way or by `velocity` |
| `MChaseActor` | the widget hops in place; in Prologue it chases the page's focus and tells its script `onFocusChanged` |
| `MAnchorActor` | the widget kept at the distance it had from another widget |
| `MMagnifyActor` | the widget grown about its middle |
| `MButtonActor` | a pulse of the widget's rectangle and of its `Active` child while the widget is active |
| `MTextActor` | a text shown a byte more each picture |
| `MSwitchActor` | Prologue's license buttons (colours come from the runtime: `RuntimeHooks::switch_colors`) |
| `MColorTransition`, `MCrossTransition`, `MBlockTransition` | `panOut`, `panIn`, `panOutIn`, `syncOut`, `syncWait`, `syncIn`; what is shown on top of the pages: `transition_picture` |
| `MScriptWatcher` | due every `interval` frames while appended, one call at a time (`step_watcher`, `watcher_call`, `watcher_called`) |

## Shape of the Rust

An `Actor` holds an `Object` (the members a script reaches) and an `ActorKind` (what it does). Each class is one kind; its attributes
are closures over a weak reference to the actor, so nothing holds itself. `attach_actor` is called by the widget (`widget.actor = `,
`setActor`), as in the original; it asks the runtime to keep the actor through `RuntimeHooks::track_actor`, and the runtime steps it
with `step_actor`. A watcher is kept with `add_watcher` / `remove_watcher` and counted with `step_watcher`.

## Checked

- **Against the C++ port** (`tools/compare/probe_actors.cpp` / `examples/actor_dump.rs`): `tools/compare/actor_script.txt` makes every
  class of actor, transition and watcher, gives the actors to widgets of a made page (`actors.mproject`), sets attributes, calls
  methods and runs pictures (4,000 of them); it prints what each command answered, the digest of every property of every widget after
  it, and every picture of a transition (what it shows, with the floats as `%a`). Run as the retail game and as Prologue. Identical for
  5,908 lines. A change in each of 50 places of `actors.rs` shows (a sign, a ratio, a boundary, an overshoot, a default, ...).
- **By hand** (`tests/actors.rs`, 7 tests): the fade, the move, an actor that was replaced, the text, the watcher, and the colour and
  block transitions.

## Differences from the original

- **The text actor and bytes.** It shows a byte more each picture, as the original does. A cut inside a letter of more than one byte
  leaves a stray byte in the original; a Rust `String` cannot hold one, so it shows as the replacement character for that picture. The
  comparison script uses plain text for that reason; `tests/actors.rs` has the case.
- **The program's random numbers** (the block transition's timers) are a generator of ours in the original too (its own is not read), and
  the same here: the same numbers.

## Not reached by the comparison

- `MChaseActor`'s `onFocusChanged` call to the widget's script (needs a runtime that has the function: `attribute_of`, `queue_function`).
- `MSwitchActor`'s colours (`switch_colors` is the runtime's; the original reads Prologue's config).
- `syncOut`, `syncWait`, `syncIn` waiting inside a script call (the comparison calls them outside one, where nothing waits).
- Boundary cases that are equal as numbers: `MMagnifyActor` stopping at exactly 2, and the block transition clearing its timers when done.
