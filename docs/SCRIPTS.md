# The script interpreter (`src/vm.rs`)

Runs the game's compiled menu scripts ([ADC.md](ADC.md)). Translated from GT4 Revisited's `script/vm.{h,cpp}` with the
ownership redesigned for Rust ([ARCHITECTURE.md](ARCHITECTURE.md)).

## What it does

- Runs every opcode the discs use. `TRY_CATCH` and `UNDEF` stop the script with "is not written": no script on the Spec II
  disc has them.
- On a Spec II 1.10 image, **611 of 615** scripts run their top level (with stand-ins for the game's own classes). The four
  that stop need those classes:

  | Script | Stops at |
  |---|---|
  | `config/config-tt.adc` | `no "size" in nil` |
  | `projects/GT4Application.adc` | `REQUIRE` of a stand-in (`MGame.getConfigScriptFile()`) |
  | `projects/arcade/arcade.adc` | `MSystem.GetRegionCode()` used as an index |
  | `projects/gtmode/gtmode.adc` | `no "Header" in nil` |

- The boot project builds the course list; `akasaka` comes out with length 5116.7 and `has_reverse` 1.

Compared with the C++ original (`tools/compare/compare.sh`, see [DEVELOPING.md](DEVELOPING.md)): for all 615 scripts the
two interpreters agree on the status, the number of instructions run (356,708 in total), the stand-in uses (2,650), the
error messages of the four that stop, and the whole state left behind (every module, class, member and object). The same
four stop, for the same reasons.

What this does not cover: only the top level of each script runs, so code that only functions reach (for example a test
of a float, which no top level makes) is not compared. A deliberate bug in the integer `+` shows up in 8 scripts; one in
the truth of a float shows up in none. The unit tests in `tests/vm.rs` are what cover such paths.

## Values

`Value` is `Nil`, `Int(i32)`, `Float(f32)`, `Str`, `Array`, `Object`, `Module`, `Function` or `Reference`.

Operators follow the game's value classes, not Rust's:

| Left value | Rule |
|---|---|
| Int | The right value as an integer (a float truncated, a text through `strtol`, anything else 0). 32-bit wrapping. Division by zero is a script error |
| Float | The PS2 float model ([`ee_float`](../src/ee_float.rs)): `1/0` is the largest float, results are chopped (`0.1 + 0.2` is `0x3E999999`) |
| Text | The right value as text. `+` joins, `-` removes the first occurrence, comparisons are bytewise |
| Nil | `==` and `!=` only; anything else is an error |
| Other | `==` is identity; two arrays can be added; anything else is an error |

A float as text is the game's `%f`: `0.5` prints `0.499999`. A test (`if`, `&&`, `||`, `!`) takes the value's integer, so a
float between -1 and 1 and a text that does not start with a number are false.

Built-in methods: text (`size at substr split format build upcase downcase toInt toFloat`), arrays (`size push pop shift
unshift erase join bsearch sort`), modules (`name defined defineStatic removeStatic clearStatic load`), every value
(`toString toInt toFloat`). `format` also has the game's own `%.2t` (a whole number with a point before its last digits:
1234 becomes `12.34`).

## Stand-ins (stubs)

`vm.stub_natives = true` makes a name nothing provides a stub: any member of it is another stub, calling it gives another,
and what was asked is counted in `vm.stub_uses` (`"menu::MSound()"` and so on, plus `"load <file>"` and `"require
<name>"` for files and modules not on the disc).

The environment variable `GT4R_STUBS` (or `set_stub_mode` in code, per thread) chooses how a stub behaves:

| Mode | A stub is | Use |
|---|---|---|
| `record` (default) | true, counted | playing |
| `false` | false (and `!stub` is true) | checking how far a flow leans on stubs |
| `fail` | an error, unless `vm.stub_allowed` lets its name through | checks: a run that finishes took no step a stub answered |

`GT4R_VM_NOTES` (any value) makes the interpreter count, by `file:line`, each operator or test that meets kinds that would
differ if one of our natives answered with another kind than the game's. It is a diagnostic for the tools.

## Using it

```rust
use gt4rs::disc::Disc;
use gt4rs::vm::Vm;
use std::rc::Rc;

let disc = Rc::new(Disc::open("GT4-SPECII-1.10.iso")?);
let reader = disc.clone();
// The loader maps a script's path ("/projects/boot/boot") to its bytes.
let loader: gt4rs::vm::Loader =
    Rc::new(move |name| reader.read(&format!("{}.adc", name.trim_start_matches('/'))).ok());

let mut vm = Vm::new(Some(loader));
vm.stub_natives = true;
vm.require("/projects/boot/boot", None)?;                         // runs the script's top level
let akasaka = vm.lookup("BootProject::CourseData::akasaka")?;     // a name the script defined; nil when missing
let length = vm.attribute(&akasaka, "length")?;                   // a member's value
```

The same, complete and runnable: [examples/boot_courses.rs](../examples/boot_courses.rs).

| Call | Does |
|---|---|
| `Vm::new(loader)` | A fresh interpreter. The root module is `main` |
| `vm.require(name, scope)` | A native module by name, or a script file |
| `vm.run(code, scope)` | A block's top level, in a module |
| `vm.lookup("A::b::c")` | A name from the root. Makes no stand-ins; nil when a part is missing |
| `vm.attribute(&v, "name")` | A member's value; nil when there is none |
| `vm.call(&f, &args)` | Calls and runs to the end; a wait asked for inside is passed over |
| `vm.start(&f, &args)` | Calls as a `Task`: runs until it ends or waits. Never fails: an error leaves the task `Failed` |
| `vm.resume(&mut task)` | Goes on with a `Waiting` task, once `task.wait_over()` is true |
| `Vm::native(name, f)` | A Rust function a script can call |
| `vm.add_native_module(name, fill)` | What `REQUIRE "name"` fills in |

### Writing a native that waits or chains

A native receives `(&mut Vm, &Value /* self */, &[Value])`. Inside it:

- `vm.wait(until, then)`: the script call that is running waits until `until()` is true; `then` runs when it is over. In a
  call that cannot wait (`vm.call`), nothing is waited for and `then` runs at once.
- `vm.then_call(&callee, args, after)`: after the native returns, `callee` is called in its place, and `after` may change
  the value the script sees. This is how the program's side calls a script function that can itself wait.

Do not hold a `borrow()` of a `RefCell` across a call into `Vm`.

## Limits

| Limit | Value | When reached |
|---|---|---|
| Instructions per interpreter (`vm.budget`) | 200,000,000 | `ScriptError`: "the script does not end" |
| Calls inside calls | 200 | `ScriptError`: "calls nested too deep" |
| Calls from Rust inside script calls | 64 | `ScriptError` |

## Tests

`tests/vm.rs`, ported from GT4 Revisited's `test_vm.cpp`: a block built by hand (classes, methods, loops, `&&`, `||`,
list assignment), operators and built-ins, mixed kinds as the game does them, tasks that wait and chained calls, variables
passed as pointers, float texts. With `GT4RS_DISC` set, two more run on the disc: every script's top level, and the boot
project's courses.
