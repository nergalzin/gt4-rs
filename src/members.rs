// Translated from GT4 Revisited src/gt4r/menu/widget_classes.cpp
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).

//! What a script reaches on a widget by the name its class registers (`select_box.index`, `list.setItemCount()`, `page.setFocus()`):
//! `widget_class_member`, the table of the program's classes' members. Each name is the program's (its registration tables, the
//! addresses in the comments are the original's).
//!
//! What needs the 3D side, the pictures, the fonts or the project's texts (the photo mode's widgets, the camera face, a car face's
//! model, a picture's size, a text's measure, a translation) is asked of the runtime through `RuntimeHooks`; a runtime that does not
//! have them answers nothing and the member is the plain one (or a stand-in).

use crate::classes::*;
use crate::float_text::c_g;
use crate::layout::{Property, Rect, strtof};
use crate::native::{Accessor, Object, Write, arg_int, arg_number, arg_text, object_value};
use crate::vm::{Args, Kind, R, Reference, Value, Variable, Vm};
use crate::widget::{LiveWidget, RuntimeHooks, constant, own_alpha, widget_of, widget_value};
use std::rc::{Rc, Weak};

type W = Rc<LiveWidget>;
type Member = Option<Rc<dyn Reference>>;
type Native = Box<dyn Fn(&mut Vm, &Value, Args) -> R<Value>>;

fn attr(read: impl Fn() -> Value + 'static, write: Option<Write>) -> Member {
    let a: Rc<dyn Reference> = Accessor::new(read, write);
    Some(a)
}

fn writer(f: impl Fn(&mut Vm, &Value) + 'static) -> Option<Write> {
    Some(Box::new(f))
}

/// A value the widget keeps under `name`, made as `make` says when first asked for.
fn kept(w: &LiveWidget, name: &str, make: impl FnOnce() -> Value) -> Member {
    let mut x = w.extras.borrow_mut();
    let cell = x.entry(name.to_string()).or_insert_with(|| {
        let r: Rc<dyn Reference> = Variable::new(make());
        r
    });
    Some(cell.clone())
}

fn callable(v: &Value) -> bool {
    v.heap().is_some_and(|h| h.callable())
}

fn num(v: &Value) -> f32 {
    if v.is_number() { v.as_float() } else { 0.0 }
}

/// The start of the character before byte `at` (menu/text_layout.h).
fn utf8_before(s: &[u8], at: usize) -> usize {
    let mut at = at.min(s.len());
    while at > 0 {
        at -= 1;
        if s[at] & 0xC0 != 0x80 {
            break;
        }
    }
    at
}

/// The nth row of a select box, the index held to its rows.
fn chosen_row(w: &LiveWidget) -> Option<W> {
    let rows = rows_of(w);
    if rows.is_empty() { None } else { Some(rows[w.index().clamp(0, rows.len() as i32 - 1) as usize].clone()) }
}

fn item_at(items: &[W], i: i32) -> Value {
    if i >= 0 && (i as usize) < items.len() { widget_value(Some(&items[i as usize])) } else { Value::Nil }
}

/// A scroll window's space is what its children cover with its own start (0x2D2BF8, 0x208568; with none, the window's size), and its
/// bars are laid out; a scroll box's content is as tall as what is in it.
fn update_geometry(w: &LiveWidget) {
    if w.is("ScrollWindow") {
        let Some(space) = scroll_content(w) else { return };
        let me = own_rect(w);
        if space.children.borrow().is_empty() {
            put_rect(&space, Rect { x: 0.0, y: 0.0, w: me.w, h: me.h });
        } else {
            let (mut x0, mut y0, mut x1, mut y1) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for c in space.children.borrow().iter() {
                let g = own_rect(c);
                // std::min / std::max as the original's: the first argument unless the second is the smaller (the larger)
                x0 = if g.x < x0 { g.x } else { x0 };
                y0 = if g.y < y0 { g.y } else { y0 };
                x1 = if x1 < g.x + g.w { g.x + g.w } else { x1 };
                y1 = if y1 < g.y + g.h { g.y + g.h } else { y1 };
            }
            put_rect(&space, Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 });
        }
        if let Some(bar) = w.child("hbar") {
            arrange_scroll_bar(&bar, true);
        }
        if let Some(bar) = w.child("vbar") {
            arrange_scroll_bar(&bar, false);
        }
        return;
    }
    if let Some(content) = scroll_content(w) {
        let mut bottom = 0.0f32;
        for c in content.children.borrow().iter() {
            if let Some(g) = c.rect()
                && c.visible()
                && bottom < g.y + g.h
            {
                bottom = g.y + g.h;
            }
        }
        if bottom > 0.0 {
            content.set_num("h", bottom);
        }
    }
}

/// The member of the widget's own class called `n`; none when the class has none of that name.
pub fn widget_class_member(w: &W, n: &str) -> Member {
    let rt = w.hooks()?;
    let rtw: Weak<dyn RuntimeHooks> = Rc::downgrade(&rt);
    let ty = w.ty();
    let ty = ty.as_str();
    let func = |f: Native| -> Member { Some(constant(Vm::native(n, f))) };
    let nothing = || func(Box::new(|_, _, _| Ok(Value::Nil)));
    // What the 3D side, the pictures and the project answer for: the photo mode's widgets, the camera face, a car face's car and model.
    if let Some(m) = rt.special_member(w, n) {
        return Some(m);
    }
    // The Analyzer's face: its control, the progress object and grab are values it keeps (mLoggerFace +0xA4 .. +0xAC).
    if ty == "LoggerFace" && matches!(n, "control" | "progress" | "grab") {
        return kept(w, n, || if n == "grab" { Value::Int(0) } else { Value::Nil });
    }

    if ty == "RootWindow" {
        match n {
            "setFocus" | "setFocusWidget" => {
                let (rtw, w) = (rtw, w.clone());
                return func(Box::new(move |_, _, a| {
                    let target = a.first().and_then(widget_of);
                    up(&rtw).set_focus(&w, target.as_ref());
                    Ok(Value::Nil)
                }));
            }
            "getFocusedWidget" | "getFocusWidget" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| {
                    let f = w.focus.borrow().focus.upgrade();
                    Ok(widget_value(f.as_ref()))
                }));
            }
            "focus_widget" => {
                let (r, wr, rtw) = (w.clone(), w.clone(), rtw);
                return attr(
                    move || {
                        let f = r.focus.borrow().focus.upgrade();
                        widget_value(f.as_ref())
                    },
                    writer(move |_vm, v| up(&rtw).set_focus(&wr, widget_of(v).as_ref())),
                );
            }
            "isClosed" => {
                let (rtw, w) = (rtw, w.clone());
                return func(Box::new(move |_, _, _| {
                    let open = up(&rtw).open_pages();
                    Ok(Value::Int(!open.iter().any(|p| Rc::ptr_eq(p, &w)) as i32))
                }));
            }
            // setExtraGpbName(name) (Prologue's mRootWindow, 0x22CE20): the pictures of `<project>/<LANG>/<name>.gpb` beside the
            // page's own (a license test's title, icon and map, its race code's pack).
            "setExtraGpbName" => {
                let rtw = rtw;
                return func(Box::new(move |_, _, a| {
                    if !a.is_empty() {
                        up(&rtw).load_extra_pack(&arg_text(a, 0, ""));
                    }
                    Ok(Value::Nil)
                }));
            }
            "buildDefaultList" | "fadein" | "fadeout" | "crossfade" | "resetToolTip" => return nothing(),
            _ => {}
        }
    }

    if ty == "SelectBox" || ty == "SelectBar" {
        let mv = |step: i32| -> Native {
            let (rtw, w) = (rtw.clone(), w.clone());
            Box::new(move |vm, _, _| {
                let before = w.index();
                widget_set_index(&*up(&rtw), Some(vm), &w, before + step, true);
                Ok(Value::Int((w.index() != before) as i32))
            })
        };
        match n {
            "incIndex" => return func(mv(1)),
            "decIndex" => return func(mv(-1)),
            "moveIndex" => {
                let (rtw, w) = (rtw, w.clone());
                return func(Box::new(move |vm, _, a| {
                    widget_set_index(&*up(&rtw), Some(vm), &w, arg_int(a, if a.len() > 1 { 1 } else { 0 }, 0), true);
                    Ok(Value::Nil)
                }));
            }
            "getFocusedWidget" => {
                let w = w.clone();
                return func(Box::new(
                    move |_, _, _| Ok(chosen_row(&w).map_or(Value::Nil, |r| widget_value(Some(&r)))),
                ));
            }
            "Count" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| Ok(Value::Int(rows_of(&w).len() as i32))));
            }
            "getItem" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    let i = if a.is_empty() { w.index() } else { arg_int(a, 0, 0) };
                    Ok(item_at(&rows_of(&w), i))
                }));
            }
            // callFocus(page): the page's focus comes to the box's chosen row; outFocus leaves it.
            "callFocus" | "outFocus" => {
                let inward = n == "callFocus";
                let (rtw, w) = (rtw, w.clone());
                return func(Box::new(move |_, _, a| {
                    let given = a.first().and_then(widget_of);
                    let Some(at) = given.or_else(|| w.page()) else { return Ok(Value::Nil) };
                    let rt = up(&rtw);
                    if inward {
                        if let Some(row) = chosen_row(&w) {
                            rt.set_focus(&at, Some(&row));
                        }
                    } else {
                        let f = at.focus.borrow().focus.upgrade();
                        if let Some(f) = f
                            && f.parent_widget().is_some_and(|p| Rc::ptr_eq(&p, &w))
                        {
                            rt.set_focus(&at, None);
                        }
                    }
                    Ok(Value::Nil)
                }));
            }
            // insertSortChild(context, item, before(a, b), equal(a, b)): the row goes in before the first one it sorts ahead of; a
            // row equal to one there is not added.
            "insertSortChild" => {
                let w = w.clone();
                return func(Box::new(move |vm, _, a| {
                    let mut item: Option<W> = None;
                    let mut rest: Vec<Value> = Vec::new();
                    for v in a {
                        match (&item, widget_of(v)) {
                            (None, Some(x)) => item = Some(x),
                            (Some(_), _) => rest.push(v.clone()),
                            _ => {}
                        }
                    }
                    let Some(item) = item else { return Ok(Value::Nil) };
                    let before = rest.first().cloned().unwrap_or(Value::Nil);
                    let equal = rest.get(1).cloned().unwrap_or(Value::Nil);
                    let mut at: Option<W> = None;
                    for row in rows_of(&w) {
                        let pair = [widget_value(Some(&item)), widget_value(Some(&row))];
                        if callable(&equal) && vm.call(&equal, &pair)?.truthy() {
                            return Ok(Value::Int(0));
                        }
                        if at.is_none() && callable(&before) && vm.call(&before, &pair)?.truthy() {
                            at = Some(row.clone());
                        }
                    }
                    w.append(&item, at.as_deref());
                    Ok(Value::Int(1))
                }));
            }
            "sort" => {
                let w = w.clone();
                return func(Box::new(move |vm, _, a| {
                    let by = a.last().cloned().unwrap_or(Value::Nil);
                    if !callable(&by) {
                        return Ok(Value::Nil);
                    }
                    // std::stable_sort with the script's comparison: a call that fails stops the sort and the error goes on
                    let kids: Vec<W> = w.children.borrow().clone();
                    let mut failed: Option<crate::vm::ScriptError> = None;
                    let mut less = |x: &W, y: &W| -> bool {
                        if failed.is_some() || !x.is_composite() || !y.is_composite() {
                            return false;
                        }
                        let pair = [widget_value(Some(x)), widget_value(Some(y))];
                        match vm.call(&by, &pair) {
                            Ok(v) => v.truthy(),
                            Err(e) => {
                                failed = Some(e);
                                false
                            }
                        }
                    };
                    let sorted = stable_sort(kids, &mut less);
                    if let Some(e) = failed {
                        return Err(e);
                    }
                    *w.children.borrow_mut() = sorted;
                    w.arrange();
                    Ok(Value::Nil)
                }));
            }
            "incLimit" | "decLimit" | "makeDisableList" => return nothing(),
            _ => {}
        }
    }

    if ty == "OptionMenu" {
        match n {
            // The row the closed menu shows. ❓ In the program a child of that name; here the chosen row of the list, which is what
            // shows.
            "selected_item" => {
                let w = w.clone();
                return attr(move || item_at(&option_items(&w), w.index()), writer(|_, _| {}));
            }
            "setIndex" => {
                // (context, index)
                let (rtw, w) = (rtw, w.clone());
                return func(Box::new(move |_, _, a| {
                    widget_set_index(&*up(&rtw), None, &w, arg_int(a, if a.len() > 1 { 1 } else { 0 }, 0), false);
                    Ok(Value::Nil)
                }));
            }
            "getItem" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    let i = if a.is_empty() { w.index() } else { arg_int(a, 0, 0) };
                    Ok(item_at(&option_items(&w), i))
                }));
            }
            "Count" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| Ok(Value::Int(option_items(&w).len() as i32))));
            }
            // The rows a script added to popup::vbox are taken up (0x2C8CC8): the index kept among them, the list closed, the chosen
            // row shown.
            "applyAppend" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| {
                    w.set_int("index", option_clamp(&w, w.index()));
                    w.set_int("is_popuped", 0);
                    arrange_option_menu(&w);
                    Ok(Value::Nil)
                }));
            }
            // (context, a flag per row) (0x2C9B68): the chosen row made insensitive moves the index to the first sensitive row.
            "setInsensitive" => {
                let (rtw, w) = (rtw, w.clone());
                return func(Box::new(move |_, _, a| {
                    let flags: Vec<Value> =
                        a.last().and_then(|v| v.items()).map(|l| l.borrow().clone()).unwrap_or_default();
                    let items = option_items(&w);
                    let mut chosen_off = false;
                    for (i, item) in items.iter().enumerate() {
                        let Some(flag) = flags.get(i) else { break };
                        let off = flag.truthy();
                        if i as i32 == w.index() && off {
                            chosen_off = true;
                        }
                        item.set("insensitive", &Value::Int(off as i32));
                    }
                    if chosen_off {
                        widget_set_index(&*up(&rtw), None, &w, 0, false);
                    }
                    Ok(Value::Nil)
                }));
            }
            _ => {}
        }
    }

    if ty == "SliderBar" || ty == "ScaleBar" {
        bar_init(w);
        let slider = ty == "SliderBar";
        if slider {
            // SliderBar's members (0x2DE4E8): whole numbers.
            let set_range = |w: &LiveWidget, lo: i32, mut hi: i32| {
                if hi < lo {
                    hi = lo;
                }
                w.set_int("min", lo);
                w.set_int("max", hi);
                w.set_int("display_min", lo);
                w.set_int("display_max", hi);
                w.set_int("index", w.index().clamp(lo, hi));
            };
            match n {
                "index" => {
                    let (r, wr) = (w.clone(), w.clone());
                    return attr(
                        move || Value::Int(r.index()),
                        writer(move |_vm, v| {
                            let (lo, hi) = (wr.num("min") as i32, wr.num("max") as i32);
                            wr.set_int("index", clamp_i(num(v) as i32, lo, hi));
                            wr.set_num("bar_shown", num(v)); // shown as given: an index out of the range slides in
                        }),
                    );
                }
                // the counter's end is passed as it is: max goes one up (0x2DF948)
                "min" => {
                    let (r, wr) = (w.clone(), w.clone());
                    return attr(
                        move || Value::Int(r.num("min") as i32),
                        writer(move |_vm, v| set_range(&wr, num(v) as i32, wr.num("max") as i32 + 1)),
                    );
                }
                "max" => {
                    let (r, wr) = (w.clone(), w.clone());
                    return attr(
                        move || Value::Int(r.num("max") as i32),
                        writer(move |_vm, v| set_range(&wr, wr.num("min") as i32, num(v) as i32)),
                    );
                }
                "range" => {
                    let (r, wr) = (w.clone(), w.clone());
                    return attr(
                        move || Value::array(vec![Value::Int(r.num("min") as i32), Value::Int(r.num("max") as i32)]),
                        writer(move |_vm, v| {
                            if let Some(l) = v.items()
                                && l.borrow().len() >= 2
                            {
                                let l = l.borrow();
                                set_range(&wr, num(&l[0]) as i32, num(&l[1]) as i32);
                            }
                        }),
                    );
                }
                "display_min" | "display_max" | "step" => {
                    let (r, wr, name) = (w.clone(), w.clone(), n.to_string());
                    let name2 = name.clone();
                    return attr(
                        move || Value::Int(r.num(&name) as i32),
                        writer(move |_vm, v| wr.set_int(&name2, num(v) as i32)),
                    );
                }
                "is_popuped" => {
                    let r = w.clone();
                    return attr(move || Value::Int(popup_open(&r) as i32), None);
                }
                "incIndex" | "decIndex" => {
                    let sign = if n == "incIndex" { 1 } else { -1 };
                    let w = w.clone();
                    return func(Box::new(move |_, _, a| {
                        Ok(Value::Int(slider_move(&w, sign * arg_int(a, 0, 1)) as i32))
                    }));
                }
                _ => {}
            }
        } else {
            // ScaleBar's members (0x237828): numbers.
            let clamped = |w: &LiveWidget, v: f32| {
                let lo = w.num_or("min", 0.0);
                let hi = w.num_or("max", 100.0);
                clamp_f(v, lo, if lo < hi { hi } else { lo }) // std::max(min, max)
            };
            // (a number member that is clamped to the range on being set)
            let bar = |name: &'static str, fallback: f32, clamp_it: bool| -> Member {
                let (r, wr) = (w.clone(), w.clone());
                attr(
                    move || Value::number(r.num_or(name, fallback)),
                    writer(move |_vm, v| wr.set_num(name, if clamp_it { clamped(&wr, num(v)) } else { num(v) })),
                )
            };
            match n {
                "value" => return bar("value", 0.0, true),
                "current_value" => return bar("current_value", 0.0, true),
                "repeat_start" => return bar("repeat_start", 0.0, true),
                // rounded half away from zero
                "index" => {
                    let (r, wr) = (w.clone(), w.clone());
                    return attr(
                        move || {
                            let v = r.num_or("value", 0.0);
                            Value::Int((if v >= 0.0 { v + 0.5 } else { v - 0.5 }) as i32)
                        },
                        writer(move |_vm, v| wr.set_num("value", clamped(&wr, num(v)))),
                    );
                }
                "min" => {
                    let (r, wr) = (w.clone(), w.clone());
                    return attr(
                        move || Value::number(r.num_or("min", 0.0)),
                        writer(move |_vm, v| {
                            wr.set_num("min", num(v));
                            wr.set_num("display_min", num(v));
                        }),
                    );
                }
                "max" => {
                    let (r, wr) = (w.clone(), w.clone());
                    return attr(
                        move || Value::number(r.num_or("max", 100.0)),
                        writer(move |_vm, v| {
                            wr.set_num("max", num(v));
                            wr.set_num("display_max", num(v));
                        }),
                    );
                }
                "range" => {
                    let (r, wr) = (w.clone(), w.clone());
                    return attr(
                        move || {
                            Value::array(vec![
                                Value::number(r.num_or("min", 0.0)),
                                Value::number(r.num_or("max", 100.0)),
                            ])
                        },
                        writer(move |_vm, v| {
                            let Some(l) = v.items() else { return };
                            let l = l.borrow();
                            if l.len() < 2 {
                                return;
                            }
                            wr.set_num("min", num(&l[0]));
                            wr.set_num("display_min", num(&l[0]));
                            wr.set_num("max", num(&l[1]));
                            wr.set_num("display_max", num(&l[1]));
                        }),
                    );
                }
                "display_min" => return bar("display_min", 0.0, false),
                "display_max" => return bar("display_max", 0.0, false),
                "step" => return bar("step", 0.0, false),
                "popup" => {
                    let (r, wr) = (w.clone(), w.clone());
                    return attr(
                        move || Value::Int(popup_open(&r) as i32),
                        writer(move |_vm, v| wr.set_int("is_popuped", v.truthy() as i32)),
                    );
                }
                "cancel" => {
                    let r = w.clone();
                    return attr(move || Value::Int((r.num("cancel") != 0.0) as i32), None);
                }
                "incValue" | "decValue" => {
                    let sign = if n == "incValue" { 1.0f32 } else { -1.0 };
                    let w = w.clone();
                    return func(Box::new(move |_, _, a| {
                        let by = arg_number(a, 0, w.num_or("step", 1.0));
                        let v = clamped(&w, w.num_or("value", 0.0) + sign * by);
                        w.set_num("value", v);
                        Ok(Value::Nil)
                    }));
                }
                _ => {}
            }
        }
    }

    if ty == "ListBox" {
        match n {
            // setItemTemplate(context, widget) (0x2B48F0): a copy kept; the rows take its size.
            "setItemTemplate" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    let from = a.last().and_then(widget_of);
                    w.list.borrow_mut().template = from.as_ref().map(|f| f.copy());
                    if let Some(g) = from.as_ref().and_then(|f| f.rect()) {
                        w.item_w.set(g.w);
                        w.item_h.set(g.h);
                    }
                    for item in w.list.borrow_mut().items.iter_mut() {
                        item.drawn = None;
                    }
                    Ok(Value::Nil)
                }));
            }
            // setItemCount(n) (0x2B4A00): rows kept up to n, new ones empty; the focus kept among them; every row in range enters
            // again.
            "setItemCount" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    let count = arg_int(a, if a.len() > 1 { 1 } else { 0 }, 0).max(0);
                    if count == list_count(&w) {
                        return Ok(Value::Nil);
                    }
                    w.list.borrow_mut().items.resize_with(count as usize, Default::default);
                    lb_set_focus(&w, list_focus_index(&w));
                    w.list.borrow_mut().redraw = true;
                    Ok(Value::Nil)
                }));
            }
            "getItemCount" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| Ok(Value::Int(list_count(&w)))));
            }
            // getItemWidget(index): the row's widget or nil; getItemWidget(index, context): made from the template when there is
            // none (0x2AF738).
            "getItemWidget" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    Ok(widget_value(lb_widget(&w, arg_int(a, 0, -1), a.len() >= 2).as_ref()))
                }));
            }
            "setItemWidget" => {
                // (index, context, widget)
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    let i = arg_int(a, 0, -1);
                    if i >= 0 && i < list_count(&w) {
                        let to = if a.len() > 2 { widget_of(&a[2]) } else { None };
                        if let Some(t) = &to {
                            t.set_parent(&w);
                        }
                        w.list.borrow_mut().items[i as usize].widget = to;
                    }
                    Ok(Value::Nil)
                }));
            }
            "postRedraw" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| {
                    w.list.borrow_mut().redraw = true;
                    Ok(Value::Nil)
                }));
            }
            "incIndex" | "decIndex" => {
                let on = n == "incIndex";
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    Ok(Value::Int(lb_step(&w, if a.is_empty() { 1 } else { arg_int(a, 0, 1) }, on) as i32))
                }));
            }
            "focus_index" => {
                let (r, wr) = (w.clone(), w.clone());
                return attr(
                    move || Value::Int(list_focus_index(&r)),
                    writer(move |_vm, v| lb_set_focus(&wr, if v.is_number() { v.as_float() as i32 } else { 0 })),
                );
            }
            // the same as v_justify (the registration's 0x2AF470)
            "justify" => {
                let (r, wr) = (w.clone(), w.clone());
                return attr(
                    move || Value::number(r.num_or("v_justify", 0.0)),
                    writer(move |_vm, v| wr.set_num("v_justify", if v.is_number() { v.as_float() } else { 0.0 })),
                );
            }
            "update_callback" | "visible_callback" | "focus_callback" => return kept(w, n, || Value::Nil),
            // Drag mode: enterDragMode(context, icon) takes the focused row as the one dragged, leaveDragMode(context) drops it;
            // drag_index is that row, -1 out of drag mode (the music list's Cross drops the rows when it is 0 or more). ❓ The icon
            // is not drawn.
            "enterDragMode" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| {
                    w.list.borrow_mut().drag = list_focus_index(&w);
                    Ok(Value::Nil)
                }));
            }
            "leaveDragMode" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| {
                    w.list.borrow_mut().drag = -1;
                    Ok(Value::Nil)
                }));
            }
            "drag_index" => {
                let (r, wr) = (w.clone(), w.clone());
                return attr(
                    move || Value::Int(r.list.borrow().drag),
                    writer(move |_vm, v| {
                        wr.list.borrow_mut().drag = if v.is_number() { v.as_float() as i32 } else { -1 }
                    }),
                );
            }
            _ => {}
        }
        // A row's flags: getItemX(index), setItemX(index, value) (0x2AFAD8 on).
        let rows = |w: &LiveWidget, a: Args| -> Option<usize> {
            let i = arg_int(a, 0, -1);
            if i >= 0 && i < list_count(w) { Some(i as usize) } else { None }
        };
        let flag = |get: fn(&crate::widget::ListItem) -> i32,
                    set: fn(&mut crate::widget::ListItem, i32),
                    getter: bool|
         -> Member {
            let w = w.clone();
            if getter {
                func(Box::new(move |_, _, a| Ok(Value::Int(rows(&w, a).map_or(0, |i| get(&w.list.borrow().items[i]))))))
            } else {
                func(Box::new(move |_, _, a| {
                    if let Some(i) = rows(&w, a) {
                        set(&mut w.list.borrow_mut().items[i], arg_int(a, 1, 1));
                    }
                    Ok(Value::Nil)
                }))
            }
        };
        match n {
            "getItemVisible" => return flag(|i| i.visible as i32, |_, _| {}, true),
            "setItemVisible" => return flag(|_| 0, |i, v| i.visible = v != 0, false),
            "getItemUpdate" => return flag(|i| i.update, |_, _| {}, true),
            "setItemUpdate" => return flag(|_| 0, |i, v| i.update = v, false),
            "getItemActive" => return flag(|i| i.active as i32, |_, _| {}, true),
            "setItemActive" => return flag(|_| 0, |i, v| i.active = v != 0, false),
            "getItemInsensitive" => return flag(|i| i.insensitive as i32, |_, _| {}, true),
            "setItemInsensitive" => return flag(|_| 0, |i, v| i.insensitive = v != 0, false),
            _ => {}
        }
    }

    if ty == "ScrollWindow" || ty == "ScrollBox" {
        match n {
            "updateGeometry" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| {
                    update_geometry(&w);
                    Ok(Value::Nil)
                }));
            }
            // warp(widget): the space is at once where it shows the widget (0x2D2918).
            "warp" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    let Some(content) = scroll_content(&w) else { return Ok(Value::Nil) };
                    let to = a.last().and_then(widget_of);
                    if w.is("ScrollWindow") {
                        if let Some(t) = to
                            && let Some((x, y)) = scroll_window_target(&w, &t)
                        {
                            content.set_num("x", x);
                            content.set_num("y", y);
                        }
                    } else {
                        content.set_num("y", w.scroll_target.get());
                    }
                    Ok(Value::Nil)
                }));
            }
            _ => {}
        }
    }

    if ty == "TextFace" || ty == "ToolTipFace" || ty == "InputTextFace" {
        // `color`: the text's colour (`text_color`): the race menus copy a hidden face's to the player's grid row (quick-arcade's
        // MyGridColor) and to the tires' column.
        if n == "color" {
            let (r, wr, rtw) = (w.clone(), w.clone(), rtw);
            return attr(
                move || r.get("text_color"),
                writer(move |vm, v| {
                    // A color object (MColorObject: its r, g, b, a, 0 .. 1), as the diary's days give it.
                    let rt = up(&rtw);
                    if v.kind() == Kind::Object && rt.attribute_of(vm, v, "r").is_number() {
                        let mut rgba = Vec::new();
                        for part in ["r", "g", "b", "a"] {
                            let p = rt.attribute_of(vm, v, part);
                            let f = if p.is_number() { clamp_f(p.as_float(), 0.0, 1.0) } else { 1.0 };
                            rgba.push(Value::Int((f * 255.0).round() as i32));
                        }
                        wr.set_property("text_color", &Value::array(rgba));
                        return;
                    }
                    wr.set_property("text_color", v);
                }),
            );
        }
        // `value`: what the face shows: the value set, else its text, else its key's text in the page the layout has it in (the
        // memory card pages' StoreHouse texts).
        if n == "value" && ty == "TextFace" {
            let (r, wr, rtw) = (w.clone(), w.clone(), rtw);
            return attr(
                move || {
                    let (value, text, key) = {
                        let d = r.data.borrow();
                        (d.text("value", ""), d.text("text", ""), d.text("key", ""))
                    };
                    if !value.is_empty() {
                        return Value::string(value);
                    }
                    if !text.is_empty() {
                        return Value::string(text);
                    }
                    if key.is_empty() {
                        return Value::string("");
                    }
                    let page = r.page();
                    let place = if r.has("key_page") {
                        r.data.borrow().text("key_page", "")
                    } else {
                        page.as_ref().map(|p| p.name()).unwrap_or_default()
                    };
                    Value::string(match &page {
                        Some(p) => up(&rtw).translate(p, &place, &key),
                        None => key,
                    })
                },
                writer(move |_vm, v| wr.set_property("value", v)),
            );
        }
        if n == "getTextSize" {
            let (w, rtw) = (w.clone(), rtw);
            return func(Box::new(move |_, _, _| {
                let (tw, th) = match up(&rtw).text_measure(&w) {
                    Some(m) => m,
                    // Without a font: a guess from the characters (8 x 16 at scale 1).
                    None => {
                        let len = w.data.borrow().text("text", "").len() as f32;
                        let sx = if w.has("scale_x") { w.num("scale_x") } else { 1.0 };
                        let sy = if w.has("scale_y") { w.num("scale_y") } else { 1.0 };
                        (len * 8.0 * sx, 16.0 * sy)
                    }
                };
                Ok(Value::array(vec![Value::number(tw), Value::number(th)]))
            }));
        }
        // abbreviate(): a text too long for its box ends in dots; adjustScale(): it is drawn narrower to fit (1: across, 2: down; a
        // scale the script sets after it stands). Both are done when the text is drawn.
        if n == "abbreviate" {
            let w = w.clone();
            return func(Box::new(move |_, _, _| {
                w.set_int("abbreviate", 1);
                Ok(Value::Nil)
            }));
        }
        if n == "adjustScale" {
            let w = w.clone();
            return func(Box::new(move |_, _, _| {
                w.set_int("adjust_scale", 3);
                Ok(Value::Nil)
            }));
        }
    }
    if ty == "ToolTipFace" {
        // A tip is its page's when it loads (0x24A020) and shows the focused widget's tool tip (its `tooltip_key`); remove() takes it
        // off the page (0x249FF0) and its text away, attach() puts it back (0x249FB8).
        match n {
            "remove" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| {
                    w.set_property("value", &Value::string(""));
                    w.set_int("detached", 1);
                    Ok(Value::Nil)
                }));
            }
            "attach" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| {
                    w.set_int("attached", 1);
                    w.set_int("detached", 0);
                    Ok(Value::Nil)
                }));
            }
            "resetAction" => return nothing(),
            _ => {}
        }
    }

    // A progress bar's `progress`: the MProgress it shows (no layout property).
    if ty == "ProgressFace" && n == "progress" {
        return kept(w, "progress", || Value::Nil);
    }
    // texcoord_top / _bottom / _left / _right = t (mImageFace's, 0x2A1748 / 0x2A17E8 / 0x2A1888 / 0x2A1928): an edge of the picture's
    // corners (`texcoord`, clockwise from the top left; the whole picture until set) moved to t: the top corners' v, the bottom
    // ones', the left corners' u, the right ones'. A bar drawn narrower with its right edge at the same part of its picture shows
    // that part, not the whole squeezed.
    if matches!(ty, "ImageFace" | "FrameImageFace" | "MovieFace" | "ProgressFace") && n.starts_with("texcoord_") {
        let edge = match n {
            "texcoord_top" => Some(0),
            "texcoord_bottom" => Some(1),
            "texcoord_left" => Some(2),
            "texcoord_right" => Some(3),
            _ => None,
        };
        if let Some(edge) = edge {
            let axis = if edge < 2 { 1 } else { 0 }; // v for top and bottom, u for left and right
            let (r, wr) = (w.clone(), w.clone());
            return attr(
                move || {
                    let d = r.data.borrow();
                    let c = TEXCOORD_CORNERS[edge][0];
                    if let Some(p) = d.find("texcoord")
                        && p.items.len() >= 4
                        && p.items[c].values.len() > axis
                    {
                        return Value::number(strtof(&p.items[c].values[axis]));
                    }
                    Value::number(if edge == 1 || edge == 3 { 1.0 } else { 0.0 })
                },
                writer(move |_vm, v| set_texcoord_edge(&wr, edge, if v.is_number() { v.as_float() } else { 0.0 })),
            );
        }
    }
    if matches!(ty, "ImageFace" | "FrameImageFace" | "ColorChipFace" | "CarFace") {
        match n {
            "getImagePath" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| Ok(w.get("image_path"))));
            }
            "setImagePath" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    if let Some(v) = a.last() {
                        w.set_property("image_path", v);
                    }
                    Ok(Value::Nil)
                }));
            }
            // adjustSize(): the face takes its picture's size.
            "adjustSize" => {
                let (rtw, w) = (rtw, w.clone());
                return func(Box::new(move |_, _, _| {
                    if let Some((pw, ph)) = up(&rtw).picture_size(&w) {
                        w.set_num("w", pw);
                        w.set_num("h", ph);
                    }
                    Ok(Value::Nil)
                }));
            }
            _ => {}
        }
        // setData(car, index): a paint chip takes the car's paint of that index; setData(garage car): that car's own paint (the
        // header's car, the used cars' rows).
        if ty == "ColorChipFace" && n == "setData" {
            let w = w.clone();
            return func(Box::new(move |vm, _, a| {
                if a.is_empty() {
                    return Ok(Value::Nil);
                }

                let i: i32 = if a.len() >= 2 {
                    arg_int(a, 1, 0)
                } else {
                    let own = vm.attribute(&a[0], "getColorIndex")?;
                    if own.is_nil() {
                        return Ok(Value::Nil);
                    }
                    let v = vm.call(&own, &[])?;
                    if !v.is_number() {
                        return Ok(Value::Nil);
                    }
                    v.as_float() as i32
                };
                let getter = vm.attribute(&a[0], "getColors")?;
                let colors = vm.call(&getter, &[])?;
                let Some(list) = colors.items() else { return Ok(Value::Nil) };
                let color = {
                    let l = list.borrow();
                    if i < 0 || i as usize >= l.len() {
                        return Ok(Value::Nil);
                    }
                    l[i as usize].clone()
                };
                let chip = vm.attribute(&color, "chip")?;
                set_chip_words(&w, &chip);
                Ok(Value::Nil)
            }));
        }
        // setColor(words): the chip words of a paint (MQuickWork.getColorChipInfo).
        if ty == "ColorChipFace" && n == "setColor" {
            let w = w.clone();
            return func(Box::new(move |_, _, a| {
                if let Some(v) = a.first() {
                    set_chip_words(&w, v);
                }
                Ok(Value::Nil)
            }));
        }
        if ty == "CarFace" && n == "loadModelSet" {
            let w = w.clone();
            return func(Box::new(move |_, _, a| {
                let Some(first) = a.first() else { return Ok(Value::Nil) };
                let path = first.to_text();
                let sets = w.data.borrow().text("model_sets", "");
                if !format!("|{sets}|").contains(&format!("|{path}|")) {
                    w.set_property(
                        "model_sets",
                        &Value::string(if sets.is_empty() { path } else { format!("{sets}|{path}") }),
                    );
                }
                Ok(Value::Nil)
            }));
        }
        if matches!(
            n,
            "setData" | "setColor" | "syncLoading" | "loadModelSet" | "loadModelMotion" | "loadModelOptionMotion"
        ) || (n == "setColorIndex" && ty != "CarFace")
        {
            return nothing();
        }
    }
    if ty == "CarFace" {
        // car_code: the car shown; car_data: an MCarGarage of it; car_model: where the model stands and how it turns (MCarModel's
        // attributes, kept for the scene that draws it). The last three need the 3D side: `special_member` answers for them.
        // stream (Prologue's MModelStream): load(name), sync_mpeg; the app moves the face's camera and lights by it
        // (menu/model_stream_prologue.h).
        if n == "stream" {
            let w2 = w.clone();
            return kept(w, "stream", move || {
                let stream = Object::new("MModelStream");
                stream.method("load", move |_, _, a| {
                    if let Some(v) = a.last() {
                        w2.set_property("model_stream", &Value::string(v.to_text()));
                    }
                    Ok(Value::Nil)
                });
                stream.set("sync_mpeg", Value::Int(0));
                object_value(stream)
            });
        }
        if n == "car_code" {
            let (r, wr) = (w.clone(), w.clone());
            return attr(
                move || Value::string(r.data.borrow().text("car_code", "")),
                writer(move |_vm, v| {
                    wr.set_property("car_code", &Value::string(if v.is_nil() { String::new() } else { v.to_text() }))
                }),
            );
        }
        if n == "setColorIndex" {
            let w = w.clone();
            return func(Box::new(move |_, _, a| {
                w.set_int("car_color", arg_int(a, 0, 0));
                Ok(Value::Nil)
            }));
        }
    }
    if ty == "ColorFace" || ty == "ColorWindow" {
        match n {
            "getAlpha" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| Ok(Value::number(own_alpha(&w)))));
            }
            "setAlpha" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    if let Some(v) = a.first() {
                        w.set_property("alpha", v);
                    }
                    Ok(Value::Nil)
                }));
            }
            "getColor" => return nothing(),
            _ => {}
        }
    }
    if ty == "SlideShowFace" {
        // doPlay(), doStop(), isPlaying() (the state at +0xAC): the photos are the drawing's (app/menu_slides.h); `shuffle` and `demo`
        // are plain attributes.
        match n {
            "doPlay" | "doStop" => {
                let (w, play) = (w.clone(), n == "doPlay");
                return func(Box::new(move |_, _, _| {
                    w.set_int("slide_playing", play as i32);
                    Ok(Value::Nil)
                }));
            }
            "isPlaying" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| Ok(Value::Int((w.num("slide_playing") != 0.0) as i32))));
            }
            _ => {}
        }
    }
    if ty == "MovieFace" {
        match n {
            // setFrameHook(frame, function name): that function of the face is called when the movie shows that frame;
            // setUnUpdate(): the movie stops moving (app/menu_movies.cpp).
            "setFrameHook" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    w.set_int("frame_hook", arg_int(a, 0, -1));
                    w.set_property("frame_hook_event", a.get(1).unwrap_or(&Value::string("")));
                    Ok(Value::Nil)
                }));
            }
            "setUnUpdate" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    w.set_int("un_update", if a.is_empty() { 1 } else { a[0].truthy() as i32 });
                    Ok(Value::Nil)
                }));
            }
            // reserveName(name), load(context, name): the movie it plays from its next picture. (A movie is let go when its face is
            // no longer drawn, not by unload.)
            "reserveName" | "load" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    if let Some(v) = a.last()
                        && v.kind() == Kind::String
                    {
                        w.set_property("movie_name", v);
                    }
                    Ok(Value::Nil)
                }));
            }
            "refOther" | "unload" => return nothing(),
            _ => {}
        }
    }
    if ty == "ModelFace" {
        match n {
            // setModelSetPath(path, a, from disk, b) (0x2BB220: the path, then three flags of +0x308; the second is
            // model_set_from_disk, 0x2BE938): the prize page's money pouch, piece/prize/other.mdl. getModelSetPath: the path.
            "setModelSetPath" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    let Some(first) = a.first() else { return Ok(Value::Nil) };
                    w.set_property("model_set_path", &Value::string(first.to_text()));
                    if a.len() > 2 {
                        w.set_int("model_set_from_disk", a[2].truthy() as i32);
                    }
                    Ok(Value::Nil)
                }));
            }
            "getModelSetPath" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| Ok(Value::string(w.data.borrow().text("model_set_path", "")))));
            }
            // stopRotate(): the spin stops when it next comes round to the home rotation (0x2BBFA8).
            "stopRotate" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| {
                    w.stop_rotate.set(true);
                    Ok(Value::Nil)
                }));
            }
            "getEnvImagePath" | "setEnvImagePath" | "getModelMotionPath" | "setModelMotionPath" | "reset" => {
                return nothing();
            }
            _ => {}
        }
    }
    if ty == "TextBoxFace" && n == "clear" {
        return nothing();
    }
    if ty == "FlashFace" {
        match n {
            // reset(t): the movie from t seconds (0x292170): counted by the drawer from now.
            "reset" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    w.set_int("flash_restarts", w.num("flash_restarts") as i32 + 1);
                    w.set_num(
                        "flash_restart_at",
                        if a.is_empty() || !a[0].is_number() { 0.0 } else { a[0].as_float() },
                    );
                    Ok(Value::Nil)
                }));
            }
            "getFlashPath" => {
                let w = w.clone();
                return func(Box::new(move |_, _, _| Ok(w.get("flash_path"))));
            }
            "setFlashPath" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    if let Some(v) = a.last() {
                        w.set_property("flash_path", v);
                    }
                    Ok(Value::Nil)
                }));
            }
            _ => {}
        }
    }
    if ty == "GraphFace" && n == "changePoints" {
        // changePoints(pairs, start = 0): points from `start` replaced, as many as there are.
        let w = w.clone();
        return func(Box::new(move |_, _, a| {
            let Some(pairs) = a.first().and_then(|v| v.items()) else { return Ok(Value::Nil) };
            let pairs: Vec<Value> = pairs.borrow().clone();
            let mut d = w.data.borrow_mut();
            let Some(at) = d.properties.iter().rposition(|q| q.name == "points") else { return Ok(Value::Nil) };
            let p: &mut Property = &mut d.properties[at];
            let start = if a.len() > 1 && a[1].is_number() { a[1].as_float().max(0.0) as usize } else { 0 };
            for (i, pair) in pairs.iter().enumerate() {
                if 2 * (start + i) + 1 >= p.values.len() {
                    break;
                }
                if let Some(xy) = pair.items() {
                    let xy = xy.borrow();
                    if xy.len() >= 2 {
                        p.values[2 * (start + i)] = c_g(xy[0].as_float() as f64, 6);
                        p.values[2 * (start + i) + 1] = c_g(xy[1].as_float() as f64, 6);
                    }
                }
            }
            Ok(Value::Nil)
        }));
    }
    if ty == "InputTextFace" {
        // The text typed (`value`), at most `max_input_length` characters, and the place the next letter goes: kept as the letters
        // after it (`input_after`), the end to begin with. (The program's key handling, 0x2A6D10.)
        fn place(face: &LiveWidget, value: &[u8]) -> usize {
            let mut at = value.len();
            let mut k = face.num("input_after") as i32;
            while k > 0 && at > 0 {
                at = utf8_before(value, at);
                k -= 1;
            }
            at
        }
        fn after(face: &LiveWidget, n: i32) {
            face.set_int("input_after", n.max(0));
        }
        let text_of = |w: &LiveWidget| w.data.borrow().text("value", "").into_bytes();
        let keep = |w: &LiveWidget, v: Vec<u8>| {
            w.set_property("value", &Value::string(String::from_utf8_lossy(&v).into_owned()))
        };
        match n {
            "putString" => {
                let w = w.clone();
                return func(Box::new(move |_, _, a| {
                    let mut value = text_of(&w);
                    let typed: Vec<u8> = a.first().map(|v| v.to_text().into_bytes()).unwrap_or_default();
                    let most = if w.has("max_input_length") {
                        w.num("max_input_length").max(0.0) as usize
                    } else {
                        value.len() + typed.len()
                    };
                    if value.len() >= most {
                        return Ok(Value::Nil);
                    }
                    let at = place(&w, &value);
                    let take = (most - value.len()).min(typed.len());
                    value.splice(at..at, typed[..take].iter().copied());
                    keep(&w, value);
                    Ok(Value::Nil)
                }));
            }
            "backspace" | "delete" => {
                let (w, back) = (w.clone(), n == "backspace");
                return func(Box::new(move |_, _, _| {
                    let mut value = text_of(&w);
                    let at = place(&w, &value);
                    if if back { at == 0 } else { at >= value.len() } {
                        return Ok(Value::Nil);
                    }
                    let from = if back { utf8_before(&value, at) } else { at };
                    let mut to = at;
                    if !back {
                        to = at + 1;
                        while to < value.len() && value[to] & 0xC0 == 0x80 {
                            to += 1;
                        }
                        after(&w, w.num("input_after") as i32 - 1);
                    }
                    value.drain(from..to);
                    keep(&w, value);
                    Ok(Value::Nil)
                }));
            }
            "left" | "right" => {
                let (w, left) = (w.clone(), n == "left");
                return func(Box::new(move |_, _, _| {
                    if !left || place(&w, &text_of(&w)) > 0 {
                        after(&w, w.num("input_after") as i32 + if left { 1 } else { -1 });
                    }
                    Ok(Value::Nil)
                }));
            }
            _ => {}
        }
    }
    // The boxes that lay their children out: adjustSize() and the automatic rows and columns.
    if w.is_composite() {
        // adjustSize() (mComposite's, 0x207DB0): each face child goes to the box's top left, and the box takes the largest of their
        // sizes: a picture face its picture's (vf55, 0x2A2360), any other face its own. Other children neither move nor count. (A
        // face without a rectangle of its own stays so: it is at the top left already and fills the box at its new size.)
        if n == "adjustSize" {
            let (rtw, w) = (rtw, w.clone());
            return func(Box::new(move |_, _, _| {
                let (mut width, mut height) = (0.0f32, 0.0f32);
                let kids: Vec<W> = w.children.borrow().clone();
                for c in &kids {
                    if !c.is_face() {
                        continue;
                    }
                    let t = c.ty();
                    let mut size = None;
                    if matches!(t.as_str(), "ImageFace" | "FrameImageFace" | "ProgressFace") {
                        size = up(&rtw).picture_size(c);
                    }
                    let (sw, sh) = size.unwrap_or_else(|| (c.get("w").as_float(), c.get("h").as_float()));
                    if c.has("geometry") {
                        c.set_num("x", 0.0);
                        c.set_num("y", 0.0);
                    }
                    width = if width < sw { sw } else { width };
                    height = if height < sh { sh } else { height };
                }
                w.set_num("w", width);
                w.set_num("h", height);
                Ok(Value::Nil)
            }));
        }
        // arrangeColAuto(columns, x gap, y gap): the children in rows of that many.
        if n == "arrangeColAuto" || n == "arrangeRowAuto" {
            let (w, by_columns) = (w.clone(), n == "arrangeColAuto");
            return func(Box::new(move |_, _, a| {
                let per = arg_int(a, 0, 1).max(1);
                let (gap_x, gap_y) = (arg_number(a, 1, 0.0), arg_number(a, 2, 0.0));
                let mut i = 0;
                let mut bottom = 0.0f32;
                let kids: Vec<W> = w.children.borrow().clone();
                for c in &kids {
                    if !c.visible() || !c.is_composite() {
                        continue;
                    }
                    let g = c.rect();
                    let (cw, ch) = g.map_or((0.0, 0.0), |g| (g.w, g.h));
                    let col = if by_columns { i % per } else { i / per };
                    let row = if by_columns { i / per } else { i % per };
                    c.set_num("x", col as f32 * (cw + gap_x));
                    c.set_num("y", row as f32 * (ch + gap_y));
                    let low = row as f32 * (ch + gap_y) + ch;
                    bottom = if bottom < low { low } else { bottom };
                    i += 1;
                }
                if bottom > 0.0 {
                    w.set_num("h", bottom);
                }
                Ok(Value::Nil)
            }));
        }
    }
    None
}

fn up(r: &Weak<dyn RuntimeHooks>) -> Rc<dyn RuntimeHooks> {
    r.upgrade().expect("the runtime is alive while its widgets are used")
}

fn clamp_i(v: i32, lo: i32, hi: i32) -> i32 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

fn clamp_f(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

/// std::stable_sort with a `less` that may say anything: merge sort keeping the order of what does not sort apart.
fn stable_sort<T: Clone>(v: Vec<T>, less: &mut dyn FnMut(&T, &T) -> bool) -> Vec<T> {
    if v.len() < 2 {
        return v;
    }
    let right = v[v.len() / 2..].to_vec();
    let left = v[..v.len() / 2].to_vec();
    let (left, right) = (stable_sort(left, less), stable_sort(right, less));
    let mut out = Vec::with_capacity(left.len() + right.len());
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        if less(&right[j], &left[i]) {
            out.push(right[j].clone());
            j += 1;
        } else {
            out.push(left[i].clone());
            i += 1;
        }
    }
    out.extend_from_slice(&left[i..]);
    out.extend_from_slice(&right[j..]);
    out
}
