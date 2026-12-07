# Developing

## Before a commit

```bash
cargo fmt --check                                      # rustfmt.toml: width 120
cargo clippy --release --all-targets                   # should print no warnings
cargo test --release                                   # 76 tests, no disc
GT4RS_DISC="GT4-SPECII-1.10.iso" cargo test --release  # with the disc: the numbers in README.md
```

If `cargo fmt` or `cargo clippy` is missing: `rustup component add rustfmt clippy`.

## Tests that need a disc

They return at once, and pass, when `GT4RS_DISC` is not set. That is on purpose (the repository has no game data), but it
means a green `cargo test` alone says nothing about the disc. Run the second command above before relying on a change to
the readers or the interpreter.

The expected numbers are for a Spec II 1.10 image: 26,891 files, 16,558 packed, program 6,504,956 bytes at `0x100000`,
615 scripts / 605,394 instructions / 6,471 functions, 611 scripts that run their top level.

## Comparing with the C++ original

```bash
tools/compare/compare.sh "GT4-SPECII-1.10.iso" ~/path/to/GT4-revisited     # the C++ project, built in its build/
```

It compiles two probes against the C++ project's own build and runs them next to this crate's examples, which write the
same format: every script's top level on both interpreters (`probe.cpp`, `examples/script_dump.rs`), every widget's
rectangle after packing four projects (`probe_packing.cpp`, `examples/packing_dump.rs`), the live widgets of those
projects (`probe_widgets.cpp`, `examples/widget_dump.rs`), and their select boxes and focus search (`probe_classes.cpp`,
`examples/class_dump.rs`), keys and frames driven on their classes (`probe_keys.cpp`, `examples/key_dump.rs`, with
`synthetic.mproject` for the scrolling classes), and every member the classes register (`probe_members.cpp`, `examples/member_dump.rs`,
`member_names.txt`), and actors, transitions and watchers driven by a script (`probe_actors.cpp`, `examples/actor_dump.rs`,
`actor_script.txt`, `actors.mproject`), and the menu runtime driven by a script on a made-up page (`probe_runtime.cpp`,
`examples/runtime_dump.rs`, `runtime_script.txt`). It says `identical` or lists what
differs (the dumps are left in `$TMPDIR/gt4rs-compare` for `diff -r`). Run it after any change to `src/vm.rs`, `src/packing.rs`, `src/widget.rs` or `src/classes.rs`. It
needs a C++ compiler and a built GT4 Revisited; it is not part of `cargo test`.

For the scripts it compares what the top levels do, not every code path: see the last paragraph of the comparison section in
[SCRIPTS.md](SCRIPTS.md). The packing comparison uses the retail rules, which are the C++ port's; the Spec II rules
(`Rules::Beta`) have no counterpart there.

## Translating a file from GT4 Revisited

GT4 Revisited is MIT licensed, and the license requires keeping its copyright notice. For every translated file:

1. Start it with `// Translated from GT4 Revisited <path in their repository>` and their copyright line (copy the header of
   `src/vm.rs`).
2. Add it to the table in [NOTICE.md](../NOTICE.md).
3. Translate the logic, the operators and the messages faithfully; redesign the ownership for Rust
   ([ARCHITECTURE.md](ARCHITECTURE.md)).
4. Port the original's test (`tests/test_*.cpp`) to `tests/<name>.rs`, one to one, and run it with and without a disc.
5. If the file has a counterpart in the comparison tool, run it.
6. Update [ROADMAP.md](ROADMAP.md) and the status in [README.md](../README.md).

Files that are not translations (the disc layer, `adc.rs`) must not carry that header.

## Sources that must not be read

The authors of these projects forbid AI use of them. Do not read or use them, and do not copy from them:

- Nenkai/PDTools
- Nenkai/GTPS2ModelTool

Do not read The Cutting Room Floor either. Prefer facts checked on a real disc over facts from the internet.

## What a change to the interpreter should keep

- Messages and operator behaviour match the original; if one is changed on purpose, say why in a comment.
- A native never holds a `RefCell` borrow across a call into `Vm`.
- A new native class goes in as a native module (`Vm::add_native_module`), so `REQUIRE` finds it, and removes entries from
  `vm.stub_uses` when it replaces a stand-in.
