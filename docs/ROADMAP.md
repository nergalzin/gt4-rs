# Roadmap

Scope: Gran Turismo 4 Spec II 1.10 (built on the Online Public Beta's disc). Race physics and the computer drivers are
out of scope for now. The aim for the first visible milestone is a window showing the Spec II title and menu; then the
Arcade, saves and the PCSX2 texture pack.

| # | Step | State |
|---|---|---|
| 1 | Disc layer | **Done** |
| 2 | Menu scripts | Interpreter, native objects, widgets, widget classes, actors and the **runtime done**; the game's objects next |
| 3 | Menu layouts | **Packing done** (14 widgets wait for fonts) |
| 4 | Pictures and text | Not started |
| 5 | Window and drawing | Not started (graphics library undecided) |
| 6 | Menu flow to the Arcade | Not started |
| 7 | Settings and saves | Not started |
| 8 | Cars, courses, a race | Later |

## 1. Disc layer (done)

ISO 9660, the volume's file index, packed files, the boot ELF as the program. Checked on a Spec II 1.10 image: 26,891
files, 16,558 packed, a program of 6,504,956 bytes.

## 2. Menu scripts

Done: the `.adc` reader (versions 5 and 7), the PS2 float model, the game's float printing, and the interpreter
([SCRIPTS.md](SCRIPTS.md)). 611 of the 615 scripts run their top level with stand-ins; the boot project builds the
course list.

Done since: the live widgets ([WIDGETS.md](WIDGETS.md), from `widgets.cpp`, `native.h` and the widget part of `runtime.h`; 448,308
lines of what scripts read and do to their widgets equal the C++ port's).

Next, from GT4 Revisited's `src/gt4r/menu/`, in this order (line counts are the original's; the first estimate of about 4,300
lines for all of it was low, because the four scripts that still stop need the game's objects too):

| Part | Lines | What it is |
|---|---|---|
| `widget_classes.cpp` | 2,216 (done but the 3D side) | Done: the classes' behaviour and the table of members a script reaches, both compared against the C++ port; left behind hooks: the car model, picture sizes, text measure, the photo mode and camera faces |
| `actors.cpp` | 930 (done) | Actors (fade, move, blink, ...), transitions, watchers ([ACTORS.md](ACTORS.md)); compared against the C++ port |
| `runtime.cpp` | 1,417 (done but the game's objects) | The runtime: booting, events and keys, focus, the frame ([RUNTIME.md](RUNTIME.md)); compared against the C++ port |
| `game_natives.cpp`, `game.cpp` and what they need | 2,600 and more | `main::game`, `MGame`, `MSystem`, ...: the objects the four scripts that stop are waiting for |

The check for each: the page sequence under simulated keys equals the C++'s, and the four scripts that still stop run to their
end.

Done: the comparison with the C++ original (`tools/compare/compare.sh`): all 615 scripts leave identical state on both
interpreters, and the same four stop. It covers only what the top levels run; see [SCRIPTS.md](SCRIPTS.md).

## 3. Menu layouts

Done: the parser (the Beta's property names too; 77 layouts with 17,041 widgets) and the packing pass
([PACKING.md](PACKING.md), from `packing.cpp`). Every rectangle of the 3,855 widgets of four projects equals the C++ port's
(`tools/compare/compare.sh`). Against the layouts' saved rectangles, the retail rules leave 160 of them elsewhere on Spec II;
the Beta rules, a change made here, leave 14, all dialogs that look to be sized by a measured text (not proven; they wait for step 4's fonts).

Not done: the check by eye of the Spec II dialogs, which needs drawing (step 5).

## 4. Pictures and text

`gpb1`/`gpb2` picture packs, `RT03` text, fonts. Fonts also close step 3: a text face's measured size (`PackHost::measure_text`)
is what the 14 dialogs still need.

## 5. Window and drawing

A 2D pipeline for the menus. The graphics library is not decided: SDL3 with Vulkan (closer to the C++) or wgpu
(cross-platform, common in Rust).

## 6. Menu flow to the Arcade

The database, the course list, the car list and the grid.

## 7. Settings and saves

The game's own memory card folder, and import from a PS2 memory card image (`Mcd001.ps2`).

## 8. Later

PCSX2 texture pack and menu sound; 3D models of cars and courses; then a race.
