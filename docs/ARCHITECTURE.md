# Architecture

How the code is laid out as of phase 3 (the script interpreter, the layout packing and the live widgets), and why. Update this file when a layer is added.

## Layers, bottom up

```
 disc image (.iso)
   iso.rs       ISO 9660: the disc's file system
   vol.rs       GT4.VOL: the game's own file index, packed (zlib) files
   elf.rs       the boot ELF, which on Beta-based discs is the game program
   disc.rs      ties the three together: Disc::open, read(path), paths(), program()
        |
   adc.rs       compiled scripts (.adc, versions 5 and 7) -> Script { Code { Instruction { op, operand } } }
   layout.rs    menu layouts (text) -> a Widget tree with typed property getters
   ee_float.rs  the PS2 EE's float arithmetic (no infinity, chopped results)
   float_text.rs  the game's own printf for floats ("%f" of 0.5 is "0.499999")
        |
   vm.rs        the script interpreter, built on adc, ee_float and float_text
   packing.rs   the boxes' packing over a layout's widget tree (through the PackHost trait)
   native.rs    objects of the program's own classes, as scripts see them
   runtime.rs   the menu runtime: pages, the focus, keys, the event thread (the `&mut Vm` is the caller's)
   project.rs   a project of the disc: its layout and its text
   actors.rs    actors, transitions, watchers (`MFadeActor`, `MColorTransition`, `MScriptWatcher`, ...)
   members.rs   the members a script reaches on a widget by its class (`widget_class_member`)
   classes.rs   the widget classes' own behaviour: option menu, bars, list box, select box, the focus search
   widget.rs    live widgets: a page's widgets as scripts read and change them (through the RuntimeHooks trait)
        |
   (next)       the game's menu classes, packing, drawing: see ROADMAP.md
```

Everything below `vm.rs` is a pure function of bytes: no globals, no I/O except `Disc` reading the image.

## Where each file came from

| File | Origin |
|---|---|
| `iso.rs`, `vol.rs`, `elf.rs`, `disc.rs`, `adc.rs`, `main.rs`, `tools/compare/probe.cpp` | Written here from the documented formats, checked on a real disc |
| `float_text.rs`, `layout.rs`, `vm.rs`, `packing.rs`, `widget.rs`, `native.rs`, `classes.rs`, `ee_float.rs` | Translated from GT4 Revisited / GT3 Revisited (see [NOTICE.md](../NOTICE.md)) |

## Design decisions

**Translate the logic, redesign the ownership.** The operators, each instruction's behaviour and the error messages follow
the C++ original, because the point is to behave like the game's scripts. The C++ data model does not carry over: its
shared-pointer graph and virtual classes become `Rc`, `RefCell` and the traits `Heap` and `Reference`. A line-by-line port
does not satisfy the borrow checker.

**A running frame is taken out of its task.** `Vm::run_frames` pops the frame, runs it, and pushes it back. While it runs,
nothing holds a borrow of the task, so a native function (a Rust function a script calls) can call back into the
interpreter without a conflict. This is the one rule to keep when adding natives: never keep a `borrow()` of a `RefCell`
across a call into `Vm`.

**Tasks instead of threads.** The game runs scripts on threads; a call that waits (`context.sync`, a nested event loop)
blocks its thread. Here such a call is a `Task` that keeps its frames while it waits and is resumed later. Natives reach
the task they run in through `Vm::current` (the original's `current_`), via `Vm::wait` and `Vm::then_call`.

**Stand-ins for what is not written.** The scripts call classes the game program provides (`menu::MSound`, widgets).
Until those exist, names nothing provides can become *stubs* that record what was asked of them. That is how the list of
natives to write is found, and how the 611 of 615 figure was measured. See [SCRIPTS.md](SCRIPTS.md).

**Single-threaded on purpose.** `Value` uses `Rc`, so it is not `Send`. The stub mode is a thread-local. Tests run each
interpreter on its own test thread.

**The runtime's widget is not needed to pack.** The original packs its `LiveWidget`, which is the menu runtime. Here packing
works over the `PackHost` trait (a widget's layout data, children, parent, setting a number), so it was translated and checked
before the runtime exists; the runtime's widget will implement the trait. See [PACKING.md](PACKING.md).

**The runtime is reached through traits.** Packing asks a `PackHost`, a widget asks `RuntimeHooks`: the pieces of the original that
reach the runtime through a pointer are translated and checked before the runtime exists, and the runtime implements the
traits. A widget holds a script module inside it (its functions, statics and children by name) rather than being one.

## Errors

- `gt4rs::Error` (I/O or format) for the disc and the readers.
- `vm::ScriptError(String)` for a script that cannot go on. The message starts with the script's file and line
  (`file.ad:308: no "size" in nil`).

## Not done yet

The game's menu classes (`MManager`, widgets, lists, focus, keys), pictures and text, drawing, saves.
Race physics and the computer drivers are out of scope. See [ROADMAP.md](ROADMAP.md).
