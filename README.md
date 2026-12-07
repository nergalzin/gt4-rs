# gt4rs

Gran Turismo 4 and its **Spec II** mod, read from your own disc image and rewritten in Rust. It contains no game code,
data or assets: everything is read at runtime from a disc image you made from your own copy.

## Status

**Phase 3 of 8: the menus' scripts run, their boxes are packed and their widgets exist; nothing is drawn yet.** There is no window and the game cannot be played.

| Works now | Not yet |
|---|---|
| Opens a Spec II 1.10 image; lists and extracts its files (also the packed ones) | The game's own menu classes (`MManager`, widgets, lists) |
| Reads the game program, all 615 menu scripts and all 77 menu layouts | Pictures, text, fonts |
| The PS2's float arithmetic and the game's float printing | A window, drawing, sound, input |
| A script interpreter: 611 of the 615 scripts run their top level, and the boot project builds the course list | Saves, the PCSX2 texture pack, the Arcade flow |
| Layout packing: the boxes' rectangles, by the retail rules (as the C++ port) and by Spec II's | Text measuring (14 dialogs wait for it) |
| Live widgets: a page's widgets as scripts read and change them, tree and all; the widget classes (select boxes, option menu, bars, list box, scrolling, faces) and every member a script reaches on them | The game's own objects (`main::game`, `MGame`, ...) |

The plan, step by step, is in [docs/ROADMAP.md](docs/ROADMAP.md).

## How this relates to GT4 Revisited

This is a separate project, not a fork: a port of [GT4 Revisited](https://github.com/matt-pulsipher/GT4-revisited) (and the
GT3 Revisited engine under it) to Rust, aimed at the Spec II mod. Where a file is a translation of theirs it says so in its
first lines, and their MIT copyright notices are kept in [LICENSE](LICENSE) as the license requires; see
[NOTICE.md](NOTICE.md) for which files are which. The disc layer and the script reader were written from the documented
formats and checked against a real disc.

## Building

Needs Rust 1.85 or later (the crate uses edition 2024).

```bash
git clone <this repository> gt4rs
cd gt4rs
cargo build --release
```

The program is then `target/release/gt4rs`.

## Using the command line

You need a disc image of your own copy. The numbers in this document are from a Spec II 1.10 image (serial `SCUS_974.36`).

```bash
target/release/gt4rs info    "GT4-SPECII-1.10.iso"                        # what the disc is
target/release/gt4rs ls      "GT4-SPECII-1.10.iso" projects/boot          # files whose path starts with this
target/release/gt4rs extract "GT4-SPECII-1.10.iso" projects/ out/         # a folder, unpacked
target/release/gt4rs extract "GT4-SPECII-1.10.iso" projects/boot/boot.adc boot.adc
target/release/gt4rs adc     "GT4-SPECII-1.10.iso"                        # every script read and counted
target/release/gt4rs adc     "GT4-SPECII-1.10.iso" projects/boot/boot.adc # one script's listing
target/release/gt4rs program "GT4-SPECII-1.10.iso"                        # the game program's place and size
```

## Using it as a library

The interpreter and the readers are a Rust library (`gt4rs`). A complete example, which runs the boot project's script
and prints the length of three courses:

```bash
cargo run --release --example boot_courses -- "GT4-SPECII-1.10.iso"
# akasaka: length 5116.700195
# tsukuba: length 2045.000000
# nurburgring: length 20832.000000
```

Its source is [examples/boot_courses.rs](examples/boot_courses.rs); [docs/SCRIPTS.md](docs/SCRIPTS.md) explains the
interpreter's API.

## Tests

```bash
cargo test --release                                   # no disc needed (76 tests)
GT4RS_DISC="GT4-SPECII-1.10.iso" cargo test --release  # also the tests that read a Spec II 1.10 image
```

On a Spec II 1.10 image the disc tests check 26,891 files (16,558 packed), a program of 6,504,956 bytes at 0x100000,
615 scripts with 605,394 instructions and 6,471 functions (all read), 77 layouts, and that 611 of the 615 scripts run
their top level.

`tools/compare/compare.sh` runs the same work on GT4 Revisited's C++ code and on this crate and compares what they leave
behind (it needs a C++ compiler and a built GT4 Revisited): on a Spec II 1.10 image all 615 scripts agree, and so do the
rectangles of 3,855 packed widgets and 448,308 lines of what scripts can read and do to their widgets, 605 lines of select boxes and focus search, 5,112 steps of keys and frames on the classes, 204,350 lines of the members a script reaches on them, 5,908 lines of actors, transitions and watchers, and 12,140 lines of the runtime (pages, focus, keys, the event thread).

## Documentation

| File | What it is |
|---|---|
| [docs/ROADMAP.md](docs/ROADMAP.md) | The eight steps, what is done and what is next |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | The layers, the modules, and why the code is shaped as it is |
| [docs/SCRIPTS.md](docs/SCRIPTS.md) | The script interpreter: values, operators, tasks that wait, stand-ins, API |
| [docs/PACKING.md](docs/PACKING.md) | How the menus' boxes place their children; the retail and the Spec II rules |
| [docs/WIDGETS.md](docs/WIDGETS.md) | The live widgets scripts see, and what the runtime still has to answer for them |
| [docs/RUNTIME.md](docs/RUNTIME.md) | The menu runtime: pages, the focus, keys, the event thread; what is not translated yet |
| [docs/ACTORS.md](docs/ACTORS.md) | Actors (fade, move, blink, ...), transitions and watchers: what each does, how it was checked |
| [docs/ADC.md](docs/ADC.md) | The compiled script format (`.adc`), versions 5 and 7 |
| [docs/DEVELOPING.md](docs/DEVELOPING.md) | Checks to run, comparing with the C++ original, how to translate a file, which sources may not be read |
| [NOTICE.md](NOTICE.md) | Which files are translations of GT4 Revisited / GT3 Revisited |

## Installing, updating, removing

There is nothing to install yet: the program runs from `target/release/gt4rs`, and the library is used from the source
folder.

- **Update:** `git pull`, then `cargo build --release`.
- **Remove:** delete the folder. The tool writes nothing outside it (it only reads your disc image).

A desktop shortcut and the removal scripts will come with the game itself, once there is a window to start.

## License

MIT, see [LICENSE](LICENSE).
