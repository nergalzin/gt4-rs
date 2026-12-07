# Notice

gt4rs contains Rust translations of source code from these projects, both MIT licensed. Their copyright notices and
license texts are in [LICENSE](LICENSE), as the license requires.

- **GT4 Revisited**, Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors:
  https://github.com/matt-pulsipher/GT4-revisited
- **GT3 Revisited** (its shared engine), Copyright (c) 2026 Matthew Pulsipher and the GT3 Revisited contributors:
  https://github.com/matt-pulsipher/GT3-revisited

## What is a translation

A source file that is one starts with a comment naming the file it was translated from (`// Translated from GT4 Revisited
src/gt4r/...`). Files without it are written here: the disc layer (`iso.rs`, `vol.rs`, `elf.rs`, `disc.rs`) and the script
reader (`adc.rs`) were written from the documented formats, and checked against a disc.

The translations keep the original's structure, names and comments where Rust allows. Changes made in this project (for
example the Spec II / Online Public Beta support) are ours.
