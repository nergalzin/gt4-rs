# gt4rs

Gran Turismo 4 and its **Spec II** mod, read from your own disc image and rewritten in Rust. It contains no game code,
data or assets: everything is read at runtime from a disc image you made from your own copy.

**Status: the first layers.** It opens a Spec II 1.10 image, lists and extracts the game's files, reads the game program,
every menu script and every menu layout, and has the PS2 float model the scripts' arithmetic needs. It does not run the game yet; [docs/ROADMAP.md](docs/ROADMAP.md) lists what comes next.

## How this relates to GT4 Revisited

This is a separate project, not a fork: a port of [GT4 Revisited](https://github.com/matt-pulsipher/GT4-revisited) (and the
GT3 Revisited engine under it) to Rust, aimed at the Spec II mod. Where a file is a translation of theirs it says so in its
first lines, and their MIT copyright notices are kept in [LICENSE](LICENSE) as the license requires; see
[NOTICE.md](NOTICE.md) for which files are which. The disc layer and the script reader were written from the documented
formats and checked against a real disc.

## Building

Needs Rust 1.85 or later.

```bash
cargo build --release
```

## Using

```bash
target/release/gt4rs info    "GT4-SPECII-1.10.iso"
target/release/gt4rs ls      "GT4-SPECII-1.10.iso" projects/boot
target/release/gt4rs extract "GT4-SPECII-1.10.iso" projects/ out/        # a folder
target/release/gt4rs extract "GT4-SPECII-1.10.iso" projects/boot/boot.adc boot.adc
target/release/gt4rs adc     "GT4-SPECII-1.10.iso"                       # every script read and counted
target/release/gt4rs adc     "GT4-SPECII-1.10.iso" projects/boot/boot.adc # one script's listing
target/release/gt4rs program "GT4-SPECII-1.10.iso"
```

## Tests

```bash
cargo test                                   # no disc needed
GT4RS_DISC="GT4-SPECII-1.10.iso" cargo test  # also the tests that read a Spec II 1.10 image
```

On a Spec II 1.10 image the disc tests check 26,891 files (16,558 packed), a program of 6,504,956 bytes at 0x100000, and
615 scripts with 605,394 instructions and 6,471 functions, all read.

## Installing, updating, removing

There is nothing to install yet: the program runs from `target/release/gt4rs`. To update, `git pull` and build again. To
remove it, delete the folder. Desktop shortcut and removal scripts come with the game itself.

## License

MIT, see [LICENSE](LICENSE).
