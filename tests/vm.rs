// Translated from GT4 Revisited tests/test_vm.cpp
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).
//
// The script interpreter on blocks built here, then (when GT4RS_DISC names a disc) on the disc's own scripts.

use gt4rs::adc::{Code, Instruction, Operand, Script, op};
use gt4rs::disc::Disc;
use gt4rs::float_text::{print_double, program_powers_of_ten};
use gt4rs::vm::{Kind, Module, ScriptError, StubMode, Task, TaskState, Value as V, Vm, set_stub_mode};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn ins(op: u8, operand: Operand) -> Instruction {
    Instruction { line: 1, op, operand }
}
fn w(o: u8, v: u32) -> Instruction {
    ins(o, Operand::Word(v))
}
fn n(o: u8) -> Instruction {
    ins(o, Operand::None)
}
fn t(o: u8, s: &str) -> Instruction {
    ins(o, Operand::Name(s.to_string()))
}
fn num(v: f32) -> Instruction {
    ins(op::FLOAT_CONST, Operand::Float(v))
}
/// A block's own variable, or (more names) a name in reach.
fn var(path: &[&str], slot: u32) -> Instruction {
    ins(op::VARIABLE_PUSH, Operand::Variable(path.iter().map(|s| s.to_string()).collect(), slot))
}
fn name(slot: u32, s: &str) -> Instruction {
    var(&[s, s], slot)
}
fn module(path: &[&str]) -> Instruction {
    ins(op::MODULE_DEFINE, Operand::Path(path.iter().map(|s| s.to_string()).collect()))
}
fn function(o: u8, name: &str, params: &[&str], variables: u32, body: Vec<Instruction>) -> Instruction {
    let c = Code {
        source: "demo.ad".into(),
        parameters: params.iter().map(|s| s.to_string()).collect(),
        variables,
        stack: 8,
        instructions: body,
    };
    ins(o, Operand::Body(name.to_string(), Rc::new(c)))
}
fn block(variables: u32, body: Vec<Instruction>) -> Rc<Code> {
    Rc::new(Code { source: "demo.ad".into(), parameters: vec![], variables, stack: 16, instructions: body })
}
fn set_word(i: &mut Instruction, v: usize) {
    i.operand = Operand::Word(v as u32);
}
fn int(v: &V) -> i32 {
    match v {
        V::Int(i) => *i,
        other => panic!("not an int: {}", other.to_text()),
    }
}
fn flt(v: &V) -> f32 {
    match v {
        V::Float(f) => *f,
        other => panic!("not a float: {}", other.to_text()),
    }
}

// module demo {
//   class Point : Object { attribute x; attribute y;
//     method __init__(ax, ay) { x = ax; y = ay; }   method sum() { return x + y; } }
//   function twice(v) { return v * 2; }
//   static p = Point(3, 4);   static total = twice(p.sum()) + [10, 20, 30][1];
//   static n = 0;  for (var i = 0; i < 5; i++) n += i;
//   static text = "a" + 1 + "b";   static both = 0 && missing();   static either = 7 || missing();
//   static list = [];  list.push(5);  list.push("x");  [first, second] = list;
// }
#[test]
fn vm_runs_a_block() {
    let point = vec![
        t(op::ATTRIBUTE_DEFINE, "x"),
        t(op::ATTRIBUTE_DEFINE, "y"),
        function(
            op::METHOD_DEFINE,
            "__init__",
            &["ax", "ay"],
            5,
            vec![
                name(3, "x"),
                var(&["ax"], 0),
                n(op::EVAL),
                n(op::ASSIGN),
                n(op::POP),
                name(4, "y"),
                var(&["ay"], 1),
                n(op::EVAL),
                n(op::ASSIGN),
                n(op::POP),
                w(op::SET_STATE, 1),
            ],
        ),
        function(
            op::METHOD_DEFINE,
            "sum",
            &[],
            3,
            vec![
                name(1, "x"),
                n(op::EVAL),
                name(2, "y"),
                n(op::EVAL),
                t(op::BINARY_OPERATOR, "+"),
                n(op::POP),
                w(op::SET_STATE, 1),
            ],
        ),
        w(op::SET_STATE, 0),
    ];
    let mut body =
        vec![module(&["demo"]), ins(op::CLASS_DEFINE, Operand::Class("Point".into(), vec!["Object".into()]))];
    body.extend(point);
    // A jump whose target is set once the place is reached.
    macro_rules! add {
        ($($i:expr),* $(,)?) => { body.extend(vec![$($i),*]) };
    }
    add![
        function(
            op::FUNCTION_DEFINE,
            "twice",
            &["v"],
            2,
            vec![
                var(&["v"], 0),
                n(op::EVAL),
                w(op::INT_CONST, 2),
                t(op::BINARY_OPERATOR, "*"),
                n(op::POP),
                w(op::SET_STATE, 1)
            ]
        ),
        // static p = Point(3, 4)
        t(op::STATIC_DEFINE, "p"),
        name(1, "p"),
        name(2, "Point"),
        n(op::EVAL),
        w(op::INT_CONST, 3),
        w(op::INT_CONST, 4),
        w(op::CALL, 2),
        n(op::EVAL),
        n(op::ASSIGN),
        n(op::POP),
        // static total = twice(p.sum()) + [10, 20, 30][1]
        t(op::STATIC_DEFINE, "total"),
        name(3, "total"),
        name(4, "twice"),
        n(op::EVAL),
        name(1, "p"),
        n(op::EVAL),
        t(op::ATTRIBUTE_PUSH, "sum"),
        n(op::EVAL),
        w(op::CALL, 0),
        n(op::EVAL),
        w(op::CALL, 1),
        n(op::EVAL),
        w(op::INT_CONST, 10),
        w(op::INT_CONST, 20),
        w(op::INT_CONST, 30),
        w(op::ARRAY_PUSH, 3),
        w(op::INT_CONST, 1),
        t(op::BINARY_OPERATOR, "[]"),
        n(op::EVAL),
        t(op::BINARY_OPERATOR, "+"),
        n(op::ASSIGN),
        n(op::POP),
        // static n = 0; for (i = 0; i < 5; i++) n += i
        t(op::STATIC_DEFINE, "n"),
        name(5, "n"),
        w(op::INT_CONST, 0),
        n(op::ASSIGN),
        n(op::POP),
        var(&["i"], 6),
        w(op::INT_CONST, 0),
        n(op::ASSIGN),
        n(op::POP),
    ];
    let lp = body.len();
    add![var(&["i"], 6), n(op::EVAL), w(op::INT_CONST, 5), t(op::BINARY_OPERATOR, "<")];
    body.push(w(op::JUMP_ZERO, 0));
    let out = body.len() - 1;
    add![
        name(5, "n"),
        var(&["i"], 6),
        n(op::EVAL),
        t(op::BINARY_ASSIGN_OPERATOR, "+"),
        n(op::POP),
        var(&["i"], 6),
        t(op::UNARY_ASSIGN_OPERATOR, "@++"),
        n(op::POP),
        w(op::JUMP, lp as u32),
    ];
    let here = body.len();
    set_word(&mut body[out], here);
    // static text = "a" + 1 + "b"
    add![
        t(op::STATIC_DEFINE, "text"),
        name(7, "text"),
        t(op::STRING_CONST, "a"),
        w(op::INT_CONST, 1),
        t(op::STRING_CONST, "b"),
        w(op::STRING_PUSH, 3),
        n(op::ASSIGN),
        n(op::POP),
        // static both = 0 && missing()   (the call would fail: "missing" is not there)
        t(op::STATIC_DEFINE, "both"),
        name(8, "both"),
        w(op::INT_CONST, 0),
    ];
    body.push(w(op::LOGICAL_AND, 0));
    let skip_and = body.len() - 1;
    add![n(op::POP), name(9, "missing"), n(op::EVAL), w(op::CALL, 0)];
    let here = body.len();
    set_word(&mut body[skip_and], here);
    // static either = 7 || missing()
    add![n(op::ASSIGN), n(op::POP), t(op::STATIC_DEFINE, "either"), name(10, "either"), w(op::INT_CONST, 7)];
    body.push(w(op::LOGICAL_OR, 0));
    let skip_or = body.len() - 1;
    add![n(op::POP), name(9, "missing"), n(op::EVAL), w(op::CALL, 0)];
    let here = body.len();
    set_word(&mut body[skip_or], here);
    add![
        n(op::ASSIGN),
        n(op::POP),
        // static list = []; list.push(5); list.push("x"); [first, second] = list
        t(op::STATIC_DEFINE, "list"),
        name(11, "list"),
        w(op::ARRAY_PUSH, 0),
        n(op::ASSIGN),
        n(op::POP),
        name(11, "list"),
        n(op::EVAL),
        t(op::ATTRIBUTE_PUSH, "push"),
        n(op::EVAL),
        w(op::INT_CONST, 5),
        w(op::CALL, 1),
        n(op::EVAL),
        n(op::POP),
        name(11, "list"),
        n(op::EVAL),
        t(op::ATTRIBUTE_PUSH, "push"),
        n(op::EVAL),
        t(op::STRING_CONST, "x"),
        w(op::CALL, 1),
        n(op::EVAL),
        n(op::POP),
        t(op::STATIC_DEFINE, "first"),
        t(op::STATIC_DEFINE, "second"),
        name(12, "first"),
        name(13, "second"),
        name(11, "list"),
        n(op::EVAL),
        w(op::LIST_ASSIGN, 2),
        n(op::POP),
        t(op::STRING_CONST, "done\n"),
        w(op::PRINT, 1),
        n(op::POP),
        // static half = 2.5 * 2
        t(op::STATIC_DEFINE, "half"),
        name(0, "half"),
        num(2.5),
        w(op::INT_CONST, 2),
        t(op::BINARY_OPERATOR, "*"),
        n(op::ASSIGN),
        n(op::POP),
        w(op::SET_STATE, 0),
        w(op::SET_STATE, 0),
    ];

    let mut vm = Vm::new(None);
    vm.run(block(14, body), None).unwrap();
    let l = |vm: &mut Vm, p: &str| vm.lookup(p).unwrap();
    assert_eq!(int(&l(&mut vm, "demo::total")), 34);
    assert_eq!(int(&l(&mut vm, "demo::n")), 10);
    assert_eq!(flt(&l(&mut vm, "demo::half")), 5.0);
    assert_eq!(l(&mut vm, "demo::text").as_string(), "a1b");
    assert_eq!(int(&l(&mut vm, "demo::both")), 0);
    assert_eq!(int(&l(&mut vm, "demo::either")), 7);
    assert_eq!(int(&l(&mut vm, "demo::first")), 5);
    assert_eq!(l(&mut vm, "demo::second").as_string(), "x");
    let p = l(&mut vm, "demo::p");
    assert_eq!(int(&vm.attribute(&p, "y").unwrap()), 4);
    let list = l(&mut vm, "demo::list");
    assert_eq!(int(&vm.attribute(&list, "size").unwrap()), 2);
    assert_eq!(l(&mut vm, "main::demo::Point").kind(), Kind::Module);
    assert!(l(&mut vm, "demo::nothing").is_nil());
    assert_eq!(vm.output, vec!["done\n".to_string()]);
    // A function called from here, and a method through its object.
    let twice = l(&mut vm, "demo::twice");
    let r = vm.call(&twice, &[V::number(1.5)]).unwrap();
    assert_eq!(flt(&r), 3.0);
    let sum = vm.attribute(&p, "sum").unwrap();
    assert_eq!(int(&vm.call(&sum, &[]).unwrap()), 7);
}

fn calls(vm: &mut Vm, of: &V, method: &str, args: &[V]) -> V {
    let f = vm.attribute(of, method).unwrap();
    vm.call(&f, args).unwrap()
}

fn throws(r: Result<V, ScriptError>) -> bool {
    r.is_err()
}

#[test]
fn vm_operators_and_builtins() {
    let mut vm = Vm::new(None);
    let i = V::integer;
    let b = |vm: &mut Vm, o: &str, x: V, y: V| vm.binary(o, &x, &y).unwrap();
    assert_eq!(int(&b(&mut vm, "/", i(7), i(2))), 3);
    assert_eq!(flt(&b(&mut vm, "/", V::number(7.0), i(2))), 3.5);
    assert_eq!(int(&b(&mut vm, "%", i(-7), i(3))), -1);
    assert_eq!(int(&b(&mut vm, "<<", i(1), i(4))), 16);
    assert_eq!(b(&mut vm, "+", V::string("Grid"), i(2)).as_string(), "Grid2");
    assert_eq!(int(&b(&mut vm, "==", V::string("a"), V::string("a"))), 1);
    assert_eq!(int(&b(&mut vm, "!=", V::Nil, i(0))), 1);
    assert_eq!(int(&b(&mut vm, "==", i(2), V::number(2.0))), 1);
    assert_eq!(int(&b(&mut vm, "<", V::string("a"), V::string("b"))), 1);
    assert_eq!(int(&vm.unary("!", &V::Nil).unwrap()), 1);
    assert_eq!(int(&vm.unary("-@", &i(5)).unwrap()), -5);
    assert_eq!(int(&vm.unary("~", &i(0)).unwrap()), -1);
    assert!(throws(vm.binary("/", &i(1), &i(0))));

    assert_eq!(calls(&mut vm, &V::string("r_tsukuba"), "substr", &[i(0), i(2)]).as_string(), "r_");
    assert_eq!(int(&calls(&mut vm, &V::string("1abc"), "at", &[i(0)])), 49);
    assert_eq!(
        calls(&mut vm, &V::string("%d laps, %s, %.1f"), "format", &[i(3), V::string("wet"), V::number(2.25)])
            .as_string(),
        "3 laps, wet, 2.2"
    );
    // The program's own conversion: a whole number with a point before its last digits.
    assert_eq!(calls(&mut vm, &V::string("%.1t%%"), "format", &[i(123)]).as_string(), "12.3%");
    assert_eq!(calls(&mut vm, &V::string("%.2t"), "format", &[i(-5)]).as_string(), "-0.05");
    assert_eq!(calls(&mut vm, &V::string("%t|%.3t"), "format", &[i(42), i(1234567)]).as_string(), "42|1234.567");
    assert_eq!(calls(&mut vm, &V::string("a,b,c"), "split", &[V::string(",")]).items().unwrap().borrow().len(), 3);
    assert_eq!(calls(&mut vm, &i(12), "toString", &[]).as_string(), "12");
    assert_eq!(int(&calls(&mut vm, &V::string("42"), "toInt", &[])), 42);
    let list = V::array(vec![i(3), i(1), i(2)]);
    calls(&mut vm, &list, "sort", &[]);
    assert_eq!(calls(&mut vm, &list, "join", &[V::string("-")]).as_string(), "1-2-3");
    assert_eq!(int(&calls(&mut vm, &list, "pop", &[])), 3);
    assert_eq!(int(&calls(&mut vm, &list, "shift", &[])), 1);
    assert_eq!(int(&vm.attribute(&list, "size").unwrap()), 1);

    // A module's own: defineStatic, defined, name.
    let root = V::Module(vm.root().clone());
    calls(&mut vm, &root, "defineStatic", &[V::string("answer"), i(42)]);
    assert_eq!(int(&vm.lookup("answer").unwrap()), 42);
    assert_eq!(int(&calls(&mut vm, &root, "defined", &[V::string("answer")])), 1);
    assert_eq!(int(&calls(&mut vm, &root, "defined", &[V::string("no")])), 0);
    // A native function, and a stand-in for what is not there.
    vm.root().define("add", Vm::native("add", |_, _, a| Ok(V::integer(int(&a[0]) + int(&a[1])))));
    assert_eq!(int(&calls(&mut vm, &root, "add", &[i(2), i(3)])), 5);
    assert!(vm.attribute(&root, "missing").unwrap().is_nil());
    vm.stub_natives = true;
    let stub = vm.attribute(&root, "missing").unwrap();
    assert_eq!(stub.kind(), Kind::Object);
    assert_eq!(calls(&mut vm, &stub, "anything", &[]).kind(), Kind::Object);
    assert!(vm.stub_uses.contains_key("missing.anything()"));
    // The program's side asking for a name gets nothing for one that is not there, and makes no stand-in.
    let uses = vm.stub_uses.len();
    assert!(vm.lookup("nowhere::deeper").unwrap().is_nil());
    assert!(vm.lookup("missing").unwrap().is_nil());
    assert_eq!(vm.stub_uses.len(), uses);
    // How stand-ins behave (StubMode): true while play goes on, false for the check that asks, an error under Fail unless
    // the name is let through.
    set_stub_mode(StubMode::Record);
    assert!(stub.truthy() && !vm.unary("!", &stub).unwrap().truthy());
    set_stub_mode(StubMode::False);
    assert!(!stub.truthy() && vm.unary("!", &stub).unwrap().truthy());
    set_stub_mode(StubMode::Fail);
    let e = vm.attribute(&root, "unknown").unwrap_err();
    assert!(e.0.contains("unknown"));
    vm.stub_allowed = Some(Rc::new(|what: &str| what.starts_with("known")));
    let known = vm.attribute(&root, "known").unwrap();
    assert_eq!(known.kind(), Kind::Object);
    assert_eq!(calls(&mut vm, &known, "member", &[]).kind(), Kind::Object);
    vm.stub_allowed = None;
    set_stub_mode(StubMode::Record);
    // A script that never ends stops.
    vm.budget = 1000;
    assert!(vm.run(block(0, vec![w(op::JUMP, 0)]), None).is_err());
}

// The operators on values of two kinds as the program's value classes do them (US v1.01; docs/formats/script.md, "Values
// of two kinds"): the left value's class decides, and it takes the right one's integer, float or text.
#[test]
fn vm_mixed_operators_as_the_program() {
    let mut vm = Vm::new(None);
    let i = V::integer;
    let ii = |vm: &mut Vm, o: &str, a: V, b: V| match vm.binary(o, &a, &b).unwrap() {
        V::Int(x) => x,
        _ => -999,
    };
    let ff = |vm: &mut Vm, o: &str, a: V, b: V| match vm.binary(o, &a, &b).unwrap() {
        V::Float(x) => x,
        _ => -999.0,
    };
    let ss = |vm: &mut Vm, o: &str, a: V, b: V| vm.binary(o, &a, &b).unwrap().as_string().to_string();
    let s = V::string;
    // An integer on the left: the other's integer (a text's strtol, a float truncated, anything else 0); an integer out.
    assert_eq!(ii(&mut vm, "<", i(3400), s("3395")), 0);
    assert_eq!(ii(&mut vm, ">", i(3400), s("3395")), 1);
    assert_eq!(ii(&mut vm, "+", i(5), s("12abc")), 17);
    assert_eq!(ii(&mut vm, "+", i(5), s("x")), 5);
    assert_eq!(ii(&mut vm, "==", i(5), s("5")), 1);
    assert_eq!(ii(&mut vm, "==", i(0), s("")), 1);
    assert_eq!(ii(&mut vm, "+", i(1), V::number(2.9)), 3);
    assert_eq!(ii(&mut vm, "==", i(2), V::number(2.5)), 1);
    assert_eq!(ii(&mut vm, "*", i(3), V::number(-1.5)), -3);
    assert_eq!(ii(&mut vm, "/", i(7), V::number(2.0)), 3);
    assert_eq!(ii(&mut vm, "+", i(4), V::array(vec![i(9)])), 4);
    assert_eq!(ii(&mut vm, "==", i(0), V::array(vec![])), 1);
    assert_eq!(ii(&mut vm, "&", i(6), s("3")), 2);
    assert_eq!(ii(&mut vm, ">>", i(-8), i(33)), -4);
    // A float on the left: the EE's arithmetic with the other's float; comparisons give an integer.
    assert_eq!(ff(&mut vm, "+", V::number(0.5), i(2)), 2.5);
    assert_eq!(ff(&mut vm, "*", V::number(1.5), s("2")), 3.0);
    assert_eq!(ii(&mut vm, "==", V::number(2.5), i(2)), 0);
    assert_eq!(ii(&mut vm, "<", V::number(1.5), s("1.75")), 1);
    assert_eq!(ff(&mut vm, "/", V::number(1.0), i(0)).to_bits(), 0x7FFF_FFFF); // the EE's divider: +max, no infinity
    assert_eq!(ff(&mut vm, "+", V::number(0.1), V::number(0.2)).to_bits(), 0x3E99_9999); // chopped (the nearest is ...9A)
    // A text on the left: the other as text (an int "%d", a float "%f" as the program prints it).
    assert_eq!(ss(&mut vm, "+", s("Grid"), i(2)), "Grid2");
    assert_eq!(ss(&mut vm, "+", s("x="), V::number(1.5)), "x=1.499999");
    assert_eq!(ii(&mut vm, "==", s("5"), i(5)), 1);
    assert_eq!(ii(&mut vm, "<", s("10"), i(9)), 1);
    assert_eq!(ss(&mut vm, "-", s("abcabc"), s("b")), "acabc");
    assert_eq!(ss(&mut vm, "-", s("abc"), s("z")), "abc");
    // nil: == is both nil.
    assert_eq!(ii(&mut vm, "==", V::Nil, V::Nil), 1);
    assert_eq!(ii(&mut vm, "==", i(0), V::Nil), 0);
    assert_eq!(ii(&mut vm, "!=", s(""), V::Nil), 1);
    // A test (JUMP_ZERO, &&, ||) takes the value's integer.
    assert!(!V::number(0.5).truthy() && V::number(-1.0).truthy() && !s("abc").truthy() && s("2").truthy());
    assert!(!V::array(vec![i(1)]).truthy() && !V::Nil.truthy() && i(-1).truthy());
    assert_eq!(int(&vm.unary("!", &V::number(0.25)).unwrap()), 1);
    // What the program has no operator for stops the script.
    for (o, a, b) in [("&", V::number(1.0), i(1)), ("*", s("a"), i(2)), ("<", i(1), V::Nil), ("+", V::Nil, i(1))] {
        assert!(vm.binary(o, &a, &b).is_err(), "{o}");
    }
}

// A call that waits is left and gone on with later, at any depth of calls:
//   function inner() { pause(); return 10; }
//   function outer() { step = 1; pause(); step = 2; return inner() + 1; }
//   function init(page) { return 3; }   // called by the native "open" in its place
//   function opener() { return open() + 1; }
#[test]
fn vm_tasks_wait_and_go_on() {
    let mut vm = Vm::new(None);
    let waits = Rc::new(Cell::new(0));
    let go = Rc::new(Cell::new(false));
    {
        let (waits, go) = (waits.clone(), go.clone());
        vm.root().define(
            "pause",
            Vm::native("pause", move |v, _, _| {
                waits.set(waits.get() + 1);
                go.set(false);
                let g = go.clone();
                v.wait(Box::new(move || g.get()), None)?;
                Ok(V::Nil)
            }),
        );
    }
    vm.root().define(
        "open",
        Vm::native("open", |v, _, _| {
            let init = v.lookup("init")?;
            v.then_call(&init, vec![V::integer(1)], Some(Box::new(|_, r| Ok(V::integer(int(r) * 2)))))?;
            Ok(V::Nil)
        }),
    );
    vm.run(
        block(
            4,
            vec![
                t(op::STATIC_DEFINE, "step"),
                function(
                    op::FUNCTION_DEFINE,
                    "inner",
                    &[],
                    2,
                    vec![
                        name(1, "pause"),
                        n(op::EVAL),
                        w(op::CALL, 0),
                        n(op::POP),
                        w(op::INT_CONST, 10),
                        n(op::POP),
                        w(op::SET_STATE, 1),
                    ],
                ),
                function(
                    op::FUNCTION_DEFINE,
                    "outer",
                    &[],
                    4,
                    vec![
                        name(1, "step"),
                        w(op::INT_CONST, 1),
                        n(op::ASSIGN),
                        n(op::POP),
                        name(2, "pause"),
                        n(op::EVAL),
                        w(op::CALL, 0),
                        n(op::POP),
                        name(1, "step"),
                        w(op::INT_CONST, 2),
                        n(op::ASSIGN),
                        n(op::POP),
                        name(3, "inner"),
                        n(op::EVAL),
                        w(op::CALL, 0),
                        n(op::EVAL),
                        w(op::INT_CONST, 1),
                        t(op::BINARY_OPERATOR, "+"),
                        n(op::POP),
                        w(op::SET_STATE, 1),
                    ],
                ),
                function(
                    op::FUNCTION_DEFINE,
                    "init",
                    &["page"],
                    2,
                    vec![w(op::INT_CONST, 3), n(op::POP), w(op::SET_STATE, 1)],
                ),
                function(
                    op::FUNCTION_DEFINE,
                    "opener",
                    &[],
                    2,
                    vec![
                        name(1, "open"),
                        n(op::EVAL),
                        w(op::CALL, 0),
                        n(op::EVAL),
                        w(op::INT_CONST, 1),
                        t(op::BINARY_OPERATOR, "+"),
                        n(op::POP),
                        w(op::SET_STATE, 1),
                    ],
                ),
            ],
        ),
        None,
    )
    .unwrap();
    let outer = vm.lookup("outer").unwrap();
    let mut task: Task = vm.start(&outer, &[]);
    assert_eq!(task.state, TaskState::Waiting);
    assert_eq!(int(&vm.lookup("step").unwrap()), 1);
    assert_eq!(waits.get(), 1);
    assert!(!task.wait_over());
    go.set(true);
    assert!(task.wait_over());
    vm.resume(&mut task);
    assert_eq!(task.state, TaskState::Waiting); // inside inner()
    assert_eq!(int(&vm.lookup("step").unwrap()), 2);
    assert_eq!(waits.get(), 2);
    vm.resume(&mut task);
    assert_eq!(task.state, TaskState::Done);
    assert_eq!(int(&task.result), 11);
    // The same call made from the program's side ends at once: its waits are passed over.
    assert_eq!(int(&vm.call(&outer, &[]).unwrap()), 11);
    assert_eq!(waits.get(), 4);
    // A native's chained call: the script function runs in the native's place.
    let opener = vm.lookup("opener").unwrap();
    let o = vm.start(&opener, &[]);
    assert_eq!(o.state, TaskState::Done);
    assert_eq!(int(&o.result), 7);
    assert_eq!(int(&vm.call(&opener, &[]).unwrap()), 7);
    let open = vm.lookup("open").unwrap();
    assert_eq!(int(&vm.call(&open, &[]).unwrap()), 6);
    // A script error leaves the task failed, and the interpreter usable.
    vm.root().define("broken", Vm::native("broken", |_, _, _| Err(ScriptError("no".into()))));
    let broken = vm.lookup("broken").unwrap();
    let bad = vm.start(&broken, &[]);
    assert_eq!(bad.state, TaskState::Failed);
    assert_eq!(bad.error, "no");
    let init = vm.lookup("init").unwrap();
    assert_eq!(int(&vm.call(&init, &[]).unwrap()), 3);
}

// A variable pushed without EVAL as an argument is the variable itself: the function sets it.
//   function set(out) { *out = 7; }            (VARIABLE_PUSH out, EVAL, 7, ASSIGN)
//   function relay(out) { set(out); }          (the pointer handed on)
//   function caller() { result = 1; relay(&result); other = result + 1; return other; }
#[test]
fn vm_variables_passed_as_themselves() {
    let mut vm = Vm::new(None);
    let seen = Rc::new(RefCell::new(V::Nil));
    {
        let seen = seen.clone();
        vm.root().define(
            "show",
            Vm::native("show", move |_, _, a| {
                *seen.borrow_mut() = a[0].clone(); // the program's own functions are given the value
                Ok(V::Nil)
            }),
        );
    }
    vm.run(
        block(
            2,
            vec![
                function(
                    op::FUNCTION_DEFINE,
                    "set",
                    &["out"],
                    2,
                    vec![
                        var(&["out"], 0),
                        n(op::EVAL),
                        w(op::INT_CONST, 7),
                        n(op::ASSIGN),
                        n(op::POP),
                        w(op::SET_STATE, 1),
                    ],
                ),
                function(
                    op::FUNCTION_DEFINE,
                    "relay",
                    &["out"],
                    4,
                    vec![
                        name(2, "set"),
                        n(op::EVAL),
                        var(&["out"], 0),
                        n(op::EVAL),
                        w(op::CALL, 1),
                        n(op::POP),
                        name(3, "show"),
                        n(op::EVAL),
                        var(&["out"], 0),
                        n(op::EVAL),
                        w(op::CALL, 1),
                        n(op::POP),
                        w(op::SET_STATE, 1),
                    ],
                ),
                function(
                    op::FUNCTION_DEFINE,
                    "caller",
                    &[],
                    4,
                    vec![
                        var(&["result"], 1),
                        w(op::INT_CONST, 1),
                        n(op::ASSIGN),
                        n(op::POP),
                        name(2, "relay"),
                        n(op::EVAL),
                        var(&["result"], 1),
                        w(op::CALL, 1),
                        n(op::POP),
                        var(&["other"], 3),
                        var(&["result"], 1),
                        n(op::EVAL),
                        w(op::INT_CONST, 1),
                        t(op::BINARY_OPERATOR, "+"),
                        n(op::ASSIGN),
                        n(op::POP),
                        var(&["other"], 3),
                        n(op::EVAL),
                        n(op::POP),
                        w(op::SET_STATE, 1),
                    ],
                ),
            ],
        ),
        None,
    )
    .unwrap();
    let caller = vm.lookup("caller").unwrap();
    assert_eq!(int(&vm.call(&caller, &[]).unwrap()), 8);
    assert_eq!(int(&seen.borrow()), 7);
}

// A float as text as the program's printf writes it (US v1.01, 0x57DA20; docs/formats/script.md, "A float as text"): the
// digits cut against its powers of ten, so an exact half comes out one place low; %g's precision is 1 when none is given.
#[test]
fn vm_float_texts_as_the_program() {
    assert_eq!(print_double("%", 'f', 0.5), "0.499999");
    assert_eq!(print_double("%", 'f', 1.0), "1.000000");
    assert_eq!(print_double("%", 'f', 0.1f32 as f64), "0.100000");
    assert_eq!(print_double("%.2", 'f', 1.25), "1.24");
    assert_eq!(print_double("%.1", 'f', 0.75), "0.7");
    assert_eq!(print_double("%.2", 'f', 1234.5677490234375), "1234.56");
    assert_eq!(print_double("%", 'f', -0.5), "-0.499999");
    assert_eq!(print_double("%", 'f', 0.0), "0.000000");
    assert_eq!(print_double("%", 'f', 100.0), "100.000000");
    assert_eq!(print_double("%", 'g', 100.0), "1e+02");
    assert_eq!(print_double("%", 'g', 22.0), "2.2e+01");
    assert_eq!(print_double("%", 'g', 1.5), "1.4");
    assert_eq!(print_double("%", 'g', 0.004999999888241291), "0.0");
    assert_eq!(print_double("%", 'g', 0.125), "0.1");
    assert_eq!(print_double("%8.2", 'f', 2.5), "    2.49");
    assert_eq!(print_double("%-8.2", 'f', 2.5), "2.49    ");
    assert_eq!(print_double("%08.2", 'f', -2.5), "-0002.49");
    let p = program_powers_of_ten();
    assert!(p[324] == 1.0 && p[325] == 10.0 && p[323] == 0.1 && p[318] != 1e-6); // 1e-6 by five divisions is one step high
    let mut vm = Vm::new(None);
    assert_eq!(calls(&mut vm, &V::number(1.25), "toString", &[]).as_string(), "1.249999");
    assert_eq!(calls(&mut vm, &V::string("%.2f"), "format", &[V::number(0.75)]).as_string(), "0.74");
}

fn disc() -> Option<Rc<Disc>> {
    let p = std::env::var("GT4RS_DISC").ok()?;
    Some(Rc::new(Disc::open(p).expect("the disc opens")))
}

fn loader(d: Rc<Disc>) -> gt4rs::vm::Loader {
    Rc::new(move |n: &str| {
        let path = format!("{}.adc", n.trim_start_matches('/'));
        d.read(&path).ok()
    })
}

// Every script of the disc runs its top level (the program's own classes stood in for), and the boot project's course list
// is what its script builds.
#[test]
fn disc_scripts_run() {
    let Some(d) = disc() else { return };
    let (mut ran, mut stopped, mut unreadable) = (0usize, 0usize, 0usize);
    let mut first_errors: Vec<String> = Vec::new();
    for p in d.paths().into_iter().filter(|p| p.ends_with(".adc")) {
        let data = d.read(p).unwrap();
        if !Script::readable(Script::version_of(&data)) {
            unreadable += 1;
            continue;
        }
        let mut vm = Vm::new(Some(loader(d.clone())));
        vm.stub_natives = true;
        vm.budget = 5_000_000; // a stand-in's answers can keep a loop going
        match vm.require(&format!("/{}", &p[..p.len() - 4]), None) {
            Ok(()) => ran += 1,
            Err(e) => {
                stopped += 1;
                if first_errors.len() < 8 {
                    first_errors.push(format!("{p}: {e}"));
                }
            }
        }
    }
    eprintln!("{ran} scripts ran their top level, {stopped} stopped, {unreadable} not read");
    for e in &first_errors {
        eprintln!("  {e}");
    }
    // Spec II 1.10: the four that stop need the game's own classes (config-tt, GT4Application, arcade, gtmode).
    assert_eq!((ran, stopped, unreadable), (611, 4, 5));
}

#[test]
fn disc_boot_project_courses() {
    let Some(d) = disc() else { return };
    let mut vm = Vm::new(Some(loader(d.clone())));
    vm.stub_natives = true;
    vm.require("/projects/boot/boot", None).unwrap();
    let akasaka = vm.lookup("BootProject::CourseData::akasaka").unwrap();
    assert_eq!(akasaka.kind(), Kind::Object);
    assert_eq!(vm.attribute(&akasaka, "code").unwrap().as_string(), "akasaka");
    assert!((flt(&vm.attribute(&akasaka, "length").unwrap()) - 5116.7).abs() < 0.01);
    assert_eq!(int(&vm.attribute(&akasaka, "has_reverse").unwrap()), 1);
    assert_eq!(vm.lookup("BootProject::openConfirmDialog").unwrap().kind(), Kind::Function);
    let _: Option<Rc<Module>> = None;
}

/// A native at the top of a task that chains another native call keeps the task current while that call runs, so the call can
/// wait (found by comparing the menu runtime with the C++ port: `context.sync` and `enterEventLoop` called this way).
#[test]
fn a_native_chained_at_the_top_of_a_task_can_wait() {
    let mut vm = gt4rs::vm::Vm::new(None);
    let waiter = gt4rs::vm::Vm::native("waiter", |vm, _, _| {
        vm.wait(Box::new(|| false), None)?;
        Ok(gt4rs::vm::Value::Nil)
    });
    let outer = gt4rs::vm::Vm::native("outer", move |vm, _, _| {
        vm.then_call(&waiter, vec![], None)?;
        Ok(gt4rs::vm::Value::Nil)
    });
    let task = vm.start(&outer, &[]);
    assert_eq!(task.state, gt4rs::vm::TaskState::Waiting);
}
