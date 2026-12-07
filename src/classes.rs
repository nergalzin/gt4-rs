// Translated from GT4 Revisited src/gt4r/menu/widget_classes.cpp
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).

// The comparisons written `!(a < b)` are the original's: they are not the same as `b <= a` when a number is not a number, and the
// original's way is kept.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

//! The widget classes' own members and behavior: the page (MRootWindow), the boxes that choose (MSelectBox, MSelectBar,
//! MOptionMenu, MSliderBar, MScaleBar, MListBox), the scroll window and the faces. Each class's member names are the program's
//! (its registration tables); what is read from the program's routines and what is judged from the scripts is in GT4 Revisited's
//! `docs/formats/menu.md` ("Running").
//!
//! What a class asks of the runtime is `RuntimeHooks` (sounds, calling a script function, the focus).

use crate::layout::Property;
use crate::layout::Rect;
use crate::layout::strtol;
use crate::native::Object;
use crate::vm::{Value, Vm};
use crate::widget::{
    ACTIVE, FOCUS, INSENSITIVE, Key, LiveWidget, PRELIGHT, RuntimeHooks, is_select_box, state_shows, widget_value,
};
use std::rc::Rc;

type W = Rc<LiveWidget>;

/// C++'s std::clamp: a range the wrong way round does not stop the program (f32::clamp panics on one).
pub(crate) fn clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

/// The rows of a box that chooses: its children that are windows (the faces are its own look).
pub fn rows_of(boxed: &LiveWidget) -> Vec<W> {
    boxed.children.borrow().iter().filter(|c| c.is_composite()).cloned().collect()
}

/// An option menu's list: popup::vbox (the layouts' own names).
fn option_list(menu: &LiveWidget) -> Option<W> {
    menu.child("popup")?.child("vbox")
}

pub(crate) fn option_items(menu: &LiveWidget) -> Vec<W> {
    option_list(menu).map(|l| rows_of(&l)).unwrap_or_default()
}

pub(crate) fn popup_open(w: &LiveWidget) -> bool {
    w.num("is_popuped") != 0.0
}

fn play(rt: &dyn RuntimeHooks, name: &str) {
    rt.sound("sound", "play", &[Value::string(name)]);
}

// ---- the option menu (GT4 Revisited docs/formats/menu.md "OptionMenu"; mOptionMenu, 0x2C7498 on)
//
// Its index is a counter over the list's rows (0..count, no wrap unless the layout's `repeat`, 0x2C9DB0). Opening (0x2C9098)
// stacks the rows of popup::vbox, puts the list so the chosen row lies on the menu, keeps it inside the page's band (a twentieth
// of the page's height off each edge), and fades the popup in; up and down move the index over the sensitive rows and scroll a
// list taller than the band (0x2C98F0, eased each picture by 0x2C9C90); accept keeps the index, cancel puts the old one back
// (0x2C93C0).

/// The first sensitive row at or after `from` (0x2C9740), or at or before it (0x2C97E8); none: -1.
fn option_sensitive(menu: &LiveWidget, from: i32, forward: bool) -> i32 {
    let items = option_items(menu);
    if forward {
        for i in from.max(0)..items.len() as i32 {
            if !items[i as usize].insensitive() {
                return i;
            }
        }
    } else {
        for i in (0..=from.min(items.len() as i32 - 1)).rev() {
            if !items[i as usize].insensitive() {
                return i;
            }
        }
    }
    -1
}

/// The index kept in the counter's range (0x57CD48): 0 with no rows, else 0..count - 1.
pub(crate) fn option_clamp(menu: &LiveWidget, index: i32) -> i32 {
    let n = option_items(menu).len() as i32;
    if n <= 0 { 0 } else { index.clamp(0, n - 1) }
}

/// The counter moved by `step` (0x57CF10): wrapping with `repeat`, else held at the ends; true when it changed.
fn option_step(menu: &LiveWidget, step: i32) -> bool {
    let n = option_items(menu).len() as i32;
    if n <= 0 {
        return false;
    }
    let before = menu.index();
    let mut at = before + step;
    if menu.num("repeat") != 0.0 {
        at = ((at % n) + n) % n;
    } else {
        at = at.clamp(0, n - 1);
    }
    menu.set_int("index", at);
    at != before
}

/// What shows (0x2C8198, 0x2C8410): closed, the chosen row alone at the menu's top left (the program's copy of it,
/// `selected_item`, without its active state); open, every row, the chosen one active (its dot). A row fills the list's width
/// (0x2C8FA8 marks each x_expand and x_fill when the menu does not pack).
pub fn arrange_option_menu(menu: &LiveWidget) {
    let (Some(popup), Some(list)) = (menu.child("popup"), option_list(menu)) else { return };
    let open = popup_open(menu);
    let items = rows_of(&list);
    let index = menu.index();
    for (i, item) in items.iter().enumerate() {
        let chosen = i as i32 == index;
        if menu.num("packing") == 0.0 {
            item.set_int("pack_expand_x", 1);
            item.set_int("pack_fill_x", 1);
        }
        item.set_int("visible", (open || chosen) as i32);
        item.set_state(ACTIVE, open && chosen);
    }
    for c in list.children.borrow().iter() {
        if !c.is_composite() {
            c.set_int("visible", open as i32);
        }
    }
    for c in popup.children.borrow().iter() {
        if !c.is_composite() {
            c.set_int("visible", open as i32);
        }
    }
    if !open {
        list.set_num("y", 0.0);
        popup.set_num("opacity", 1.0);
    }
}

/// The list's rows one under the other (0x2C8FA8): the top pad, each row's height, `spacing` between two, the bottom pad.
/// Returns the whole height and the chosen row's top.
fn option_stack(menu: &LiveWidget) -> (f32, f32) {
    let mut chosen_y = 0.0;
    let Some(list) = option_list(menu) else { return (0.0, chosen_y) };
    let top = if list.has("pad_top") { list.num("pad_top") } else { list.num("border_height") };
    let bottom = if list.has("pad_bottom") { list.num("pad_bottom") } else { list.num("border_height") };
    let mut y = top;
    for (i, item) in rows_of(&list).iter().enumerate() {
        if i > 0 {
            y += list.num("spacing");
        }
        if i as i32 == menu.index() {
            chosen_y = y;
        }
        y += item.rect().map_or(128.0, |g| g.h);
    }
    (y + bottom, chosen_y)
}

/// The list's place on the screen set (its parent's place taken off), and the shadow beside it, 4 to the right and 4 down, at
/// its size.
fn option_place(menu: &LiveWidget, screen_y: f32) {
    let (Some(popup), Some(list)) = (menu.child("popup"), option_list(menu)) else { return };
    list.set_num("y", screen_y - popup.screen_rect().y);
    if let Some(shadow) = popup.child("shadow") {
        let Some(g) = list.rect() else { return };
        shadow.set_num("x", g.x + 4.0);
        shadow.set_num("y", g.y + 4.0);
        shadow.set_num("w", g.w);
        shadow.set_num("h", g.h);
    }
}

fn option_script(rt: &dyn RuntimeHooks, vm: &mut Vm, menu: &W, name: &str, args: Vec<Value>) {
    if menu.num("has_script") != 0.0 {
        rt.call_now(vm, menu, name, args);
    }
}

pub fn option_open(rt: &dyn RuntimeHooks, vm: &mut Vm, menu: &W) {
    let (popup, list) = (menu.child("popup"), option_list(menu));
    play(rt, "cursor");
    option_script(rt, vm, menu, "onPopupOpen", vec![rt.context()]);
    let (Some(popup), Some(list)) = (popup, list) else { return };
    menu.set_int("is_popuped", 1);
    arrange_option_menu(menu);
    let (total, chosen_y) = option_stack(menu);
    menu.set_num("om_total", total);
    list.set_num("h", total);
    let items = option_items(menu);
    let page = menu.page();
    if let (false, Some(page)) = (items.is_empty(), page.as_ref()) {
        // The band the list keeps inside: the page's height less a twentieth at each edge.
        let pr = page.screen_rect();
        let margin = pr.h / 20.0;
        menu.set_num("om_min", pr.y + margin);
        menu.set_num("om_max", (pr.y + pr.h) - margin);
        list.set_num("y", -chosen_y);
        let mut y = list.screen_rect().y;
        if pr.h - (margin + margin) < total {
            // Taller than the band: it stays, and scrolls with the chosen row.
            menu.set_num("om_y", y);
            menu.set_num("om_target", y);
            menu.set_num("om_moving", 1.0);
        } else if y < menu.num("om_min") {
            y = menu.num("om_min");
        } else if menu.num("om_max") < y + total {
            y -= y + total - menu.num("om_max");
        }
        option_place(menu, y);
    }
    menu.set_num("om_saved", menu.index() as f32);
    popup.set_num("opacity", 0.0);
    if let (Some(page), false) = (page.as_ref(), items.is_empty()) {
        rt.set_focus(page, Some(&items[option_clamp(menu, menu.index()) as usize]));
    }
}

pub fn option_close(rt: &dyn RuntimeHooks, vm: &mut Vm, menu: &W, cancel: bool) {
    play(rt, "cursor");
    if cancel {
        menu.set_int("index", option_clamp(menu, menu.num("om_saved") as i32));
    }
    menu.set_int("is_popuped", 0);
    menu.set_num("om_moving", 0.0);
    arrange_option_menu(menu);
    if let Some(page) = menu.page() {
        rt.set_focus(&page, Some(menu));
    }
    if !cancel {
        option_script(rt, vm, menu, "onValueChanged", vec![rt.context(), Value::Int(menu.index())]);
    }
    option_script(rt, vm, menu, "onPopupClosed", vec![rt.context()]);
}

/// Up or down in the open list (0x2C98F0): the index steps to the next sensitive row that way, stays when there is none; the
/// chosen row out of the band sets where the list scrolls to. True when the index moved.
pub fn option_move(menu: &LiveWidget, step: i32) -> bool {
    let before = menu.index();
    let mut moved = option_step(menu, step);
    if moved {
        let at = option_sensitive(menu, menu.index(), step > 0);
        if at >= 0 {
            menu.set_int("index", at);
        } else {
            menu.set_int("index", before);
            moved = false;
        }
    }
    let items = option_items(menu);
    let Some(list) = option_list(menu) else { return moved };
    if items.is_empty() {
        return moved;
    }
    let row = items[option_clamp(menu, menu.index()) as usize].screen_rect();
    let list_y = list.screen_rect().y;
    if row.y < menu.num("om_min") {
        menu.set_num("om_y", list_y);
        menu.set_num("om_target", list_y + (menu.num("om_min") - row.y));
    } else if menu.num("om_max") < row.y + row.h {
        menu.set_num("om_y", list_y);
        menu.set_num("om_target", list_y - ((row.y + row.h) - menu.num("om_max")));
    }
    moved
}

/// Each picture (0x2C9C90): the open popup fades in by 0.1, and a list taller than the band eases 0.4 of the way to where it
/// scrolls to.
pub fn step_option_menu(menu: &LiveWidget) {
    if !popup_open(menu) {
        return;
    }
    let Some(popup) = menu.child("popup") else { return };
    let a = popup.opacity();
    if a < 1.0 {
        popup.set_num("opacity", (a + 0.1).min(1.0));
    }
    if menu.num("om_moving") == 0.0 {
        return;
    }
    let y = menu.num("om_y") + (menu.num("om_target") - menu.num("om_y")) * 0.4;
    menu.set_num("om_y", y);
    option_place(menu, y);
}

// ---- the bars (GT4 Revisited docs/formats/menu.md "SliderBar, ScaleBar")
//
// A SliderBar (0x2DD820) holds a whole `index` in [min, max] (a counter whose end is max + 1, wrapping with the layout's `repeat`),
// a ScaleBar (0x236860) a number `value` in [min, max]. Both draw their `pinch` between display_min and display_max, sliding after
// the value; with a popup (SliderBar: the layout's `popup`; ScaleBar: a child named `popup`) accept opens the popup and only then
// do the keys along the bar change the value.

/// C's atoi.
fn atoi(s: &str) -> i32 {
    strtol(s) as i32
}

/// The defaults and the layout's properties, once.
pub(crate) fn bar_init(w: &LiveWidget) {
    if w.num("bar_ready") != 0.0 {
        return;
    }
    w.set_int("bar_ready", 1);
    if w.is("SliderBar") {
        let (mut lo, mut hi) = (0, 1);
        // `range` is written as two values or as a list of two digits (`range [2] {digit {1} digit {50}}`).
        {
            let d = w.data.borrow();
            if let Some(r) = d.find("range") {
                if r.values.len() >= 2 {
                    lo = atoi(&r.values[0]);
                    hi = atoi(&r.values[1]);
                } else if r.items.len() >= 2 && !r.items[0].values.is_empty() && !r.items[1].values.is_empty() {
                    lo = atoi(&r.items[0].values[0]);
                    hi = atoi(&r.items[1].values[0]);
                }
            }
        }
        if hi < lo {
            hi = lo;
        }
        w.set_int("min", lo);
        w.set_int("max", hi);
        w.set_int("display_min", lo);
        w.set_int("display_max", hi);
        if !w.has("step") {
            w.set_int("step", 1);
        }
        let index = (w.num("index") as i32).clamp(lo, hi);
        w.set_int("index", index);
        w.set_num("bar_shown", index as f32);
    } else {
        // `scale_direction` 0 is horizontal; `horizontal` as given; the default horizontal.
        if w.has("scale_direction") {
            w.set_int("horizontal", (w.num("scale_direction") == 0.0) as i32);
        } else if !w.has("horizontal") {
            w.set_int("horizontal", 1);
        }
        let (lo, hi) = (w.num_or("min", 0.0), w.num_or("max", 100.0));
        w.set_num("min", lo);
        w.set_num("max", hi);
        w.set_num("display_min", 0.0);
        w.set_num("display_max", 100.0);
        if !w.has("step") {
            w.set_num("step", 1.0);
        }
        let v = clamp(w.num_or("value", 0.0), lo, lo.max(hi));
        w.set_num("value", w.num_or("value", 0.0));
        w.set_num("current_value", v);
        w.set_num("repeat_start", v);
    }
    if let Some(popup) = w.child("popup") {
        popup.set_int("visible", 0);
    }
}

fn bar_popup_mode(w: &LiveWidget) -> bool {
    if w.is("SliderBar") { w.num("popup") != 0.0 } else { w.child("popup").is_some() }
}

/// SliderBar: move the counter by d (0x57CF10): wrap with `repeat`, else clamp. True when it changed.
pub(crate) fn slider_move(w: &LiveWidget, d: i32) -> bool {
    let (lo, hi, before) = (w.num("min") as i32, w.num("max") as i32, w.num("index") as i32);
    if hi < lo {
        return false;
    }
    let mut v = before + d;
    if w.num("repeat") != 0.0 {
        let n = hi - lo + 1;
        v = lo + ((v - lo) % n + n) % n;
    } else {
        v = v.clamp(lo, hi);
    }
    w.set_int("index", v);
    v != before
}

fn cursor_shown(rt: &dyn RuntimeHooks, on: bool) {
    if let Some(render) = rt.context().object_as::<Object>() {
        render.set("cursor_visible", Value::Int(on as i32));
    }
}

/// SliderBar: onValueChanged(context, index) at once, with `has_script` (0x2DF3A0).
fn slider_notify(rt: &dyn RuntimeHooks, vm: &mut Vm, w: &W, sound: bool) {
    if sound {
        play(rt, "param");
    }
    if w.num("has_script") != 0.0 {
        rt.call_now(vm, w, "onValueChanged", vec![rt.context(), Value::Int(w.index())]);
    }
}

/// ScaleBar: onValueChanged(context, bar) and onStepChanged(context, bar) queued (0x238978, 0x238A10).
fn scale_value_notify(rt: &dyn RuntimeHooks, w: &W) {
    if w.num("cancel") == 0.0 {
        play(rt, "param");
    }
    rt.queue_call(w, "onValueChanged", vec![rt.context(), widget_value(Some(w))]);
}

fn scale_step_notify(rt: &dyn RuntimeHooks, w: &W) {
    rt.queue_call(w, "onStepChanged", vec![rt.context(), widget_value(Some(w))]);
}

fn bar_open(rt: &dyn RuntimeHooks, w: &W) {
    play(rt, "cursor");
    w.set_int("is_popuped", 1);
    w.set_int("cancel", 0);
    cursor_shown(rt, false);
    w.set_num("bar_saved", if w.is("SliderBar") { w.index() as f32 } else { w.num_or("value", 0.0) });
    if let Some(popup) = w.child("popup") {
        popup.set_int("visible", 1);
    }
}

fn bar_close(rt: &dyn RuntimeHooks, vm: &mut Vm, w: &W, cancel: bool) {
    play(rt, "cursor");
    if w.is("SliderBar") {
        if cancel {
            w.set_int("index", w.num("bar_saved") as i32);
            slider_notify(rt, vm, w, false);
        }
    } else {
        w.set_int("cancel", cancel as i32);
        if cancel {
            let v = clamp(w.num_or("bar_saved", 0.0), w.num_or("min", 0.0), w.num_or("max", 100.0));
            w.set_num("value", v);
            w.set_num("current_value", v);
            w.set_num("repeat_start", v);
            scale_value_notify(rt, w);
            scale_step_notify(rt, w);
        }
    }
    w.set_int("is_popuped", 0);
    cursor_shown(rt, true);
    if let Some(popup) = w.child("popup") {
        popup.set_int("visible", 0);
    }
}

/// Where the pinch is: the popup while it is open, else the bar; along its width (or height).
fn place_pinch(w: &LiveWidget, shown: f32, dmin: f32, steps_over: f32) {
    let popup = w.child("popup");
    let pinch = match &popup {
        Some(p) => p.child("pinch"),
        None => w.child("pinch"),
    };
    let Some(pinch) = pinch else { return };
    let boxed: &LiveWidget = match &popup {
        Some(p) if popup_open(w) => p,
        _ => w,
    };
    let along_x = if w.is("SliderBar") { w.num("direction") == 0.0 } else { w.num("horizontal") != 0.0 };
    let (Some(b), Some(p)) = (boxed.rect(), pinch.rect()) else { return };
    let room = if along_x { b.w - p.w } else { b.h - p.h };
    if steps_over <= 0.0 {
        return;
    }
    let at = room / steps_over * (shown - dmin);
    pinch.set_num(if along_x { "x" } else { "y" }, at);
}

/// Each picture: the shown value slides after the value (SliderBar 0.4, ScaleBar 0.2) and the pinch is placed by it.
pub fn arrange_slider(w: &LiveWidget) {
    bar_init(w);
    if w.is("SliderBar") {
        let mut shown = w.num_or("bar_shown", w.index() as f32);
        shown += (w.index() as f32 - shown) * 0.4;
        w.set_num("bar_shown", shown);
        let (dmin, dmax) = (w.num_or("display_min", 0.0), w.num_or("display_max", 1.0));
        place_pinch(w, shown, dmin, dmax - dmin);
    } else {
        let mut shown = w.num_or("current_value", 0.0);
        shown += (w.num_or("value", 0.0) - shown) * 0.2;
        w.set_num("current_value", shown);
        let (dmin, dmax) = (w.num_or("display_min", 0.0), w.num_or("display_max", 100.0));
        place_pinch(w, shown, dmin, dmax - dmin);
    }
}

pub fn scale_focus_entered(rt: &dyn RuntimeHooks, w: &W) {
    if !w.is("ScaleBar") {
        return;
    }
    bar_init(w);
    let v = clamp(w.num_or("value", 0.0), w.num_or("min", 0.0), w.num_or("max", 100.0));
    w.set_num("current_value", v);
    w.set_num("repeat_start", v);
    scale_step_notify(rt, w);
}

/// The key's direction along the bar: -1, 0 or 1.
fn direction(along_x: bool, k: Key) -> i32 {
    if along_x {
        match k {
            Key::Left => -1,
            Key::Right => 1,
            _ => 0,
        }
    } else {
        match k {
            Key::Up => -1,
            Key::Down => 1,
            _ => 0,
        }
    }
}

/// A bar's keys (SliderBar 0x2DF848, ScaleBar 0x238D10): true when the bar dealt with the key.
pub fn bar_key(rt: &dyn RuntimeHooks, vm: &mut Vm, w: &W, k: Key) -> bool {
    bar_init(w);
    let (popup, open) = (bar_popup_mode(w), popup_open(w));
    let along_x = if w.is("SliderBar") { w.num("direction") == 0.0 } else { w.num("horizontal") != 0.0 };
    let dir = direction(along_x, k);
    if popup {
        if k == Key::Accept {
            if !open {
                bar_open(rt, w);
            } else {
                bar_close(rt, vm, w, false);
            }
            return true;
        }
        if k == Key::Cancel && open {
            bar_close(rt, vm, w, true);
            return true;
        }
    }
    if w.is("SliderBar") {
        if popup && !open {
            return false; // the value does not change; the key goes on
        }
        if dir != 0 && slider_move(w, dir * (w.num("step") as i32).max(1)) {
            slider_notify(rt, vm, w, true);
            return true;
        }
        return popup && open;
    }
    // ScaleBar (0x238D10): a press of a key along it starts a hold (repeat_start, 0x238FF0) and tells the step (0x238A10); then
    // the widget's own handling (its script's onKeyPress) has the key: the runtime calls scale_bar_key_after when that did not
    // take it.
    if dir != 0 && !rt.key_repeated() {
        w.set_num("repeat_start", clamp(w.num_or("value", 0.0), w.num_or("min", 0.0), w.num_or("max", 100.0)));
        scale_step_notify(rt, w);
    }
    false
}

/// The ScaleBar's key after its script (0x238D10 from 0x238E14): closed in popup mode, nothing; else the value moves a step
/// along the key (0x239098 / 0x239048) and the value and the step are told (0x238978, 0x238A10).
pub fn scale_bar_key_after(rt: &dyn RuntimeHooks, w: &W, k: Key) -> bool {
    let (popup, open) = (bar_popup_mode(w), popup_open(w));
    let along_x = w.num("horizontal") != 0.0;
    let dir = direction(along_x, k);
    if popup && !open {
        return false;
    }
    if dir != 0 {
        let before = w.num_or("value", 0.0);
        let v = clamp(before + dir as f32 * w.num_or("step", 1.0), w.num_or("min", 0.0), w.num_or("max", 100.0));
        w.set_num("value", v);
        if v != before {
            scale_value_notify(rt, w);
            scale_step_notify(rt, w);
            return true;
        }
    }
    popup && open
}

// ---- the list box (mListBox, 0x2AEA98 on; GT4 Revisited docs/formats/menu.md "ListBox")
//
// Its rows are items (setItemCount): a place and size each, eased toward the row's size (the focused one `magnify_ratio` larger),
// the list scrolled so the focused row sits at `alignment` of the box (0x2B2400), the rows in range made visible and told to the
// script (visible_callback), a countdown per row for update_callback, focus_callback(new, old) when the focus changed. A row
// without a widget of its own is drawn as the template.

fn lb_vertical(w: &LiveWidget) -> bool {
    w.num("direction") != 0.0
}

pub(crate) fn list_count(w: &LiveWidget) -> i32 {
    w.list.borrow().items.len() as i32
}

pub(crate) fn list_focus_index(w: &LiveWidget) -> i32 {
    if w.has("focus_index") { w.num("focus_index") as i32 } else { -1 }
}

/// The row's size along the list (0x2B1FE0) and across it.
fn lb_item_along(w: &LiveWidget) -> f32 {
    if lb_vertical(w) { w.item_h.get() } else { w.item_w.get() }
}

/// The box's own length along and across (0x2B1F90, 0x2B1FB8).
fn lb_box(w: &LiveWidget) -> crate::layout::Rect {
    w.rect().unwrap_or(crate::layout::Rect { x: 0.0, y: 0.0, w: 128.0, h: 128.0 })
}

fn lb_extent(w: &LiveWidget) -> f32 {
    if lb_vertical(w) { lb_box(w).h } else { lb_box(w).w }
}

fn lb_cross_extent(w: &LiveWidget) -> f32 {
    if lb_vertical(w) { lb_box(w).w } else { lb_box(w).h }
}

/// The focused row's size along the list (0x2B2340).
fn lb_chosen(w: &LiveWidget) -> f32 {
    lb_item_along(w) * w.num_or("magnify_ratio", 1.0)
}

fn lb_pitch(w: &LiveWidget) -> f32 {
    lb_item_along(w) + w.num("spacing")
}

/// Every row one pitch apart, the focused one magnified (0x2B2390).
fn lb_total(w: &LiveWidget) -> f32 {
    lb_pitch(w) * (list_count(w) - 1) as f32 + lb_chosen(w)
}

/// Where the list's start goes (0x2B2400): rows longer than the box put the focused row at `alignment` of it, held so neither end
/// leaves a gap; rows that fit start at 0.
fn lb_target(w: &LiveWidget) -> f32 {
    let focus = list_focus_index(w);
    if focus < 0 {
        return 0.0;
    }
    let (extent, total, align) = (lb_extent(w), lb_total(w), w.num_or("alignment", 0.5));
    if !(extent <= total) {
        return 0.0;
    }
    let mut at = extent * align - (lb_pitch(w) * focus as f32 + lb_chosen(w) * align);
    if 0.0 < at {
        at = 0.0;
    }
    if at + total < extent {
        at = extent - total;
    }
    at
}

/// The focus set (0x2B3AF8): the old row loses its active flag, the index is kept in the rows, the new row is active with
/// `focus_active`.
pub(crate) fn lb_set_focus(w: &LiveWidget, mut i: i32) {
    let (n, before) = (list_count(w), list_focus_index(w));
    let active = w.num_or("focus_active", 1.0) != 0.0;
    if before >= 0 && before < n {
        w.list.borrow_mut().items[before as usize].active = false;
    }
    if i < 0 {
        if n > 0 {
            i = 0;
        }
    } else if i >= n {
        i = n - 1;
    }
    w.set_int("focus_index", i);
    if i >= 0 && i < n {
        w.list.borrow_mut().items[i as usize].active = active;
    }
}

/// `step` rows on (0x2B3BC0) or back (0x2B3C88): insensitive rows are passed without counting, the ends wrap with `repeat`, else
/// the move does not happen; true when the focus moved.
pub fn lb_step(w: &LiveWidget, mut step: i32, forward: bool) -> bool {
    let (n, focus) = (list_count(w), list_focus_index(w));
    if focus < 0 || step <= 0 {
        return false;
    }
    let mut at = focus;
    while step > 0 {
        at += if forward { 1 } else { -1 };
        if at >= n || at < 0 {
            at = if w.num("repeat") != 0.0 { if at < 0 { n - 1 } else { 0 } } else { -1 };
        }
        if at < 0 {
            break;
        }
        if !w.list.borrow().items[at as usize].insensitive {
            step -= 1;
        }
        if at == focus {
            at = -1;
            break;
        }
    }
    if at < 0 {
        return false;
    }
    lb_set_focus(w, at);
    true
}

/// The row's widget, made from the template when asked with `make` (0x2B4DA0).
pub fn lb_widget(w: &W, i: i32, make: bool) -> Option<W> {
    if i < 0 || i >= list_count(w) {
        return None;
    }
    let (have, template) = {
        let l = w.list.borrow();
        (l.items[i as usize].widget.clone(), l.template.clone())
    };
    if have.is_none()
        && make
        && let Some(t) = template
    {
        let c = t.copy();
        c.set_parent(w);
        *c.runtime.borrow_mut() = w.runtime.borrow().clone();
        w.list.borrow_mut().items[i as usize].widget = Some(c);
    }
    w.list.borrow().items[i as usize].widget.clone()
}

/// What draws the row: its widget, else a copy of the template kept for it.
fn lb_drawn(w: &W, i: usize) -> Option<W> {
    let (widget, drawn, template) = {
        let l = w.list.borrow();
        (l.items[i].widget.clone(), l.items[i].drawn.clone(), l.template.clone())
    };
    if widget.is_some() {
        return widget;
    }
    if drawn.is_none()
        && let Some(t) = template
    {
        let c = t.copy();
        c.set_parent(w);
        *c.runtime.borrow_mut() = w.runtime.borrow().clone();
        w.list.borrow_mut().items[i].drawn = Some(c);
    }
    w.list.borrow().items[i].drawn.clone()
}

fn list_callback(list: &LiveWidget, name: &str) -> Value {
    let cell = list.extras.borrow().get(name).cloned();
    match cell.as_ref().and_then(|c| c.as_any().downcast_ref::<crate::vm::Variable>()) {
        Some(v) => v.get_value(),
        None => Value::Nil,
    }
}

fn lb_ease(now: f32, to: f32, ratio: f32) -> f32 {
    if now == to {
        return now;
    }
    let d = (to - now) * ratio;
    if !(-0.1 <= d) {
        return now + d;
    }
    if d <= 0.1 { to } else { now + d }
}

/// One picture (mListBox slot 70, 0x2B29C0) and its drawing (slot 93, 0x2B3848 / 0x2B3670).
pub fn arrange_list(rt: &dyn RuntimeHooks, list: &W) {
    {
        let mut l = list.list.borrow_mut();
        if l.redraw {
            let n = l.items.len() as i32;
            let mut i = l.first;
            while i <= l.last && i < n {
                if i >= 0 {
                    l.items[i as usize].visible = false;
                }
                i += 1;
            }
            l.first = 0;
            l.last = -1;
            l.redraw = false;
        }
    }
    list.children.borrow_mut().clear();
    let (focus, n) = (list_focus_index(list), list_count(list));
    if focus < 0 || n <= 0 {
        return;
    }
    let (pitch, extent, total, target) = (lb_pitch(list), lb_extent(list), lb_total(list), lb_target(list));
    // The scroll eases toward where the focus puts it (a jump of more than the box comes in from a box away).
    {
        let at = list.scroll.get();
        let d = at - target;
        if target == at {
        } else if extent < d {
            list.scroll.set(target + extent);
        } else if d < -extent {
            list.scroll.set(target - extent);
        } else {
            list.scroll.set(lb_ease(at, target, list.num_or("interpolate_ratio", 0.2)));
        }
    }
    list.scroll_target.set(target);
    {
        let mut l = list.list.borrow_mut();
        l.was_first = l.first;
        l.was_last = l.last;
    }
    // The rows in range: all when they fit, else those within the box on each side of the focused row (and of where the scroll
    // still is).
    let (mut first, mut last) = (0, n - 1);
    if !(total < extent) {
        let (align, chosen) = (list.num_or("alignment", 0.5), lb_chosen(list));
        let mut before = (extent - chosen) * align;
        let mut after = (extent - chosen) * (1.0 - align);
        let scroll = list.scroll.get();
        if target < scroll {
            before += scroll - target;
        }
        if scroll < target {
            after += target - scroll;
        }
        let rows = |px: f32| {
            let q = px / pitch;
            let whole = q as i32;
            whole + if q - whole as f32 > 0.0 { 1 } else { 0 }
        };
        first = focus - rows(before);
        last = focus + rows(after);
        let mut shift = if first < 0 { -first } else { 0 };
        if !(last < n) {
            shift = n - last - 1;
        }
        first += shift;
        last += shift;
        if first < 0 {
            first = 0;
        }
        if !(last < n) {
            last = n - 1;
        }
    }
    {
        let mut l = list.list.borrow_mut();
        l.first = first;
        l.last = last;
    }
    // Places: the rows along from the scroll (moved by `h_justify` of the room when they fit), across at `v_justify` of the room;
    // each row's size eases toward its own.
    let vertical = lb_vertical(list);
    let (magnify, ratio) = (list.num_or("magnify_ratio", 1.0), list.num_or("interpolate_ratio", 0.2));
    let (hj, vj, spacing) = (list.num_or("h_justify", 0.0), list.num_or("v_justify", 0.0), list.num("spacing"));
    let mut along = list.scroll.get() + first as f32 * pitch;
    if total < extent {
        along += (extent - total) * hj;
    }
    let cross_extent = lb_cross_extent(list);
    {
        let mut l = list.list.borrow_mut();
        for i in first..=last {
            let item = &mut l.items[i as usize];
            let (mut tw, mut th) = (list.item_w.get(), list.item_h.get());
            if i == focus {
                tw *= magnify;
                th *= magnify;
            }
            let (mut cw, mut ch) = (item.w, item.h);
            if cw <= 0.0 {
                cw = list.item_w.get();
            }
            if ch <= 0.0 {
                ch = list.item_h.get();
            }
            item.w = lb_ease(cw, tw, ratio);
            item.h = lb_ease(ch, th, ratio);
            let cross = (cross_extent - if vertical { item.w } else { item.h }) * vj;
            item.x = if vertical { cross } else { along };
            item.y = if vertical { along } else { cross };
            along += (if vertical { item.h } else { item.w }) + spacing;
            item.active = false;
        }
        l.items[focus as usize].active = list.num_or("focus_active", 1.0) != 0.0;
    }
    // Rows that came into range or left it are told to visible_callback(context, [indexes]).
    let (mut changed, mut updates) = (Vec::new(), Vec::new());
    {
        let mut l = list.list.borrow_mut();
        let mut i = l.was_first.max(0);
        while i <= l.was_last && i < n {
            if (i < first || i > last) && l.items[i as usize].visible {
                l.items[i as usize].visible = false;
                l.items[i as usize].update = 0;
                changed.push(Value::Int(i));
            }
            i += 1;
        }
        for i in first..=last {
            if !l.items[i as usize].visible {
                l.items[i as usize].visible = true;
                l.items[i as usize].update = 0;
                changed.push(Value::Int(i));
            }
        }
        // A row's update countdown (setItemUpdate): reaching 0 tells update_callback.
        for i in first..=last {
            let u = &mut l.items[i as usize].update;
            if *u > 0 {
                *u -= 1;
                if *u == 0 {
                    updates.push(Value::Int(i));
                }
            }
        }
    }
    let queue = |name: &str, args: Vec<Value>| {
        let f = list_callback(list, name);
        if f.heap().is_some_and(|h| h.callable()) {
            rt.queue_function(f, args, format!("{}::{name}", list.module.path()));
        }
    };
    if !changed.is_empty() {
        queue("visible_callback", vec![rt.context(), Value::array(changed)]);
    }
    let told = list.list.borrow().told;
    if focus != told {
        list.list.borrow_mut().told = focus;
        queue("focus_callback", vec![rt.context(), Value::Int(focus), Value::Int(told)]);
    }
    if !updates.is_empty() {
        queue("update_callback", vec![rt.context(), Value::array(updates)]);
    }
    // The rows drawn: each in range at its item's place, shown as its item says.
    let has_focus = list.page().is_some_and(|p| p.focus.borrow().focus.upgrade().is_some_and(|f| Rc::ptr_eq(&f, list)));
    for i in first..=last {
        let Some(row) = lb_drawn(list, i as usize) else { continue };
        let (x, y, w, h, visible, active, insensitive) = {
            let l = list.list.borrow();
            let it = &l.items[i as usize];
            (it.x, it.y, it.w, it.h, it.visible, it.active, it.insensitive)
        };
        row.set_num("x", x);
        row.set_num("y", y);
        row.set_num("w", w);
        row.set_num("h", h);
        row.set_int("visible", visible as i32);
        row.set_state(ACTIVE, active);
        row.set_state(INSENSITIVE, insensitive);
        // The cursor points at the chosen row while the list has the focus (prelight); the focused widget is the list itself, so
        // no row has the focus bit (0x2B3518 -> 0x263A68).
        row.state.set((row.state.get() & !(FOCUS | PRELIGHT)) | if i == focus && has_focus { PRELIGHT } else { 0 });
        list.children.borrow_mut().push(row);
    }
}

/// The row the cursor points at while the list has the focus (0x2B3670 -> 0x230B68).
pub fn list_cursor_row(list: &LiveWidget) -> Option<W> {
    let focus = list_focus_index(list);
    if focus < 0 || focus >= list_count(list) {
        return None;
    }
    let l = list.list.borrow();
    let item = &l.items[focus as usize];
    item.widget.clone().or_else(|| item.drawn.clone())
}

/// The pointer's moves, as the keys make them: a list box's focus on row `i` (0x2B3AF8), an open option menu's index on row `i`
/// with the focus on it (0x2C98F0, the list scrolled when the row is out of the band).
pub fn list_set_focus(list: &LiveWidget, i: i32) {
    lb_set_focus(list, i);
}

pub fn option_point(rt: &dyn RuntimeHooks, menu: &W, i: i32) -> bool {
    let items = option_items(menu);
    if !popup_open(menu) || i < 0 || i >= items.len() as i32 || items[i as usize].insensitive() {
        return false;
    }
    if i == menu.index() {
        return false;
    }
    menu.set_int("index", i);
    option_move(menu, 0);
    play(rt, "cursor");
    if let Some(page) = menu.page() {
        rt.set_focus(&page, Some(&items[i as usize]));
    }
    true
}

// ---- the scroll window: its content moved so the focused widget shows

/// The widget whose children scroll: clip::space in the layouts, else none.
pub(crate) fn scroll_content(window: &LiveWidget) -> Option<W> {
    window.child("clip")?.child("space")
}

/// Where a scroll window (MScrollWindow) wants its `space` so `inside` shows (the program's 0x2D3430): the widget in the middle of
/// the `clip`, the space kept against the clip's edges; 0 along a direction the space does not exceed the clip in. None when the
/// widget is not inside the space.
pub fn scroll_window_target(window: &LiveWidget, inside: &W) -> Option<(f32, f32)> {
    let space = scroll_content(window)?;
    let clip = window.child("clip")?;
    let (mut wx, mut wy) = (0.0f32, 0.0f32);
    let mut p = Some(inside.clone());
    while let Some(x) = p.clone() {
        if Rc::ptr_eq(&x, &space) {
            break;
        }
        if let Some(g) = x.rect() {
            wx += g.x;
            wy += g.y;
        }
        p = x.parent_widget();
    }
    if p.is_none() || Rc::ptr_eq(inside, &space) {
        return None;
    }
    let (own, view, whole) = (inside.rect(), clip.rect()?, space.rect()?);
    let (ww, wh) = own.map_or((0.0, 0.0), |o| (o.w, o.h));
    let along = |view_size: f32, whole_size: f32, at: f32, size: f32| {
        if !(view_size < whole_size) {
            return 0.0;
        }
        clamp((view_size - size) * 0.5 - at, view_size - whole_size, 0.0)
    };
    Some((along(view.w, whole.w, wx, ww), along(view.h, whole.h, wy, wh)))
}

/// A focus entry gives the page's tip the focused widget's tool tip, or no text when it has none (0x235CF8, before the widget's
/// onFocusEnter): a text a script put there earlier (the event hall's event descriptions in the shared Common::ToolTip) does not
/// stay. A removed tip is not the page's and keeps its text; so does a tip whose `lock` a script set (+0x108, read by both of the
/// tip's setters 0x249B70 and 0x249EE8: the garage's car description).
fn reset_page_tooltips(w: &LiveWidget) {
    if w.is("ToolTipFace")
        && w.num("detached") == 0.0
        && w.num("lock") == 0.0
        && !w.data.borrow().text("value", "").is_empty()
    {
        w.set_property("value", &Value::string(""));
    }
    let kids: Vec<W> = w.children.borrow().clone();
    for c in &kids {
        reset_page_tooltips(c);
    }
}

pub fn widget_focus_entered(rt: &dyn RuntimeHooks, w: &W) {
    if let Some(page) = w.page() {
        reset_page_tooltips(&page);
    }
    scale_focus_entered(rt, w);
}

// ---- the select box

/// A select box (MSelectBox, MSelectBar): its rows one after the other along its direction, all the size of the first, the chosen
/// one `magnify_ratio` larger and `active`. The row chosen is kept in the middle of the box while the rows are longer than the box
/// (0.3 of a row may show past either end when `alignment` is 0); fewer rows are centered (alignment 0), start a `spacing` in (1)
/// or at the start. The rows slide: each frame 0.2 of what is left, and a jump of more than a row (the list wrapping around)
/// starts a row away on the far side. Read from the program: 0x2DA2B0 (where the chosen row puts the list), 0x2DA5D0 (sizes and the
/// active row), 0x2DA6F0 (the slide), 0x2DAA10 (the rows' places).
pub fn select_box_layout(boxed: &LiveWidget, warp: bool) {
    let rows = rows_of(boxed);
    let Some(g) = boxed.rect() else { return };
    if rows.is_empty() {
        return;
    }
    let vertical = boxed.num("direction") != 0.0;
    let magnify = boxed.num_or("magnify_ratio", 1.0);
    let (spacing, border) = (boxed.num("spacing"), boxed.num("border_width"));
    let alignment = boxed.num("alignment") as i32;
    let count = rows.len() as i32;
    let index = boxed.index().clamp(0, count - 1);
    let item = if vertical { boxed.item_h.get() } else { boxed.item_w.get() };
    let extent = if vertical { g.h } else { g.w };
    let (pitch, chosen) = (item + spacing, item * magnify);
    let total = pitch * (count - 1) as f32 + chosen;

    let target = if total < extent {
        if alignment == 0 {
            (extent - total) * 0.5
        } else if alignment == 1 {
            spacing
        } else {
            0.0
        }
    } else {
        let margin = item * if alignment == 0 { 0.3 } else { 0.0 };
        let mut t = extent * 0.5 - (pitch * index as f32 + chosen * 0.5);
        t = if margin < t { margin } else { t }; // std::min(target, margin)
        t = if t < extent - margin - total { extent - margin - total } else { t }; // std::max(target, ...)
        t
    };
    if warp {
        boxed.scroll.set(target);
    } else {
        let d = (target - boxed.scroll.get()) * 0.2;
        if (-0.1..=0.1).contains(&d) {
            boxed.scroll.set(target);
        } else if d < -boxed.item_h.get() {
            boxed.scroll.set(target - boxed.item_h.get());
        } else if d > boxed.item_h.get() {
            boxed.scroll.set(target + boxed.item_h.get());
        } else {
            boxed.scroll.set(boxed.scroll.get() + d);
        }
    }
    boxed.scroll_target.set(target);
    let mut at = boxed.scroll.get();
    for (i, row) in rows.iter().enumerate() {
        let scale = if i as i32 == index { magnify } else { 1.0 };
        row.set_num("w", boxed.item_w.get() * scale);
        row.set_num("h", boxed.item_h.get() * scale);
        row.set_state(ACTIVE, i as i32 == index);
        if vertical {
            row.set_num("x", border);
            row.set_num("y", at);
            at += spacing + boxed.item_h.get() * scale;
        } else {
            row.set_num("x", at);
            row.set_num("y", g.h - boxed.item_h.get() * scale - border);
            at += spacing + boxed.item_w.get() * scale;
        }
    }
}

/// Whether a select box's rows go on past the end of the box / before its start: what lights the arrows of the scroll box around
/// it (the program's 0x2DBB80, 0x2DBC58).
pub fn select_box_more(boxed: &LiveWidget, forward: bool) -> bool {
    let rows = rows_of(boxed);
    let Some(g) = boxed.rect() else { return false };
    if rows.is_empty() {
        return false;
    }
    let vertical = boxed.num("direction") != 0.0;
    let magnify = boxed.num_or("magnify_ratio", 1.0);
    let item = if vertical { boxed.item_h.get() } else { boxed.item_w.get() };
    let extent = if vertical { g.h } else { g.w };
    let total = (item + boxed.num("spacing")) * (rows.len() - 1) as f32 + item * magnify;
    if forward { extent < boxed.scroll.get() + total } else { boxed.scroll.get() < 0.0 }
}

// ---- the focus

/// The widgets of a page that can take the focus now.
pub fn collect_focusable(w: &W, out: &mut Vec<W>) {
    if !w.visible() || w.insensitive() {
        return;
    }
    if is_select_box(w) {
        // The box's chosen row is what has the focus.
        let rows = rows_of(w);
        if !rows.is_empty() {
            out.push(rows[w.index().clamp(0, rows.len() as i32 - 1) as usize].clone());
        }
        return;
    }
    if w.is("ListBox") {
        // The list itself has the focus; its rows are its look.
        if w.can_focus() && list_count(w) > 0 {
            out.push(w.clone());
        }
        return;
    }
    if w.is("OptionMenu") || w.is("SliderBar") || w.is("ScaleBar") {
        if w.is("OptionMenu") && popup_open(w) {
            for item in option_items(w) {
                if !item.insensitive() {
                    out.push(item);
                }
            }
        } else if w.can_focus() {
            out.push(w.clone());
        }
        return;
    }
    if w.can_focus() {
        out.push(w.clone());
    }
    let kids: Vec<W> = w.children.borrow().clone();
    for c in &kids {
        collect_focusable(c, out);
    }
}

/// The visible flag and the layout's visible condition against the widget's state (0x265DC8).
pub fn condition_holds(w: &LiveWidget) -> bool {
    if !w.visible() {
        return false;
    }
    let up = w.parent_widget();
    let state = match (&up, w.is_face()) {
        (Some(u), true) => u.state.get(),
        _ => w.state.get(),
    };
    state_shows(state, w.num("visible_condition") as i32, w.num("visible_compare") as i32)
}

/// A navigate region of the layout: corners x0 y0 x1 y1 from the widget's top left (0x262668, 0x2626A0; kept as fractions of the
/// widget's size, 0x268478); none: the widget's rectangle.
fn navigate_region(w: &LiveWidget, r: Rect, name: &str) -> Rect {
    let d = w.data.borrow();
    let mut p = d.find(name).filter(|p| p.values.len() >= 4);
    if p.is_none() && name == "navigate_target" {
        p = d.find("navigate_box");
    }
    let Some(p) = p.filter(|p| p.values.len() >= 4) else { return r };
    let v: Vec<f32> = p.values[..4].iter().map(|s| crate::layout::strtof(s)).collect();
    // As fractions of the size the layout gives, then on the size now.
    let g = d.rect("geometry");
    let lw = g.filter(|g| g.w > 0.0).map_or(r.w, |g| g.w);
    let lh = g.filter(|g| g.h > 0.0).map_or(r.h, |g| g.h);
    let fx0 = if lw > 0.0 { v[0] / lw } else { 0.0 };
    let fx1 = if lw > 0.0 { v[2] / lw } else { 1.0 };
    let fy0 = if lh > 0.0 { v[1] / lh } else { 0.0 };
    let fy1 = if lh > 0.0 { v[3] / lh } else { 1.0 };
    Rect { x: r.x + fx0 * r.w, y: r.y + fy0 * r.h, w: (fx1 - fx0) * r.w, h: (fy1 - fy0) * r.h }
}

fn cut(r: Rect, c: Rect) -> Rect {
    // std::max and std::min on floats
    let fmax = |a: f32, b: f32| if a < b { b } else { a };
    let fmin = |a: f32, b: f32| if b < a { b } else { a };
    let (x0, y0) = (fmax(r.x, c.x), fmax(r.y, c.y));
    let (x1, y1) = (fmin(r.x + r.w, c.x + c.w), fmin(r.y + r.h, c.y + c.h));
    if x1 <= x0 || y1 <= y0 {
        return Rect { x: clamp(r.x, c.x, c.x + c.w), y: clamp(r.y, c.y, c.y + c.h), w: 0.0, h: 0.0 };
    }
    Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

/// The widget whose `space` is the scroll window's: the program marks a ScrollWindow's clip::space (0x2D2F88).
fn is_navigate_space(w: &LiveWidget) -> bool {
    let clip = w.parent_widget();
    let window = clip.as_ref().and_then(|c| c.parent_widget());
    w.name() == "space" && clip.is_some_and(|c| c.name() == "clip") && window.is_some_and(|x| x.is("ScrollWindow"))
}

/// The focus search's candidates (the program's collector, 0x26F9E0): each with its rectangle, its navigate source and target on
/// the screen, and its group (1 inside the scroll window's space the focus is in).
pub struct FocusCandidate {
    pub widget: W,
    pub group: i32,
    pub rect: Rect,
    pub source: Rect,
    pub target: Rect,
}

struct Collector {
    clipped: bool,
    /// The navigate space the focus is in.
    space: Option<W>,
    clips: Vec<Rect>,
    group: i32,
    out: Vec<FocusCandidate>,
}

impl Collector {
    fn add(&mut self, w: &W) {
        let rect = w.screen_rect();
        let mut c = FocusCandidate {
            widget: w.clone(),
            group: self.group,
            rect,
            source: navigate_region(w, rect, "navigate_source"),
            target: navigate_region(w, rect, "navigate_target"),
        };
        if let (true, Some(top)) = (self.clipped, self.clips.last().copied())
            && top.w > 0.0
            && top.h > 0.0
        {
            c.rect = cut(c.rect, top);
            c.source = cut(c.source, top);
            c.target = cut(c.target, top);
            if c.rect.w <= 0.0 || c.rect.h <= 0.0 {
                return;
            }
        }
        self.out.push(c);
    }

    fn visit(&mut self, w: &W) {
        if !condition_holds(w) || w.insensitive() {
            return;
        }
        // The classes whose focus is their own (a select box's chosen row, a list box, an option menu's open list).
        if is_select_box(w) {
            let rows = rows_of(w);
            if !rows.is_empty() {
                self.add(&rows[w.index().clamp(0, rows.len() as i32 - 1) as usize]);
            }
            return;
        }
        if w.is("ListBox") {
            // nothing inside a list box is a candidate (0x5E8398)
            if w.can_focus() && list_count(w) > 0 {
                self.add(w);
            }
            return;
        }
        if w.is("OptionMenu") && popup_open(w) {
            for item in option_items(w) {
                if !item.insensitive() {
                    self.add(&item);
                }
            }
            return;
        }
        // A focusable widget is a candidate and hides what is inside it.
        if w.can_focus() {
            self.add(w);
            return;
        }
        let kids: Vec<W> = w.children.borrow().clone();
        if !w.is_composite() || kids.is_empty() {
            return;
        }
        let pushed_space = self.clipped && self.space.as_ref().is_some_and(|s| Rc::ptr_eq(s, w));
        if pushed_space {
            self.clips.push(w.screen_rect());
            self.group += 1;
        }
        let pushed_clip = self.clipped && w.num("clip") != 0.0;
        if pushed_clip {
            let r = match self.clips.last() {
                None => w.screen_rect(),
                Some(&top) => cut(w.screen_rect(), top),
            };
            self.clips.push(r);
        }
        for c in &kids {
            self.visit(c);
        }
        if pushed_clip {
            self.clips.pop();
        }
        if pushed_space {
            self.clips.pop();
            self.group -= 1;
        }
    }
}

pub fn focus_candidates(page: &W, clipped: bool) -> Vec<FocusCandidate> {
    let mut c = Collector { clipped, space: None, clips: Vec::new(), group: 0, out: Vec::new() };
    let mut w = page.focus.borrow().focus.upgrade();
    while let Some(x) = w {
        if Rc::ptr_eq(&x, page) {
            break;
        }
        if is_navigate_space(&x) {
            c.space = Some(x);
            break;
        }
        w = x.parent_widget();
    }
    let kids: Vec<W> = page.children.borrow().clone();
    for child in &kids {
        c.visit(child);
    }
    c.out
}

/// A stable sort by "x before y" (a merge sort that asks only `less`, as std::stable_sort does of a comparison that is not always
/// a strict weak order).
fn stable_sort_by<T: Clone>(v: Vec<T>, less: &dyn Fn(&T, &T) -> bool) -> Vec<T> {
    if v.len() <= 1 {
        return v;
    }
    let mut left = v;
    let right = left.split_off(left.len() / 2);
    let (left, right) = (stable_sort_by(left, less), stable_sort_by(right, less));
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

impl Clone for FocusCandidate {
    fn clone(&self) -> Self {
        FocusCandidate {
            widget: self.widget.clone(),
            group: self.group,
            rect: self.rect,
            source: self.source,
            target: self.target,
        }
    }
}

/// The first focus of a page that has none (0x234D60 runs the "next" search, 0x26EEF8): the candidates in order of their parents'
/// places (y, then x), then their own places, then the order they were made in.
pub fn first_focus(page: &W) -> Option<W> {
    let all = focus_candidates(page, false);
    if all.is_empty() {
        return None;
    }
    let less = |a: &FocusCandidate, b: &FocusCandidate| {
        let (pa, pb) = (a.widget.parent_widget(), b.widget.parent_widget());
        if let (Some(pa), Some(pb)) = (&pa, &pb)
            && !Rc::ptr_eq(pa, pb)
        {
            let (ra, rb) = (pa.screen_rect(), pb.screen_rect());
            if ra.y != rb.y {
                return ra.y < rb.y;
            }
            if ra.x != rb.x {
                return ra.x < rb.x;
            }
            let (wa, wb) = (a.widget.screen_rect(), b.widget.screen_rect());
            if wa.y != wb.y {
                return wa.y < wb.y;
            }
            return wa.x < wb.x;
        }
        false
    };
    stable_sort_by(all, &less).into_iter().next().map(|c| c.widget)
}

pub fn widget_children_changed(rt: &dyn RuntimeHooks, w: &LiveWidget) {
    let Some(page) = w.page() else { return };
    // A focus on a widget that is gone is dropped.
    let at = page.focus.borrow().focus.upgrade();
    if let Some(at) = at {
        let mut inside = false;
        let mut p = Some(at);
        while let Some(x) = p {
            inside = inside || Rc::ptr_eq(&x, &page);
            p = x.parent_widget();
        }
        if !inside {
            rt.set_focus(&page, None);
        }
    }
}

// ---- setting an index, and the keys

/// `widget.index = i`; `notify`: the script's onValueChanged is called.
/// `vm`: the interpreter the script's onValueChanged is called in when `notify` (none: the script is not told).
pub fn widget_set_index(rt: &dyn RuntimeHooks, vm: Option<&mut Vm>, w: &W, mut index: i32, notify: bool) {
    if is_select_box(w) {
        let rows = rows_of(w);
        let n = rows.len() as i32;
        // Without rows a move (a key, incIndex, decIndex, moveIndex) is at both ends and the index stays: a course of one
        // direction keeps "name0". A script's own setting is kept for the rows it adds.
        if n == 0 {
            if !notify {
                w.set_int("index", index);
            }
            return;
        }
        index = if w.num("repeat") != 0.0 { ((index % n) + n) % n } else { index.clamp(0, n - 1) };
        let before = w.index();
        w.set_int("index", index);
        // A script's own setting puts the rows in place at once; a key's slides them.
        select_box_layout(w, !notify);
        if let Some(page) = w.page() {
            let at = page.focus.borrow().focus.upgrade();
            if let Some(at) = at {
                let in_w = at.parent_widget().is_some_and(|p| Rc::ptr_eq(&p, w));
                if in_w && !Rc::ptr_eq(&at, &rows[index as usize]) {
                    rt.set_focus(&page, Some(&rows[index as usize]));
                }
            }
        }
        if notify && index != before {
            // The page's sound for a move, then the script (0x2DAB50).
            if let Some(page) = w.page() {
                rt.navigate_sound(&page);
            }
            if let Some(vm) = vm {
                rt.call_now(vm, w, "onValueChanged", vec![rt.context(), Value::Int(index)]);
            }
        }
        return;
    }
    if w.is("OptionMenu") {
        // setIndex (0x2C9898): the first sensitive row at or after the index (none: as it was); the script hears nothing
        // (onValueChanged comes from the open list's accept).
        let at = option_sensitive(w, index, true);
        if at >= 0 {
            w.set_int("index", option_clamp(w, at));
        }
        arrange_option_menu(w);
        return;
    }
    if w.is("SliderBar") || w.is("ScaleBar") {
        // `index = n` (0x2DDAE8, 0x236D10): the value clamped, no event, the pinch slides there.
        bar_init(w);
        if w.is("SliderBar") {
            let (lo, hi) = (w.num("min") as i32, w.num("max") as i32);
            w.set_int(
                "index",
                if index < lo {
                    lo
                } else if hi < index {
                    hi
                } else {
                    index
                },
            );
        } else {
            w.set_num("value", clamp(index as f32, w.num_or("min", 0.0), w.num_or("max", 100.0)));
        }
        return;
    }
    w.set_int("index", index);
}

/// A list box's key, after its script's onKeyPress (mListBox slot 72, 0x2B3918): back or on along its direction by `step_min` rows
/// (`step_max` once a held key has gone 10 rows); moved, the page's navigate sound plays and the key is the list's; at an end it
/// goes on.
pub fn list_key_after(rt: &dyn RuntimeHooks, w: &W, k: Key) -> bool {
    let vertical = lb_vertical(w);
    let back = if vertical { k == Key::Up } else { k == Key::Left };
    let on = if vertical { k == Key::Down } else { k == Key::Right };
    if !back && !on {
        return false;
    }
    if !lb_step(w, (w.num_or("step_min", 1.0) as i32).max(0), on) {
        return false;
    }
    if let Some(page) = w.page() {
        rt.navigate_sound(&page);
    }
    true
}

/// The key a ScaleBar or a ListBox has after its script did not take it.
pub fn class_key_after(rt: &dyn RuntimeHooks, w: &W, k: Key) -> bool {
    if w.is("ListBox") { list_key_after(rt, w, k) } else { scale_bar_key_after(rt, w, k) }
}

/// A key the focused widget's class deals with itself (a select box's index, an option menu's list, a slider). True when it did.
pub fn widget_key(rt: &dyn RuntimeHooks, vm: &mut Vm, w: &W, k: Key) -> bool {
    // A select box moves its index with the keys along it (the program's 0x2DAD18): moved, the key is dealt with; at an end the
    // script hears onValueDisabled and the key goes on.
    if is_select_box(w) {
        let across = w.num("direction") == 0.0;
        let step = direction(across, k);
        if step == 0 {
            return false;
        }
        let before = w.index();
        widget_set_index(rt, Some(&mut *vm), w, before + step, true);
        if w.index() != before {
            return true;
        }
        rt.call_now(vm, w, "onValueDisabled", vec![rt.context(), Value::Int(before)]);
        return false;
    }
    if w.is("OptionMenu") {
        // Closed, accept opens the list (the menu's activate, 0x2C9568); open, the menu has every key (0x2C95E8): up and down move
        // in the list, accept keeps, cancel puts back.
        if !popup_open(w) {
            if k != Key::Accept || w.insensitive() || option_list(w).is_none() {
                return false;
            }
            option_open(rt, vm, w);
            return true;
        }
        if k == Key::Up || k == Key::Down {
            if option_move(w, if k == Key::Up { -1 } else { 1 }) {
                play(rt, "cursor");
                let items = option_items(w);
                if let (Some(page), false) = (w.page(), items.is_empty()) {
                    rt.set_focus(&page, Some(&items[option_clamp(w, w.index()) as usize]));
                }
            }
            return true;
        }
        if k == Key::Accept || k == Key::Cancel {
            option_close(rt, vm, w, k == Key::Cancel);
        }
        return true;
    }
    if w.is("SliderBar") || w.is("ScaleBar") {
        return bar_key(rt, vm, w, k);
    }
    if w.is("LoggerFace") {
        return rt.logger_face_key(w, k);
    }
    false
}

/// A color chip's words (0x1588C8, 0x158B78): kept as four numbers; words with no colour present (bit 24 of each) leave the chip
/// as it was.
pub fn set_chip_words(w: &LiveWidget, words: &Value) {
    let Some(list) = words.items() else { return };
    let list = list.borrow();
    let any = list.iter().take(4).any(|v| matches!(v, Value::Int(i) if (*i as u32) & 0x100_0000 != 0));
    if !any {
        return;
    }
    for i in 0..4 {
        let v = match list.get(i) {
            Some(Value::Int(x)) => *x,
            _ => 0,
        };
        w.set_int(&format!("chip_{i}"), v);
    }
}

// ---- scroll boxes, scroll windows

/// How a scrolling list stands in its box, as fractions of its whole length: where the shown part starts (mScrollable's slot 104:
/// 0x2DB9E8 a select box's, 0x2B45E0 a list box's) and how long it is (slot 105: 0x2DBAD0, 0x2B4668).
fn scroll_fractions(list: &LiveWidget) -> Option<(f32, f32)> {
    let (extent, total);
    if is_select_box(list) {
        let rows = rows_of(list);
        let g = list.rect()?;
        if rows.is_empty() {
            return None;
        }
        let vertical = list.num("direction") != 0.0;
        let magnify = list.num_or("magnify_ratio", 1.0);
        let item = if vertical { list.item_h.get() } else { list.item_w.get() };
        extent = if vertical { g.h } else { g.w };
        total = (item + list.num("spacing")) * (rows.len() - 1) as f32 + item * magnify;
    } else if list.is("ListBox") {
        if list.list.borrow().items.is_empty() {
            return None;
        }
        extent = lb_extent(list);
        total = lb_total(list);
    } else {
        return None;
    }
    if total <= 0.0 {
        return None;
    }
    let moved = -list.scroll.get();
    let start = if moved < 0.0 {
        0.0
    } else {
        let a = 1.0 - extent / total;
        let b = moved / total;
        if b < a { b } else { a } // std::min(a, b)
    };
    Some((start, extent / total))
}

/// A scroll box's `pinch` (0x2CFBE0): along the list beside it, at the list's own start plus the shown part's start of its length,
/// the shown part of it long.
fn place_scroll_box_pinch(boxed: &LiveWidget, list: &LiveWidget) {
    let (Some(pinch), Some(g)) = (boxed.child("pinch"), list.rect()) else { return };
    let Some((start, part)) = scroll_fractions(list) else { return };
    let start = if start < 0.0 { 0.0 } else { start }; // std::max(start, 0)
    let part = if 1.0 < part { 1.0 } else { part }; // std::min(part, 1)
    let vertical = list.num("direction") != 0.0;
    pinch.set_num(if vertical { "y" } else { "x" }, if vertical { g.y + start * g.h } else { g.x + start * g.w });
    pinch.set_num(if vertical { "h" } else { "w" }, part * if vertical { g.h } else { g.w });
}

// A scroll window's bars, `hbar` and `vbar`: their `base`, `pinch` and arrows `dec` / `inc`.

pub(crate) fn own_rect(w: &LiveWidget) -> Rect {
    w.rect().unwrap_or(Rect { x: 0.0, y: 0.0, w: 128.0, h: 128.0 })
}

pub(crate) fn put_rect(w: &LiveWidget, r: Rect) {
    w.set_num("x", r.x);
    w.set_num("y", r.y);
    w.set_num("w", r.w);
    w.set_num("h", r.h);
}

fn bar_arrow(bar: &LiveWidget, across: bool) -> f32 {
    match bar.child("dec") {
        None => 0.0,
        Some(dec) => {
            if across {
                own_rect(&dec).w
            } else {
                own_rect(&dec).h
            }
        }
    }
}

/// The bar's parts along it (updateGeometry: 0x2D2068): the arrows at its ends, the base between.
pub fn arrange_scroll_bar(bar: &LiveWidget, across: bool) {
    let g = own_rect(bar);
    let length = if across { g.w } else { g.h };
    let breadth = if across { g.h } else { g.w };
    let arrow = bar_arrow(bar, across);
    let at = |w: &LiveWidget, along: f32| {
        w.set_num("x", if across { along } else { 0.0 });
        w.set_num("y", if across { 0.0 } else { along });
    };
    if let Some(dec) = bar.child("dec") {
        at(&dec, 0.0);
    }
    if let Some(inc) = bar.child("inc") {
        at(&inc, length - arrow);
    }
    if let Some(base) = bar.child("base") {
        put_rect(
            &base,
            if across {
                Rect { x: arrow, y: 0.0, w: length - 2.0 * arrow, h: breadth }
            } else {
                Rect { x: 0.0, y: arrow, w: breadth, h: length - 2.0 * arrow }
            },
        );
    }
    if let Some(pinch) = bar.child("pinch") {
        at(&pinch, arrow);
    }
}

/// Each picture (0x2D3970, 0x2D2288): the pinch as long on its base as the window is on the space.
fn place_scroll_bar_pinch(window: &LiveWidget, space: &LiveWidget, bar: &LiveWidget, across: bool) {
    let (Some(base), Some(pinch)) = (bar.child("base"), bar.child("pinch")) else { return };
    let (g, b, view, whole) = (own_rect(bar), own_rect(&base), own_rect(window), own_rect(space));
    let total = if across { whole.w } else { whole.h };
    if total <= 0.0 {
        return;
    }
    let ratio = (if across { b.w } else { b.h }) / total;
    let breadth = if across { g.h } else { g.w };
    let at = bar_arrow(bar, across) - (if across { whole.x } else { whole.y }) * ratio;
    let length = (if across { view.w } else { view.h }) * ratio;
    put_rect(
        &pinch,
        if across {
            Rect { x: at, y: 0.0, w: length, h: breadth }
        } else {
            Rect { x: 0.0, y: at, w: breadth, h: length }
        },
    );
}

pub(crate) const TEXCOORD_CORNERS: [[usize; 2]; 4] = [[0, 1], [3, 2], [0, 3], [1, 2]];

/// A face's picture edge (`texcoord`'s corners, clockwise from the top left; the whole picture until set) moved to t: 0 the top
/// corners' v, 1 the bottom ones', 2 the left corners' u, 3 the right ones'.
pub(crate) fn set_texcoord_edge(w: &LiveWidget, edge: usize, t: f32) {
    let axis = if edge < 2 { 1 } else { 0 };
    let mut d = w.data.borrow_mut();
    let at = match d.properties.iter().rposition(|q| q.name == "texcoord") {
        Some(i) => i,
        None => {
            d.properties.push(Property { name: "texcoord".into(), ..Property::default() });
            d.properties.len() - 1
        }
    };
    let p = &mut d.properties[at];
    if p.items.len() < 4 {
        const WHOLE: [[&str; 2]; 4] = [["0", "0"], ["1", "0"], ["1", "1"], ["0", "1"]];
        p.is_list = true;
        p.items = (0..4)
            .map(|i| Property {
                ty: "vector".into(),
                values: vec![WHOLE[i][0].into(), WHOLE[i][1].into()],
                ..Property::default()
            })
            .collect();
    }
    let text = crate::float_text::c_g(t as f64, 6);
    for c in TEXCOORD_CORNERS[edge] {
        p.items[c].values.resize(2, "0".into());
        p.items[c].values[axis] = text.clone();
    }
}

/// A progress bar (mProgressFace's step, 0x2CAE28): the left part of its picture at its own scale, `final_width` x the fraction wide
/// (`final_width` the face's width until set, 0x2CADC0). The fraction: none without a `progress` (an MProgress, value 0 to 1);
/// with `raw_mode` its value; else the value the bar shows, which follows it each frame (0x228A78): a part 0.01 of the way to it
/// (0.001 past a value that stays, so the bar arrives), 0.3 once it is 1; a value set below the shown one is shown at once
/// (0x2289F8). The shown value and the last value are kept on the MProgress.
fn step_progress_face(w: &LiveWidget) {
    if !w.get("final_width").is_number() {
        w.set_num("final_width", w.get("w").as_float());
    }
    let mut fraction = 0.0f32;
    let held = w.extras.borrow().get("progress").cloned();
    let value_held =
        held.as_ref().and_then(|c| c.as_any().downcast_ref::<crate::vm::Variable>().map(|v| v.get_value()));
    if let Some(bar) = value_held.as_ref().and_then(|v| v.object_as::<Object>()) {
        let value = clamp(bar.number("value", 0.0), 0.0, 1.0);
        if w.get("raw_mode").truthy() {
            fraction = value;
        } else {
            let sh = bar.number(" shown", 0.0);
            let mut shown = if value < sh { value } else { sh }; // std::min(shown, value)
            let mut target = value;
            if bar.get(" last").is_number() && bar.number(" last", 0.0) == value {
                target += 0.001;
            }
            bar.set(" last", Value::Float(value));
            target = if 1.0 < target { 1.0 } else { target };
            shown += (target - shown) * if target < 1.0 { 0.01 } else { 0.3 };
            bar.set(" shown", Value::Float(shown));
            fraction = shown;
        }
    }
    fraction = clamp(fraction, 0.0, 1.0);
    w.set_num("w", w.get("final_width").as_float() * fraction);
    set_texcoord_edge(w, 3, fraction);
}

/// One frame of the widgets' own movement (scrolling, a list's rows).
pub fn step_widgets(rt: &dyn RuntimeHooks, w: &W) {
    if is_select_box(w) {
        select_box_layout(w, false);
    }
    if w.is("SliderBar") || w.is("ScaleBar") {
        arrange_slider(w);
    }
    if w.is("OptionMenu") {
        step_option_menu(w);
    }
    if w.is("LoggerFace") || w.is("ModelFace") || w.is("EyetoyFace") {
        rt.step_face(w);
    }
    if w.is("ProgressFace") {
        step_progress_face(w);
    }
    if w.is("ListBox") {
        arrange_list(rt, w);
        return; // its rows are placed; nothing below them moves by itself
    }
    if w.is("ScrollBox") {
        // A scroll box lights its arrows while the box inside it has more rows that way (the program's 0x2CF868: its children named
        // inc_arrow, dec_arrow, and the scrollable one).
        let kids: Vec<W> = w.children.borrow().clone();
        for c in &kids {
            let more = if is_select_box(c) {
                [select_box_more(c, true), select_box_more(c, false)]
            } else if c.is("ListBox") {
                let (count, focus) = (list_count(c), list_focus_index(c));
                // (mListBox's slots 106 and 107, 0x2B46B0, 0x2B4728: a row further on and the rows past the box's end; a row before
                // and the rows moved.)
                [focus + 1 < count && c.scroll.get() + lb_total(c) > lb_extent(c), focus != 0 && c.scroll.get() < 0.0]
            } else {
                continue;
            };
            if let Some(inc) = w.child("inc_arrow") {
                inc.set_state(ACTIVE, more[0]);
            }
            if let Some(dec) = w.child("dec_arrow") {
                dec.set_state(ACTIVE, more[1]);
            }
            place_scroll_box_pinch(w, c);
            break;
        }
    }
    if w.is("ScrollWindow") {
        // The space follows the page's focused widget: each picture it moves `interpolate_ratio` (0.3 when the layout gives none,
        // 0x2D2720) of the way to where it wants to be (0x2D36A0). ❓ `floating` (the space follows a pointer) is not written.
        let page = w.page();
        let focus = page.as_ref().and_then(|p| p.focus.borrow().focus.upgrade());
        let content = scroll_content(w);
        // (ours: held by a drag, pointer.cpp)
        if let (Some(focus), Some(content)) = (&focus, &content)
            && w.num("pointer_pan") == 0.0
            && let Some((tx, ty)) = scroll_window_target(w, focus)
        {
            let ratio = w.num_or("interpolate_ratio", 0.3);
            let (x, y) = (content.get("x").as_float(), content.get("y").as_float());
            if x != tx || y != ty {
                content.set_num("x", if (tx - x).abs() < 0.01 { tx } else { x + (tx - x) * ratio });
                content.set_num("y", if (ty - y).abs() < 0.01 { ty } else { y + (ty - y) * ratio });
            }
        }
        if let Some(content) = &content {
            if let Some(bar) = w.child("hbar") {
                place_scroll_bar_pinch(w, content, &bar, true);
            }
            if let Some(bar) = w.child("vbar") {
                place_scroll_bar_pinch(w, content, &bar, false);
            }
        }
    } else if w.is("ScrollBox") {
        // The content follows the focused widget: it moves a part of the way each frame.
        if let Some(content) = scroll_content(w) {
            let mut y = content.get("y").as_float();
            if y != w.scroll_target.get() {
                crate::widget::interpolate(&mut y, w.scroll_target.get(), 0.25);
                content.set_num("y", y);
            }
        }
    }
    let kids: Vec<W> = w.children.borrow().clone();
    for c in &kids {
        step_widgets(rt, c);
    }
}

/// Moves a scroll window's content so a widget inside it shows.
pub fn scroll_into_view(inside: &W) {
    let mut up = inside.parent_widget();
    while let Some(w) = up {
        up = w.parent_widget();
        if !w.is("ScrollBox") {
            continue; // a scroll window follows the focus as it is stepped
        }
        let (Some(content), Some(clip)) = (scroll_content(&w), w.child("clip")) else { continue };
        let (Some(view), Some(whole)) = (clip.rect(), content.rect()) else { continue };
        // The widget's place inside the content.
        let mut top = 0.0f32;
        let mut p = Some(inside.clone());
        while let Some(x) = p {
            if Rc::ptr_eq(&x, &content) {
                break;
            }
            if let Some(g) = x.rect() {
                top += g.y;
            }
            p = x.parent_widget();
        }
        let h = inside.rect().map_or(0.0, |g| g.h);
        let mut target = w.scroll_target.get();
        if top + target < 0.0 {
            target = -top;
        }
        if top + h + target > view.h {
            target = view.h - top - h;
        }
        let lowest = if view.h - whole.h < 0.0 { view.h - whole.h } else { 0.0 }; // std::min(view.h - whole.h, 0)
        w.scroll_target.set(clamp(target, lowest, 0.0));
    }
}
