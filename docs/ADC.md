# Compiled scripts (`.adc`)

Layout as GT4 Revisited documents it (`docs/formats/script.md`), plus what Spec II's scripts (version 7) add, checked
on a Spec II 1.10 image: all 615 version 5 and 7 scripts read to their exact end.

```
"ADCH", three digits of version ("005", "007"), 0
a block of code
```

A block: the source file's name (u16 length, bytes), u32 parameters and their names, u32 variable slots, u32 stack
entries, u32 instructions, each: u32 line, u8 opcode, operands. A *path* is u32 count and that many names.

Opcodes 0 to 36 are numbered alphabetically (`ARRAY_PUSH` ... `VARIABLE_PUSH`); see `src/adc.rs`, whose `op` module has
a constant for each, and [SCRIPTS.md](SCRIPTS.md) for how they are run.

## Version 7

- Three more opcodes: 37 `ATTRIBUTE_EVAL` (operand: a path), 38 `VARIABLE_EVAL` (a path, u32 slot: a `VARIABLE_PUSH` and
  the `EVAL` after it in one), 39 `SOURCE_FILE` (a name: the file the code after it came from).
- `ATTRIBUTE_PUSH` (3) takes a path where version 5 takes a name. Every one on the disc is one name, but four in the
  online project have three (`RaceType`, `car`, `RaceType::car`); the last part is the attribute.
- A script's top block can be named `_tmp_<name>.ad`, with `SOURCE_FILE` marking where each file's code begins.
