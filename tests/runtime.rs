// Translated from GT4 Revisited tests/test_menu_run.cpp (the first tests: a made-up layout, no disc)
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).

//! The menu runtime on layouts made here: the event thread, keys, pages and the focus.

use gt4rs::layout::parse_layout;
use gt4rs::runtime::{Runtime, RuntimeConfig};
use gt4rs::vm::{Value, Vm};
use gt4rs::widget::{FOCUS, Key, LiveWidget, widget_value};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

type W = Rc<LiveWidget>;

/// A page with two buttons side by side, and a dialog.
const LAYOUT: &str = r#"Project {
	name string {"TestProject"}
	children [2] {
		RootWindow {
			name string {"Top"}
			children [2] {
				Composite { name string {"Left"} can_focus digit {1} geometry rectangle {100 100 80 30} }
				Composite { name string {"Right"} can_focus digit {1} geometry rectangle {300 100 80 30} }
			}
		}
		RootWindow {
			name string {"Dialog"}
			children [1] {
				Composite { name string {"OK"} can_focus digit {1} geometry rectangle {280 220 80 30} }
			}
		}
	}
}"#;

struct World {
    rt: Rc<Runtime>,
    vm: Vm,
    project: W,
}

fn world() -> World {
    let (rt, mut vm) = Runtime::new(Rc::new(|_| None), RuntimeConfig::default());
    let project = rt.start_layout(&mut vm, &parse_layout(LAYOUT).unwrap());
    World { rt, vm, project }
}

fn call(vm: &mut Vm, of: &Value, method: &str, args: Vec<Value>) -> Value {
    let f = vm.attribute(of, method).unwrap();
    vm.call(&f, &args).unwrap()
}

fn same(a: &Option<W>, b: &W) -> bool {
    a.as_ref().is_some_and(|a| Rc::ptr_eq(a, b))
}

/// The event thread: a key goes to the focused widget and up its parents; a handler that waits holds the thread; a dialog's own
/// event loop lets events through until it is left.
#[test]
fn the_event_thread_waits_and_nests() {
    let World { rt, mut vm, project } = world();
    let top = project.child("Top").unwrap();
    let dialog = project.child("Dialog").unwrap();
    let context = rt.context();
    let seen: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let result = Rc::new(Cell::new(0));
    // Left: activate waits half a second, then opens the dialog and waits in its event loop.
    {
        let (seen, context, dialog) = (seen.clone(), context.clone(), dialog.clone());
        top.child("Left").unwrap().module.define(
            "onActivate",
            Vm::native("test", move |v, _, _| {
                seen.borrow_mut().push("left activated".into());
                let (seen, context, dialog, result) =
                    (seen.clone(), context.clone(), dialog.clone(), Rc::new(Cell::new(0)));
                let _ = result;
                let sync = v.attribute(&context, "sync")?;
                let after: gt4rs::vm::AfterCall = Box::new(move |v2, _| {
                    seen.borrow_mut().push("waited".into());
                    call(v2, &context, "pushPage", vec![widget_value(Some(&dialog))]);
                    let update = call(v2, &context, "getUpdateContext", vec![]);
                    let enter = v2.attribute(&update, "enterEventLoop")?;
                    let seen = seen.clone();
                    v2.then_call(
                        &enter,
                        vec![],
                        Some(Box::new(move |_, _| {
                            seen.borrow_mut().push("dialog answered".into());
                            Ok(Value::integer(2))
                        })),
                    )?;
                    Ok(Value::Nil)
                });
                v.then_call(&sync, vec![Value::Float(0.5)], Some(after))?;
                Ok(Value::Nil)
            }),
        );
    }
    {
        let (result, dialog) = (result.clone(), dialog.clone());
        dialog.child("OK").unwrap().module.define(
            "onActivate",
            Vm::native("test", move |v, _, a| {
                result.set(7);
                call(v, &a[0], "closePage", vec![widget_value(Some(&dialog))]);
                let update = call(v, &a[0], "getUpdateContext", vec![]);
                call(v, &update, "leaveEventLoop", vec![]);
                Ok(Value::integer(2))
            }),
        );
    }
    {
        let seen = seen.clone();
        top.module.define(
            "onKeyPress",
            Vm::native("test", move |v, _, a| {
                let keysym = if a.len() > 1 { v.attribute(&a[1], "keysym")?.as_float() as i32 } else { 0 };
                seen.borrow_mut().push(format!("page saw key {keysym}"));
                Ok(Value::integer(0))
            }),
        );
    }
    {
        let seen = seen.clone();
        top.child("Right").unwrap().module.define(
            "onFocusEnter",
            Vm::native("test", move |_, _, _| {
                seen.borrow_mut().push("right focused".into());
                Ok(Value::integer(1))
            }),
        );
    }
    let left = top.child("Left").unwrap();
    let right = top.child("Right").unwrap();
    rt.open_page(&mut vm, &top, true, None);
    assert!(same(&rt.focused(), &left) && left.state.get() & FOCUS != 0);
    // Right moves the focus (the page's own handling of the key, after its script passed it on).
    rt.key(&mut vm, Key::Right, false);
    rt.update(&mut vm);
    // (the focus enter event comes the picture after)
    assert!(same(&rt.focused(), &right) && seen.borrow().len() == 1);
    rt.update(&mut vm);
    assert!(same(&rt.focused(), &right));
    assert_eq!(*seen.borrow(), ["page saw key 65363", "right focused"]);
    assert_eq!(rt.sound_calls().last().unwrap().text(), "sound.play(cursor)");
    rt.key(&mut vm, Key::Left, false);
    rt.update(&mut vm);
    assert!(same(&rt.focused(), &left));
    seen.borrow_mut().clear();
    // Accept: the handler waits 30 frames; a key pressed meanwhile is handled after it.
    rt.key(&mut vm, Key::Accept, false);
    rt.update(&mut vm);
    assert!(seen.borrow().len() == 2 && seen.borrow()[1] == "left activated" && !rt.idle());
    rt.key(&mut vm, Key::Right, false);
    for _ in 0..10 {
        rt.update(&mut vm);
    }
    // still waiting: nothing moved
    assert!(seen.borrow().len() == 2 && same(&rt.focused(), &left));
    for _ in 0..25 {
        rt.update(&mut vm);
    }
    // The dialog is open, its own loop running: the key queued went to the dialog's page.
    let ok = dialog.child("OK").unwrap();
    assert!(same(&rt.current_page(), &dialog) && same(&rt.focused(), &ok) && rt.idle());
    assert!(seen.borrow().len() >= 3 && seen.borrow()[2] == "waited");
    rt.key(&mut vm, Key::Accept, false);
    rt.settle(&mut vm, 600);
    assert!(result.get() == 7 && same(&rt.current_page(), &top) && rt.idle());
    assert_eq!(seen.borrow().last().unwrap(), "dialog answered");
    // flushKeyEvent drops the presses not yet handled.
    rt.key(&mut vm, Key::Right, false);
    call(&mut vm, &context, "flushKeyEvent", vec![]);
    rt.settle(&mut vm, 600);
    assert!(same(&rt.focused(), &left));
}

/// startPage closes the pages shown and opens the ones it is given, each once the one before has run its onInitialize.
#[test]
fn start_page_opens_pages_in_turn() {
    let World { rt, mut vm, project } = world();
    let top = project.child("Top").unwrap();
    let dialog = project.child("Dialog").unwrap();
    let order: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    for (page, name) in [(&top, "top"), (&dialog, "dialog")] {
        let on_init = order.clone();
        page.module.define(
            "onInitialize",
            Vm::native("test", move |_, _, _| {
                on_init.borrow_mut().push(format!("init {name}"));
                Ok(Value::Nil)
            }),
        );
        let on_fin = order.clone();
        page.module.define(
            "onFinalize",
            Vm::native("test", move |_, _, _| {
                on_fin.borrow_mut().push(format!("fin {name}"));
                Ok(Value::Nil)
            }),
        );
    }
    let context = rt.context();
    call(&mut vm, &context, "startPage", vec![widget_value(Some(&top)), widget_value(Some(&dialog))]);
    assert_eq!(*order.borrow(), ["init top", "init dialog"]);
    let names: Vec<String> = rt.pages().iter().map(|p| p.name()).collect();
    assert_eq!(names, ["Top", "Dialog"]);
    // The dialog is the page shown; a second startPage closes both, then opens its pages.
    order.borrow_mut().clear();
    call(&mut vm, &context, "startPage", vec![widget_value(Some(&top))]);
    assert_eq!(*order.borrow(), ["fin dialog", "fin top", "init top"]);
    assert_eq!(rt.pages().len(), 1);
    // closePage with no argument closes the page shown.
    call(&mut vm, &context, "closePage", vec![]);
    assert!(rt.pages().is_empty());
}

/// The focus goes to the page's first widget; a page without one hears accept itself in Prologue only.
#[test]
fn the_focus_and_the_pages_own_keys() {
    let World { rt, mut vm, project } = world();
    let top = project.child("Top").unwrap();
    let heard: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));
    {
        let heard_activate = heard.clone();
        top.module.define(
            "onActivate",
            Vm::native("test", move |_, _, _| {
                heard_activate.borrow_mut().push("activate");
                Ok(Value::Nil)
            }),
        );
        let heard = heard.clone();
        top.module.define(
            "onCancel",
            Vm::native("test", move |_, _, _| {
                heard.borrow_mut().push("cancel");
                Ok(Value::Nil)
            }),
        );
    }
    rt.open_page(&mut vm, &top, true, None);
    rt.update(&mut vm);
    // With the focus on Left the key goes up from it to the page.
    rt.key(&mut vm, Key::Accept, false);
    rt.key(&mut vm, Key::Cancel, false);
    rt.settle(&mut vm, 600);
    assert_eq!(*heard.borrow(), ["activate", "cancel"]);
    // No focus: the retail page does nothing with accept, and cancel is the page's own.
    gt4rs::widget::RuntimeHooks::set_focus(&*rt, &top, None);
    rt.update(&mut vm);
    heard.borrow_mut().clear();
    rt.key(&mut vm, Key::Accept, false);
    rt.key(&mut vm, Key::Cancel, false);
    rt.settle(&mut vm, 600);
    assert_eq!(*heard.borrow(), ["cancel"]);
}

/// finish: the pages close, the widgets hear onUnload (children first), and what the scripts asked for next is kept.
#[test]
fn finish_closes_the_pages_and_keeps_what_was_asked() {
    let World { rt, mut vm, project } = world();
    let top = project.child("Top").unwrap();
    let order: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    for (w, name) in [(top.child("Left").unwrap(), "Left"), (top.clone(), "Top"), (project.clone(), "Project")] {
        let order = order.clone();
        w.module.define(
            "onUnload",
            Vm::native("test", move |_, _, _| {
                order.borrow_mut().push(format!("unload {name}"));
                Ok(Value::Nil)
            }),
        );
    }
    {
        let order = order.clone();
        top.module.define(
            "onFinalize",
            Vm::native("test", move |_, _, _| {
                order.borrow_mut().push("finalize Top".into());
                Ok(Value::Nil)
            }),
        );
    }
    rt.open_page(&mut vm, &top, true, None);
    rt.game.borrow_mut().next_menu_project = "arcade".into();
    call(&mut vm, &rt.context(), "finish", vec![]);
    assert!(rt.finished() && rt.pages().is_empty());
    assert_eq!(*order.borrow(), ["finalize Top", "unload Left", "unload Top", "unload Project"]);
    assert_eq!(rt.wanted_project(), "arcade");
    assert!(rt.log().last().unwrap().ends_with("next: arcade"));
}
