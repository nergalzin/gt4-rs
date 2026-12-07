// Translated from GT4 Revisited src/gt4r/menu/actors.cpp
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).

//! The program's actors (what moves, fades and blinks a widget each frame), transitions (the colour that covers a page while it
//! changes) and watchers (a script function every so many frames), as the program's own routines (GT4 Revisited's
//! `docs/formats/menu.md` has their addresses).
//!
//! An actor is an object a script makes (`menu::MFadeActor(widget)`), sets attributes on (`actor.period = 2`) and gives to a widget
//! (`widget.actor = actor`); the runtime steps it each picture while it is the widget's. What the runtime keeps of them (the actors
//! to step, the watchers to count) is `RuntimeHooks`.

use crate::classes::clamp;
use crate::layout::{Property, Rect};
use crate::native::{Object, arg_number};
use crate::vm::{Args, Heap, Module, R, Reference, Value, Vm};
use crate::widget::{ACTIVE, FOCUS, LiveWidget, RuntimeHooks, own_alpha, widget_of, widget_value};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};

type W = Rc<LiveWidget>;

// std::min and std::max as C++ has them: the first argument unless the second is the smaller (the larger).
fn min2(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}
fn max2(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

// ---------------------------------------------------------------------------------------------
// Actors
// ---------------------------------------------------------------------------------------------

/// What an actor does each picture; `w` is its widget while that is alive.
trait ActorKind: Any {
    fn step(&mut self, vm: &mut Vm, w: &Option<W>);
    fn rewind(&mut self, _w: &Option<W>) {}
    fn attached(&mut self, _w: &W) {}
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

macro_rules! kind_any {
    () => {
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
    };
}

/// An actor object: the members a script reaches (an `Object`'s) and what it does.
pub struct Actor {
    base: Object,
    widget: RefCell<Weak<LiveWidget>>,
    kind: RefCell<Box<dyn ActorKind>>,
}

impl Actor {
    fn new(label: &str, kind: impl ActorKind) -> Rc<Actor> {
        Rc::new(Actor {
            base: Object { label: label.to_string(), fields: RefCell::new(BTreeMap::new()) },
            widget: RefCell::new(Weak::new()),
            kind: RefCell::new(Box::new(kind)),
        })
    }

    fn widget(&self) -> Option<W> {
        self.widget.borrow().upgrade()
    }

    fn rewind(&self) {
        let w = self.widget();
        self.kind.borrow_mut().rewind(&w);
    }
}

impl Heap for Actor {
    fn member(&self, vm: &mut Vm, this: &Value, name: &str) -> R<Option<Rc<dyn Reference>>> {
        self.base.member(vm, this, name)
    }
    fn describe(&self) -> String {
        self.base.describe()
    }
    fn clear(&self) {
        self.base.clear();
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The actor's kind `T` and its widget, for a member's reader or writer.
fn with<T: 'static, X>(a: &Weak<Actor>, f: impl FnOnce(&mut T, &Option<W>) -> X) -> Option<X> {
    let a = a.upgrade()?;
    let w = a.widget();
    let mut k = a.kind.borrow_mut();
    k.as_any_mut().downcast_mut::<T>().map(|t| f(t, &w))
}

/// A number the program keeps as a float or as a whole number.
trait Num: Copy + 'static {
    fn from_f32(v: f32) -> Self;
    fn to_f32(self) -> f32;
}
impl Num for f32 {
    fn from_f32(v: f32) -> f32 {
        v
    }
    fn to_f32(self) -> f32 {
        self
    }
}
impl Num for i32 {
    fn from_f32(v: f32) -> i32 {
        v as i32
    }
    fn to_f32(self) -> f32 {
        self as f32
    }
}

/// An attribute that is a number of the actor's kind (set only when given a number).
fn number_field<T: 'static, N: Num>(act: &Rc<Actor>, name: &str, field: fn(&mut T) -> &mut N) {
    let (r, w) = (Rc::downgrade(act), Rc::downgrade(act));
    act.base.property(
        name,
        move || Value::Float(with::<T, _>(&r, |k, _| field(k).to_f32()).unwrap_or(0.0)),
        Some(Box::new(move |_, v| {
            if v.is_number() {
                with::<T, _>(&w, |k, _| *field(k) = N::from_f32(v.as_float()));
            }
        })),
    );
}

/// An attribute that is a flag.
fn flag_field<T: 'static>(act: &Rc<Actor>, name: &str, field: fn(&mut T) -> &mut bool) {
    let (r, w) = (Rc::downgrade(act), Rc::downgrade(act));
    act.base.property(
        name,
        move || Value::Int(with::<T, _>(&r, |k, _| *field(k) as i32).unwrap_or(0)),
        Some(Box::new(move |_, v| {
            with::<T, _>(&w, |k, _| *field(k) = v.truthy());
        })),
    );
}

/// An attribute read and written through the kind.
fn custom<T: 'static>(
    act: &Rc<Actor>,
    name: &str,
    read: fn(&mut T) -> Value,
    write: impl Fn(&mut T, &Option<W>, &Value) + 'static,
) {
    let (r, w) = (Rc::downgrade(act), Rc::downgrade(act));
    act.base.property(
        name,
        move || with::<T, _>(&r, |k, _| read(k)).unwrap_or(Value::Nil),
        Some(Box::new(move |_, v| {
            with::<T, _>(&w, |k, wd| write(k, wd, v));
        })),
    );
}

/// A method of the kind with no arguments.
fn method<T: 'static>(act: &Rc<Actor>, name: &str, f: fn(&mut T, &Option<W>)) {
    let weak = Rc::downgrade(act);
    act.base.method(name, move |_, _, _| {
        with::<T, _>(&weak, &f);
        Ok(Value::Nil)
    });
}

fn common_methods(act: &Rc<Actor>) {
    for name in ["rewind", "initialize"] {
        let weak = Rc::downgrade(act);
        act.base.method(name, move |_, _, _| {
            if let Some(a) = weak.upgrade() {
                a.rewind();
            }
            Ok(Value::Nil)
        });
    }
    act.base.set("name", Value::string(""));
}

/// A widget's rectangle as the layout and the scripts have it.
fn rect_of(w: &LiveWidget) -> Rect {
    let num = |n: &str| {
        let v = w.get(n);
        if v.is_number() { v.as_float() } else { 0.0 }
    };
    Rect { x: num("x"), y: num("y"), w: num("w"), h: num("h") }
}

fn set_rect(w: &LiveWidget, r: Rect) {
    w.set_num("x", r.x);
    w.set_num("y", r.y);
    w.set_num("w", r.w);
    w.set_num("h", r.h);
}

// MFadeActor(widget, source = 1, destination = 0): the widget's opacity between two values. `out` 1 goes to the destination, 0 back
// to the source, `velocity` a frame; `period` sets the velocity so the whole way takes that many seconds. `over` (`src_over`,
// `dest_over`) lets the value run past an end (the opacity shown stays within the two), which holds it there a while.
struct Fade {
    source: f32,
    destination: f32,
    now: f32,
    velocity: f32,
    slope: f32,
    src_over: f32,
    dest_over: f32,
    out: bool,
    repeat: bool,
    done: bool,
}

impl Fade {
    fn new() -> Fade {
        Fade {
            source: 1.0,
            destination: 0.0,
            now: 1.0,
            velocity: 1.0 / 30.0,
            slope: 0.0,
            src_over: 0.0,
            dest_over: 0.0,
            out: false,
            repeat: false,
            done: false,
        }
    }

    fn apply(&self, w: &Option<W>) {
        if let Some(w) = w {
            let (lo, hi) = (min2(self.source, self.destination), max2(self.source, self.destination));
            w.set_num("opacity", clamp(clamp(self.now, lo, hi), 0.0, 1.0));
        }
    }

    /// The end the value runs to, past the source or the destination by the overshoot.
    fn end(&self, to_destination: bool, over: f32) -> f32 {
        let away = over.abs();
        if to_destination {
            if self.source < self.destination { self.destination + away } else { self.destination - away }
        } else if self.source < self.destination {
            self.source - away
        } else {
            self.source + away
        }
    }

    fn warp(&mut self, w: &Option<W>) {
        // The program's warp reads the other end's overshoot than its update does.
        self.now = if self.out { self.end(true, self.src_over) } else { self.end(false, self.dest_over) };
        self.apply(w);
    }
}

impl ActorKind for Fade {
    kind_any!();
    fn step(&mut self, _vm: &mut Vm, w: &Option<W>) {
        if self.done {
            return;
        }
        let target = if self.out { self.end(true, self.dest_over) } else { self.end(false, self.src_over) };
        let v = if (self.source < self.destination) == self.out { self.velocity } else { -self.velocity };
        self.now += v;
        if if v < 0.0 { self.now < target } else { target < self.now } {
            self.now = target;
            if self.repeat {
                self.out = !self.out;
            } else {
                self.done = true;
            }
        }
        self.apply(w);
    }
    fn rewind(&mut self, w: &Option<W>) {
        self.now = self.source;
        self.apply(w);
    }
}

// MMoveActor(widget, x, y[, scale]): the widget's place (and scale) between where it is when the actor is made and the destination.
// Each frame it moves `ratio` of what is left (`linear`: `ratio` of the whole way, until it arrives).
struct Move {
    source: [f32; 4],
    destination: [f32; 4],
    now: [f32; 4],
    ratio: f32,
    out: bool,
    repeat: bool,
    linear: bool,
    flip: bool,
}

impl Move {
    fn apply(&self, w: &Option<W>) {
        if let Some(w) = w {
            w.set_num("x", self.now[0]);
            w.set_num("y", self.now[1]);
            if self.source[2] != self.destination[2] || self.source[3] != self.destination[3] {
                w.set_num("sx", self.now[2]);
                w.set_num("sy", self.now[3]);
            }
        }
    }

    fn warp(&mut self, w: &Option<W>) {
        self.now = if self.out { self.destination } else { self.source };
        self.apply(w);
    }
}

impl ActorKind for Move {
    kind_any!();
    fn step(&mut self, _vm: &mut Vm, w: &Option<W>) {
        let to = if self.out { self.destination } else { self.source };
        let mut there = true;
        for (i, &goal) in to.iter().enumerate() {
            if self.now[i] == goal {
                continue;
            }
            if self.linear {
                let stride = ((self.destination[i] - self.source[i]) * self.ratio).abs();
                if (goal - self.now[i]).abs() <= stride {
                    self.now[i] = goal;
                } else if goal > self.now[i] {
                    self.now[i] += stride;
                } else {
                    self.now[i] += -stride;
                }
            } else {
                let before = self.now[i];
                self.now[i] += (goal - self.now[i]) * self.ratio;
                if self.now[i] == before {
                    self.now[i] = goal; // what is left no longer changes the value
                }
            }
            there = there && self.now[i] == goal;
        }
        if there && self.repeat {
            if self.flip {
                self.out = !self.out;
            } else {
                self.now = if self.out { self.source } else { self.destination };
            }
        }
        self.apply(w);
    }
}

// MBlinkActor(widget): the widget's opacity as a wave. A phase runs from `source` to `destination` in `period` seconds; the value
// shown is the destination less the phase (`reverse_phase`: the phase itself), back and forth with `wave_form`, a square wave with
// `flick`.
struct Blink {
    phase: f32,
    stride: f32,
    destination: f32,
    source: f32,
    flick: f32,
    shown_before: f32,
    cycles: i32,
    repeat: bool,
    reverse_phase: bool,
    wave_form: bool,
}

impl Blink {
    fn set_period(&mut self, seconds: f32, w: &Option<W>) {
        self.stride = (self.destination - self.source) / max2(seconds * 60.0, 1e-3);
        self.rewind(w);
    }

    /// The face's own alpha (mWidget slot 58): a colour, picture, frame or text face's; a composite has none and stays as it is.
    fn set_face_alpha(&self, v: f32, w: &Option<W>) {
        if let Some(w) = w
            && (w.is("ColorFace") || w.is("ImageFace") || w.is("FrameImageFace") || w.is("TextFace"))
        {
            w.set_num("alpha", clamp(v, 0.0, 1.0));
        }
    }
}

impl ActorKind for Blink {
    kind_any!();
    fn attached(&mut self, w: &W) {
        self.shown_before = own_alpha(w);
    }
    fn rewind(&mut self, w: &Option<W>) {
        self.phase = self.source;
        self.set_face_alpha(self.shown_before, w);
    }
    fn step(&mut self, _vm: &mut Vm, w: &Option<W>) {
        self.phase += self.stride;
        if if self.stride > 0.0 { self.destination <= self.phase } else { self.phase <= self.destination } {
            if self.repeat {
                self.phase = 0.0;
                self.cycles += 1;
            } else {
                self.phase = self.destination;
            }
        }
        let mut v = if self.reverse_phase { self.phase } else { self.destination - self.phase };
        if self.wave_form && (self.cycles & 1) != 0 {
            v = self.destination - v;
        }
        if self.source != 0.0 {
            v = v * (self.destination - self.source) / self.destination + self.source;
        }
        if self.flick != 0.0 {
            if self.flick <= 1.0 {
                v = if self.destination * self.flick < v { self.destination } else { 0.0 };
            } else {
                v = min2(v / (self.flick - 1.0), self.destination);
            }
        }
        self.set_face_alpha(v, w);
    }
}

// MRotateActor(widget, destination, cw) (0x2CCBE8, update 0x2CDCE0): the widget's `rotate` toward `destination` (`out` on) or the
// source, 0 (off): by `ratio` of the way each picture the way round `cw` says, kept in 0..360; with `velocity` set, by velocity / 60
// degrees a picture.
struct Rotate {
    source: f32,
    destination: f32,
    angle: f32,
    velocity: f32,
    ratio: f32,
    out: bool,
    cw: bool,
    by_velocity: bool,
    repeat: bool,
    flip: bool,
}

impl Rotate {
    fn target(&self) -> f32 {
        if self.out { self.destination } else { self.source }
    }
    fn apply(&self, w: &Option<W>) {
        if let Some(w) = w {
            w.set_num("rotate", self.angle);
        }
    }
    fn warp(&mut self, w: &Option<W>) {
        self.angle = self.target();
        self.apply(w);
    }
}

impl ActorKind for Rotate {
    kind_any!();
    fn rewind(&mut self, w: &Option<W>) {
        self.warp(w);
    }
    fn step(&mut self, _vm: &mut Vm, w: &Option<W>) {
        let to = self.target();
        if self.by_velocity {
            let stride = self.velocity / 60.0;
            if self.cw {
                self.angle = if to - self.angle >= 0.0 && to - self.angle <= stride { to } else { self.angle + stride };
            } else {
                self.angle = if self.angle - to >= 0.0 && self.angle - to <= stride { to } else { self.angle - stride };
            }
        } else {
            let mut d = to - self.angle;
            if self.cw {
                while d < 0.0 {
                    d += 360.0;
                }
            } else {
                while d > 0.0 {
                    d -= 360.0;
                }
            }
            self.angle += d * self.ratio;
            self.angle %= 360.0;
            if self.angle < 0.0 {
                self.angle += 360.0;
            }
        }
        self.apply(w);
    }
}

// MChaseActor(widget) (0x283618, 0x2841C0, update 0x284270): the widget hops in place: from where it was made, up by |sin| of a phase
// that steps 8.5 degrees a picture, the fraction dropped each time, so 8 (`floating_range_y` up, 16; `floating_range_x` across by
// sin, 0). `period` is that step as seconds a round, 360 / (step x 60) (0x284218), and setting it sets the step (0x284240).
// `doStart`, `doStop` (back to its place).
struct Chase {
    base_x: f32,
    base_y: f32,
    range_x: f32,
    range_y: f32,
    stride: f32,
    phase: i32,
    stopped: bool,
    // Prologue's (its 0x293E40): the widget chases the page's focus, the board's cone. A new focus is told to the widget's script
    // (`onFocusChanged(context, focused)`) and starts the time again; the widget's middle eases to the focused one's by `ratio`
    // (0.3) until `floating_wait` (x 60 pictures, 60), then stands over it, hopping: up by |sin| of 0.8 of the phase x range y,
    // across by sin of the phase x range x (both 16).
    follows: bool,
    floating: bool,
    ratio: f32,
    wait: f32,
    clock: f32,
    told: Weak<LiveWidget>,
}

impl Chase {
    fn chase(&mut self, vm: &mut Vm, w: &W) {
        let page = w.page();
        let focus = page.as_ref().and_then(|p| p.focus.borrow().focus.upgrade());
        let told = self.told.upgrade();
        let same = match (&focus, &told) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        };
        if !same {
            self.told = focus.as_ref().map(Rc::downgrade).unwrap_or_default();
            self.clock = 0.0;
            if let Some(h) = w.hooks() {
                let f = h.attribute_of(vm, &widget_value(Some(w)), "onFocusChanged");
                if f.heap().is_some_and(|x| x.callable())
                    && let Some(focus) = &focus
                {
                    h.queue_function(
                        f,
                        vec![h.context(), widget_value(Some(focus))],
                        format!("{}::onFocusChanged", w.module.path()),
                    );
                }
            }
        }
        let (mut cx, mut cy) = (320.0f32, 240.0f32);
        if let Some(focus) = &focus {
            let f = rect_of(focus);
            cx = f.x + f.w / 2.0;
            cy = f.y + f.h / 2.0;
            let mut up = focus.parent_widget();
            while let Some(u) = up {
                if page.as_ref().is_some_and(|p| Rc::ptr_eq(p, &u)) {
                    break;
                }
                let r = rect_of(&u);
                cx += r.x;
                cy += r.y;
                up = u.parent_widget();
            }
        }
        let own = rect_of(w);
        if self.floating {
            self.clock += self.stride;
            let x = self.clock - self.wait * self.stride;
            if x > 0.0 {
                let across = ((x as i32 % 360) as f32 * 0.017453292).sin();
                let up = (((x * 0.8) as i32 % 360) as f32 * 0.017453292).sin().abs();
                w.set_num("x", cx + across * self.range_x - own.w / 2.0);
                w.set_num("y", cy - up * self.range_y - own.h / 2.0);
                return;
            }
        }
        let (mx, my) = (own.x + own.w / 2.0, own.y + own.h / 2.0);
        w.set_num("x", mx + (cx - mx) * self.ratio - own.w / 2.0);
        w.set_num("y", my + (cy - my) * self.ratio - own.h / 2.0);
    }
}

impl ActorKind for Chase {
    kind_any!();
    fn attached(&mut self, w: &W) {
        let r = rect_of(w);
        self.base_x = r.x;
        self.base_y = r.y;
    }
    fn step(&mut self, vm: &mut Vm, w: &Option<W>) {
        let Some(w) = w else { return };
        if self.follows {
            return self.chase(vm, w);
        }
        let (mut x, mut y) = (self.base_x, self.base_y);
        if !self.stopped {
            self.phase = (self.phase as f32 + self.stride) as i32 % 360;
            let s = (self.phase as f32 * 0.017453292).sin();
            x = self.base_x + s * self.range_x;
            y = self.base_y - s.abs() * self.range_y;
        }
        w.set_num("x", x);
        w.set_num("y", y);
    }
}

// MAnchorActor(widget, anchor, follow_x, follow_y) (0x278630, update 0x2786D0): the widget kept at the distance it had from the
// anchor when made, along the axes it follows.
struct Anchor {
    anchor: Weak<LiveWidget>,
    dx: f32,
    dy: f32,
    follow_x: bool,
    follow_y: bool,
}

impl ActorKind for Anchor {
    kind_any!();
    fn step(&mut self, _vm: &mut Vm, w: &Option<W>) {
        let (Some(w), Some(a)) = (w, self.anchor.upgrade()) else { return };
        let at = rect_of(&a);
        if self.follow_x {
            w.set_num("x", at.x + self.dx);
        }
        if self.follow_y {
            w.set_num("y", at.y + self.dy);
        }
    }
}

// MMagnifyActor (0x2B9750, update 0x2BA2B0): the rectangle it was made with, grown about its middle by s, s stepping 1/60 a picture
// (`reverse_phase`: shrinking); with `repeat`, back to 1 at 0.5 or 2.
struct Magnify {
    home: Rect,
    s: f32,
    stride: f32,
    repeat: bool,
    reverse_phase: bool,
}

impl ActorKind for Magnify {
    kind_any!();
    fn attached(&mut self, w: &W) {
        self.home = rect_of(w);
    }
    fn rewind(&mut self, w: &Option<W>) {
        self.s = 1.0;
        if let Some(w) = w {
            set_rect(w, self.home);
        }
    }
    fn step(&mut self, _vm: &mut Vm, w: &Option<W>) {
        let Some(w) = w else { return };
        self.s += if self.reverse_phase { -self.stride } else { self.stride };
        if self.repeat && (self.s <= 0.5 || self.s >= 2.0) {
            self.s = 1.0;
        }
        let (nw, nh) = (self.home.w * self.s, self.home.h * self.s);
        set_rect(
            w,
            Rect { x: self.home.x + (self.home.w - nw) / 2.0, y: self.home.y + (self.home.h - nh) / 2.0, w: nw, h: nh },
        );
    }
}

// MButtonActor (0x27E748, update 0x27E978): while the widget is active its rectangle pulses (1 + 0.15 v about its middle) and its
// child `Active` shows v, v falling from 1 to 0 over `period` (1/2 s) and starting again.
struct ButtonPulse {
    home: Rect,
    active_alpha: f32,
    t: f32,
    stride: f32,
}

impl ActorKind for ButtonPulse {
    kind_any!();
    fn attached(&mut self, w: &W) {
        self.home = rect_of(w);
        if let Some(a) = w.child("Active") {
            self.active_alpha = own_alpha(&a);
        }
    }
    fn step(&mut self, _vm: &mut Vm, w: &Option<W>) {
        let Some(w) = w else { return };
        let face = w.child("Active");
        if w.state.get() & ACTIVE == 0 {
            if self.t != 0.0 {
                self.t = 0.0;
                set_rect(w, self.home);
                if let Some(f) = &face {
                    f.set_num("alpha", self.active_alpha);
                }
            }
            return;
        }
        self.t += self.stride;
        if self.t > 1.0 {
            self.t = 0.0;
        }
        let (v, k) = (1.0 - self.t, 1.0 + 0.15 * (1.0 - self.t));
        let h = self.home;
        set_rect(w, Rect { x: h.x + h.w * (1.0 - k) / 2.0, y: h.y + h.h * (1.0 - k) / 2.0, w: h.w * k, h: h.h * k });
        if let Some(f) = &face {
            f.set_num("alpha", v);
        }
    }
}

// MTextActor (0x2E4358, update 0x2E4390): a text shown a letter more each picture from `start_point`, then whole.
struct TextReveal {
    start_point: i32,
    end_point: i32,
    length: i32,
    whole: Vec<u8>,
}

impl ActorKind for TextReveal {
    kind_any!();
    fn attached(&mut self, w: &W) {
        self.whole = w.data.borrow().text("text", "").into_bytes();
        self.length = self.whole.len() as i32;
    }
    fn step(&mut self, _vm: &mut Vm, w: &Option<W>) {
        let Some(w) = w else { return };
        if self.start_point == -1 && self.end_point == -1 {
            return;
        }
        let from = self.start_point.clamp(0, self.length);
        let to = self.start_point.max(self.end_point).clamp(0, self.length);
        let part = &self.whole[from as usize..to as usize];
        w.set_property("text", &Value::string(String::from_utf8_lossy(part).into_owned()));
        self.end_point += 1;
        if self.start_point == 0 && self.end_point >= self.length {
            self.start_point = -1;
            self.end_point = -1;
            w.set_property("text", &Value::string(String::from_utf8_lossy(&self.whole).into_owned()));
        }
    }
}

/// Prologue's license buttons' colours (0x2EB848: SwitchColors), as the runtime knows them.
#[derive(Clone, Debug, Default)]
pub struct SwitchColors {
    pub base_active: [f32; 4],
    pub base_idle: [f32; 4],
    pub base_insensitive_active: [f32; 4],
    pub base_insensitive: [f32; 4],
    pub text_active: [f32; 4],
    pub text_idle: [f32; 4],
    pub text_insensitive_active: [f32; 4],
    pub text_insensitive: [f32; 4],
    pub ring_blink_on: [f32; 4],
    pub ring_blink_off: [f32; 4],
    pub ring_insensitive: [f32; 4],
    pub ring_idle: [f32; 4],
}

// MSwitchActor (0x2E2908, update 0x2E2D18; Prologue's license buttons): t toward 1 (`start`) or 0 (`end`) by 0.1 a picture; the
// button pushed out from its parent's middle by k = 1 + 0.6 (1 - t^2), its children `base` and `text` at alpha t, `ring` too unless
// the button is insensitive. Their colours by the button's state where the program's are known (Prologue's, 0x2EB848:
// SwitchColors): `base` and `text` by active and insensitive, `ring` blinking while focused (a count of the pictures 1 .. 6, then 0:
// below 4 the first colour).
struct SwitchPush {
    home: Rect,
    t: f32,
    stride: f32,
    period: f32,
    blink: i32,
    colors: Option<SwitchColors>,
}

impl SwitchPush {
    fn tint(face: &LiveWidget, c: &[f32; 4]) {
        let mut rgba = Property { ty: "RGBA".into(), ..Property::default() };
        for f in c {
            rgba.values.push(((clamp(*f, 0.0, 1.0) * 255.0).round() as i32).to_string());
        }
        let is_text = face.ty() == "TextFace";
        let name = if is_text { "text_color" } else { "color" };
        let mut d = face.data.borrow_mut();
        let at = match d.properties.iter().rposition(|q| q.name == name) {
            Some(i) => i,
            None => {
                d.properties.push(Property { name: name.into(), ..Property::default() });
                d.properties.len() - 1
            }
        };
        let p = &mut d.properties[at];
        if is_text {
            p.ty = "RGBA".into();
            p.values = rgba.values;
            p.items.clear();
            p.widgets.clear();
            p.is_list = false;
        } else {
            p.ty.clear();
            p.values.clear();
            p.widgets.clear();
            p.is_list = true;
            p.items = vec![rgba];
        }
    }

    fn paint(&mut self, w: &LiveWidget) {
        let Some(c) = &self.colors else { return };
        let active = w.state.get() & ACTIVE != 0;
        let insensitive = w.insensitive();
        let focused = w.state.get() & FOCUS != 0;
        if let Some(base) = w.child("base") {
            let to = if insensitive {
                if active { &c.base_insensitive_active } else { &c.base_insensitive }
            } else if active {
                &c.base_active
            } else {
                &c.base_idle
            };
            Self::tint(&base, to);
        }
        if let Some(text) = w.child("text") {
            let to = if insensitive {
                if active { &c.text_insensitive_active } else { &c.text_insensitive }
            } else if active {
                &c.text_active
            } else {
                &c.text_idle
            };
            Self::tint(&text, to);
        }
        if let Some(ring) = w.child("ring") {
            if focused {
                self.blink += 1;
                if self.blink > 6 {
                    self.blink = 0;
                }
                Self::tint(&ring, if self.blink < 4 { &c.ring_blink_on } else { &c.ring_blink_off });
            } else if insensitive {
                Self::tint(&ring, &c.ring_insensitive);
            } else {
                self.blink = 0;
                Self::tint(&ring, &c.ring_idle);
            }
        }
    }
}

impl ActorKind for SwitchPush {
    kind_any!();
    fn attached(&mut self, w: &W) {
        self.home = rect_of(w);
    }
    fn step(&mut self, _vm: &mut Vm, w: &Option<W>) {
        let Some(w) = w else { return };
        self.t = clamp(self.t + self.stride, 0.0, 1.0);
        let up = w.parent_widget();
        let parent = up.as_ref().map_or(Rect { x: 0.0, y: 0.0, w: 640.0, h: 480.0 }, |u| rect_of(u));
        let (pw, ph) = (parent.w / 2.0, parent.h / 2.0);
        let k = 1.0 + (1.0 - self.t * self.t) * 0.6;
        let h = self.home;
        w.set_num("x", (h.x + h.w / 2.0 - pw) * k + pw - h.w / 2.0);
        w.set_num("y", (h.y + h.h / 2.0 - ph) * k + ph - h.h / 2.0);
        for name in ["base", "text", "ring"] {
            if let Some(c) = w.child(name)
                && (name != "ring" || !w.insensitive())
            {
                c.set_num("alpha", self.t);
            }
        }
        self.paint(w);
    }
}

/// The widget of an actor's constructor: its first argument.
fn first_widget(a: Args) -> Option<W> {
    a.first().and_then(widget_of)
}

/// A new actor of `kind` for the widget the script gave, attached (for the kinds that read the widget when made) and with its
/// members common to all.
fn make(label: &str, kind: impl ActorKind, w: &Option<W>, attach: bool) -> Rc<Actor> {
    let act = Actor::new(label, kind);
    if let Some(w) = w {
        *act.widget.borrow_mut() = Rc::downgrade(w);
        if attach {
            act.kind.borrow_mut().attached(w);
        }
    }
    act
}

fn actor_value(a: Rc<Actor>) -> Value {
    Value::Object(a)
}

// ---------------------------------------------------------------------------------------------
// Transitions
// ---------------------------------------------------------------------------------------------

// The transitions (mTransition, 0x24D1B8 on). `state` 0 going out, 1 out (waiting for the page), 2 coming in, 3 done; `mode` says
// which of panOut, panIn, panOutIn started it.
// MColorTransition (update 0x287348): a colour covers the page by 1/15 a picture and uncovers it. MCrossTransition (0x28A6B0,
// 0x28A5B8): its out half is done at once; coming in, t falls from 1 by 1/30 a picture and every page is drawn at opacity 1 - t,
// grown by 1 + t^2 about its middle (one more picture at t = 0). MBlockTransition (0x27B2A8, 0x27AEE0): the screen as it was is held
// in 32 x 24 blocks; coming in, each block's timer falls by 2/15 a picture from 1 + a random part of `range` + its column's delay
// (`slope`), and a block shows at alpha min(timer, 1).
const MODE_OUT: i32 = 0;
const MODE_IN: i32 = 1;
const MODE_NONE: i32 = 3;

#[derive(Clone, Copy, PartialEq)]
enum TransitionKind {
    Color,
    Cross,
    Block,
}

struct TransitionState {
    kind: TransitionKind,
    mode: i32,
    state: i32,
    active: bool,
    cover: f32,
    stride: f32,
    /// cross: the in half's progress, 1 to 0
    t: f32,
    at_end: bool,
    range: f32,
    slope: f32,
    // cross (0x289888): `type` 1 "opacity" (0 "capture"), the trail's `magnify_ratio` (the last picture's weight), `magnify_diff`
    // (pixels cut from its edges) and `with_black`.
    ty: f32,
    magnify_ratio: f32,
    magnify_diff: f32,
    with_black: f32,
    /// block: 32 x 24, row by row
    timers: Vec<f32>,
    capture_wanted: bool,
    seed: u32,
}

impl TransitionState {
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1103515245).wrapping_add(12345); // ❓ the program's generator (0x5792F0) is not read
        ((self.seed >> 8) & 0xFFFF) as f32 / 65536.0
    }

    fn start(&mut self, how: i32) {
        self.active = true;
        self.mode = how;
        self.at_end = false;
        match self.kind {
            TransitionKind::Color => {
                self.state = if how == MODE_IN { 1 } else { 0 };
                self.cover = if how == MODE_IN { 1.0 } else { 0.0 };
            }
            TransitionKind::Cross => {
                self.state = if how == MODE_IN { 1 } else { 0 };
                self.t = if how == MODE_OUT { 0.0 } else { 1.0 };
            }
            TransitionKind::Block => {
                self.state = if how == MODE_IN { 1 } else { 0 };
                if how != MODE_IN {
                    self.timers = vec![0.0; 32 * 24];
                    for r in 0..24 {
                        for c in 0..32 {
                            let delay = if self.slope >= 0.0 {
                                c as f32 / 32.0 * self.slope
                            } else {
                                (32 - c) as f32 / 32.0 * -self.slope
                            };
                            let random = self.random();
                            self.timers[r * 32 + c] = 1.0 + random * self.range + delay;
                        }
                    }
                    self.capture_wanted = true;
                } else {
                    self.timers.clear();
                }
            }
        }
    }

    /// `may_come_in`: whether, covered and waiting, the page is ready (Runtime::transition_ready). `shown`: whether the pages have
    /// been drawn since it started (Runtime::transition_shown); the cross and block ones hold that picture, so they are not out
    /// before it.
    fn step(&mut self, may_come_in: bool, shown: bool) {
        if !self.active {
            return;
        }
        if self.kind == TransitionKind::Color {
            if self.state == 0 {
                self.cover += self.stride;
                if self.cover > 1.0 {
                    self.cover = 1.0;
                    self.state = 1;
                }
            } else if self.state == 1 {
                if self.mode == MODE_OUT {
                    // stays covered: the scripts leave the project
                    self.active = false;
                    self.state = 3;
                } else if may_come_in {
                    self.state = 2;
                }
            } else if self.state == 2 {
                self.cover -= self.stride;
                if self.cover <= 0.0 {
                    self.cover = 0.0;
                    self.state = 3;
                    self.active = false;
                }
            }
            return;
        }
        if self.state == 0 {
            if shown {
                self.state = 1;
            }
        } else if self.state == 1 {
            if self.mode == MODE_OUT {
                self.active = false;
                self.state = 3;
            } else if may_come_in {
                self.state = 2;
            }
        } else if self.state == 2 && self.kind == TransitionKind::Cross {
            self.t -= self.stride;
            if self.t < 0.0 {
                self.t = 0.0;
                if self.at_end {
                    self.state = 3;
                    self.active = false;
                }
                self.at_end = true;
            }
        } else if self.state == 2 {
            let mut any = false;
            let stride = self.stride;
            for timer in self.timers.iter_mut() {
                if *timer > 0.0 {
                    *timer -= stride;
                    any = any || *timer > 0.0;
                }
            }
            if !any {
                self.state = 3;
                self.active = false;
                self.timers.clear();
            }
        }
    }
}

pub struct Transition {
    base: Object,
    st: RefCell<TransitionState>,
}

impl Heap for Transition {
    fn member(&self, vm: &mut Vm, this: &Value, name: &str) -> R<Option<Rc<dyn Reference>>> {
        self.base.member(vm, this, name)
    }
    fn describe(&self) -> String {
        self.base.describe()
    }
    fn clear(&self) {
        self.base.clear();
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// What a transition shows on top of the pages this picture.
#[derive(Clone, Debug)]
pub struct TransitionPicture {
    pub cover: f32,
    pub page_opacity: f32,
    pub page_scale: f32,
    pub blocks: Option<Vec<f32>>,
    pub capture: bool,
    // A cross transition's trail (0x2182E0), drawn while it runs (mRootWindow 0x234D60 turns it on with every picture): the picture
    // shown last drawn over the new one at `trail_ratio`, its source cut by `trail_diff` pixels a side, then black at 0.1. Going
    // out and waiting for the page (`frozen`) the pages are not drawn: the picture shown last is all there is, darkening and
    // softening picture by picture. A panIn waits covered (page_opacity 0).
    pub trail: bool,
    pub trail_black: bool,
    pub frozen: bool,
    pub trail_ratio: f32,
    pub trail_diff: f32,
}

impl Default for TransitionPicture {
    fn default() -> Self {
        TransitionPicture {
            cover: 0.0,
            page_opacity: 1.0,
            page_scale: 1.0,
            blocks: None,
            capture: false,
            trail: false,
            trail_black: false,
            frozen: false,
            trail_ratio: 0.0,
            trail_diff: 0.0,
        }
    }
}

fn transition_of(v: &Value) -> Option<&Transition> {
    v.object_as::<Transition>()
}

/// A transition's cover of the page: 0 none, 1 whole.
pub fn transition_cover(transition: &Value) -> f32 {
    transition_of(transition).map_or(0.0, |t| {
        let s = t.st.borrow();
        if s.kind == TransitionKind::Color { clamp(s.cover, 0.0, 1.0) } else { 0.0 }
    })
}

pub fn transition_picture(transition: &Value) -> TransitionPicture {
    let mut p = TransitionPicture::default();
    let Some(t) = transition_of(transition) else { return p };
    let mut s = t.st.borrow_mut();
    if !s.active {
        return p;
    }
    if s.kind == TransitionKind::Color {
        p.cover = clamp(s.cover, 0.0, 1.0);
    } else if s.kind == TransitionKind::Cross && s.state <= 2 {
        if s.state == 2 {
            p.page_opacity = clamp(1.0 - s.t, 0.0, 1.0);
            p.page_scale = clamp(1.0 + s.t * s.t, 1.0, 2.0);
        } else if s.mode == MODE_IN {
            p.page_opacity = 0.0; // panIn: covered from the start, no page shown before it to hold
        } else {
            p.frozen = s.ty != 0.0;
        }
        if s.ty != 0.0 {
            p.trail = true;
            p.trail_ratio = clamp(s.magnify_ratio, 0.0, 1.0);
            p.trail_diff = s.magnify_diff;
            p.trail_black = s.with_black != 0.0;
        }
    } else if s.kind == TransitionKind::Block {
        p.blocks = Some(s.timers.clone());
        p.capture = s.capture_wanted;
        s.capture_wanted = false;
    }
    p
}

/// The transition's phase: 0 going out, 1 out, 2 coming in; -1 when it is not running.
pub fn transition_phase(transition: &Value) -> i32 {
    transition_of(transition).map_or(-1, |t| {
        let s = t.st.borrow();
        if s.active { s.state } else { -1 }
    })
}

pub fn transition_holds_pages(transition: &Value, ready: bool) -> bool {
    transition_of(transition).is_some_and(|t| {
        let s = t.st.borrow();
        s.active && s.state == 1 && !ready
    })
}

pub fn transition_defers_focus(transition: &Value) -> bool {
    transition_of(transition).is_some_and(|t| {
        let s = t.st.borrow();
        s.active && s.kind == TransitionKind::Cross && s.state <= 2
    })
}

/// A page has been opened (mRootWindow's start, Prologue 0x22FB04 -> 0x24AF40): a panOut that covered ends.
pub fn transition_page_opened(transition: &Value) {
    if let Some(t) = transition_of(transition) {
        let mut s = t.st.borrow_mut();
        if s.mode == MODE_OUT && s.state != 0 {
            s.active = false;
            s.state = 3;
            s.cover = 0.0;
        }
    }
}

pub fn step_transition(transition: &Value, may_come_in: bool, shown: bool) {
    if let Some(t) = transition_of(transition) {
        t.st.borrow_mut().step(may_come_in, shown);
    }
}

// ---------------------------------------------------------------------------------------------
// Watchers
// ---------------------------------------------------------------------------------------------

/// MScriptWatcher(context, function) (Prologue's: (context, module, function's name)): the function is called every `interval`
/// frames while the watcher is appended; `count` is how often it has been.
pub struct Watcher {
    base: Object,
    function: RefCell<Value>,
    context: RefCell<Value>,
    interval: Cell<i32>,
    frames: Cell<i32>,
    count: Cell<i32>,
    queued: Cell<bool>,
}

impl Heap for Watcher {
    fn member(&self, vm: &mut Vm, this: &Value, name: &str) -> R<Option<Rc<dyn Reference>>> {
        self.base.member(vm, this, name)
    }
    fn describe(&self) -> String {
        self.base.describe()
    }
    fn clear(&self) {
        self.base.clear();
        *self.function.borrow_mut() = Value::Nil;
        *self.context.borrow_mut() = Value::Nil;
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A watcher's frame: true when its function is due.
pub fn step_watcher(o: &dyn Heap) -> bool {
    let Some(w) = o.as_any().downcast_ref::<Watcher>() else { return false };
    if w.queued.get() {
        return false;
    }
    w.frames.set(w.frames.get() + 1);
    if w.frames.get() < w.interval.get().max(1) {
        return false;
    }
    w.frames.set(0);
    w.queued.set(true); // one call at a time: the next is counted from when this one was made
    true
}

/// A due watcher's function and its argument.
pub fn watcher_call(o: &dyn Heap) -> Option<(Value, Value)> {
    let w = o.as_any().downcast_ref::<Watcher>()?;
    Some((w.function.borrow().clone(), w.context.borrow().clone()))
}

/// Counts a watcher's call once it is made.
pub fn watcher_called(o: &dyn Heap) {
    if let Some(w) = o.as_any().downcast_ref::<Watcher>() {
        w.queued.set(false);
        w.count.set(w.count.get() + 1);
    }
}

// ---------------------------------------------------------------------------------------------
// The widget's side and the program's names
// ---------------------------------------------------------------------------------------------

/// `widget.actor = actor` (nil, or what is not an actor, takes it away).
pub fn attach_actor(w: &W, value: &Value) {
    let actor = value.heap().filter(|h| h.as_any().is::<Actor>());
    *w.actor.borrow_mut() = actor.clone();
    let Some(h) = actor else { return };
    if let Some(a) = h.as_any().downcast_ref::<Actor>() {
        *a.widget.borrow_mut() = Rc::downgrade(w);
        a.kind.borrow_mut().attached(w);
    }
    if let Some(hooks) = w.hooks() {
        hooks.track_actor(h);
    }
}

/// One frame of an actor, while it is its widget's.
pub fn step_actor(vm: &mut Vm, actor: &dyn Heap) {
    let Some(a) = actor.as_any().downcast_ref::<Actor>() else { return };
    let Some(w) = a.widget() else { return };
    let mine = w
        .actor
        .borrow()
        .as_ref()
        .is_some_and(|x| std::ptr::eq(Rc::as_ptr(x) as *const u8, a as *const Actor as *const u8));
    if mine {
        let mut k = a.kind.borrow_mut();
        k.step(vm, &Some(w));
    }
}

/// Defines the program's actors, transitions and the watcher in the module `menu`.
pub fn install_actor_natives(rt: Weak<dyn RuntimeHooks>, menu: &Module) {
    menu.define(
        "MFadeActor",
        Vm::native("MFadeActor", |_, _, a| {
            let w = first_widget(a);
            let mut f = Fade::new();
            f.source = arg_number(a, 1, 1.0);
            f.destination = arg_number(a, 2, 0.0);
            // As the program's constructor leaves it: at the destination, coming in.
            f.out = true;
            f.warp(&w);
            f.out = false;
            let act = make("MFadeActor", f, &w, false);
            common_methods(&act);
            method::<Fade>(&act, "warp", |k, w| k.warp(w));
            number_field::<Fade, f32>(&act, "slope", |k| &mut k.slope);
            custom::<Fade>(&act, "velocity", |k| Value::Float(k.velocity), |k, _, v| k.velocity = v.as_float().abs());
            custom::<Fade>(
                &act,
                "period",
                |k| Value::Float((k.destination - k.source).abs() / max2(k.velocity * 60.0, 1e-6)),
                |k, _, v| {
                    let seconds = if v.as_float() <= 0.0 { 1.0 } else { v.as_float() };
                    k.velocity = (k.destination - k.source).abs() / (seconds * 60.0);
                },
            );
            custom::<Fade>(
                &act,
                "over",
                |k| Value::Float(k.src_over),
                |k, _, v| {
                    k.src_over = v.as_float();
                    k.dest_over = v.as_float();
                },
            );
            number_field::<Fade, f32>(&act, "src_over", |k| &mut k.src_over);
            number_field::<Fade, f32>(&act, "dest_over", |k| &mut k.dest_over);
            custom::<Fade>(
                &act,
                "out",
                |k| Value::Int(k.out as i32),
                |k, _, v| {
                    k.out = v.truthy();
                    k.done = false;
                },
            );
            flag_field::<Fade>(&act, "repeat", |k| &mut k.repeat);
            Ok(actor_value(act))
        }),
    );

    menu.define(
        "MMoveActor",
        Vm::native("MMoveActor", |_, _, a| {
            let w = first_widget(a);
            let at = w.as_ref().and_then(|w| w.data.borrow().rect("geometry")).unwrap_or_default();
            let mut m = Move {
                source: [0.0, 0.0, 1.0, 1.0],
                destination: [0.0, 0.0, 1.0, 1.0],
                now: [0.0, 0.0, 1.0, 1.0],
                ratio: 0.2,
                out: false,
                repeat: false,
                linear: false,
                flip: false,
            };
            m.source[0] = at.x;
            m.now[0] = at.x;
            m.source[1] = at.y;
            m.now[1] = at.y;
            m.destination[0] = arg_number(a, 1, at.x);
            m.destination[1] = arg_number(a, 2, at.y);
            m.destination[2] = arg_number(a, 3, 1.0);
            m.destination[3] = m.destination[2];
            let act = make("MMoveActor", m, &w, false);
            common_methods(&act);
            method::<Move>(&act, "warp", |k, w| k.warp(w));
            method::<Move>(&act, "doFlip", |k, _| k.out = !k.out);
            number_field::<Move, f32>(&act, "destinationX", |k| &mut k.destination[0]);
            number_field::<Move, f32>(&act, "destinationY", |k| &mut k.destination[1]);
            number_field::<Move, f32>(&act, "ratio", |k| &mut k.ratio);
            flag_field::<Move>(&act, "out", |k| &mut k.out);
            flag_field::<Move>(&act, "repeat", |k| &mut k.repeat);
            flag_field::<Move>(&act, "linear", |k| &mut k.linear);
            flag_field::<Move>(&act, "flip", |k| &mut k.flip);
            Ok(actor_value(act))
        }),
    );

    menu.define(
        "MBlinkActor",
        Vm::native("MBlinkActor", |_, _, a| {
            let w = first_widget(a);
            let b = Blink {
                phase: 0.0,
                stride: 1.0 / 30.0,
                destination: 1.0,
                source: 0.0,
                flick: 0.0,
                shown_before: w.as_ref().map_or(1.0, |w| own_alpha(w)),
                cycles: 0,
                repeat: true,
                reverse_phase: false,
                wave_form: false,
            };
            let act = make("MBlinkActor", b, &w, false);
            common_methods(&act);
            flag_field::<Blink>(&act, "repeat", |k| &mut k.repeat);
            flag_field::<Blink>(&act, "reverse_phase", |k| &mut k.reverse_phase);
            flag_field::<Blink>(&act, "wave_form", |k| &mut k.wave_form);
            custom::<Blink>(
                &act,
                "period",
                |k| Value::Float((k.destination - k.source) / max2(k.stride * 60.0, 1e-6)),
                |k, w, v| k.set_period(v.as_float(), w),
            );
            number_field::<Blink, f32>(&act, "destination", |k| &mut k.destination);
            number_field::<Blink, f32>(&act, "source", |k| &mut k.source);
            number_field::<Blink, f32>(&act, "flick", |k| &mut k.flick);
            Ok(actor_value(act))
        }),
    );

    menu.define(
        "MRotateActor",
        Vm::native("MRotateActor", |_, _, a| {
            let w = first_widget(a);
            let r = Rotate {
                source: 0.0,
                destination: arg_number(a, 1, 0.0),
                angle: 0.0,
                velocity: 360.0,
                ratio: 0.2,
                out: false,
                cw: arg_number(a, 2, 1.0) != 0.0,
                by_velocity: false,
                repeat: false,
                flip: true,
            };
            let act = make("MRotateActor", r, &w, false);
            common_methods(&act);
            method::<Rotate>(&act, "warp", |k, w| k.warp(w));
            method::<Rotate>(&act, "doFlip", |k, _| {
                k.out = !k.out;
                k.cw = !k.cw;
            });
            number_field::<Rotate, f32>(&act, "destination", |k| &mut k.destination);
            custom::<Rotate>(
                &act,
                "velocity",
                |k| Value::Float(k.velocity),
                |k, _, v| {
                    k.velocity = v.as_float();
                    k.by_velocity = true;
                },
            );
            custom::<Rotate>(
                &act,
                "ratio",
                |k| Value::Float(k.ratio),
                |k, _, v| {
                    k.ratio = v.as_float();
                    k.by_velocity = false;
                },
            );
            flag_field::<Rotate>(&act, "out", |k| &mut k.out);
            flag_field::<Rotate>(&act, "cw", |k| &mut k.cw);
            flag_field::<Rotate>(&act, "repeat", |k| &mut k.repeat);
            flag_field::<Rotate>(&act, "flip", |k| &mut k.flip);
            Ok(actor_value(act))
        }),
    );

    let hooks = rt.clone();
    menu.define(
        "MChaseActor",
        Vm::native("MChaseActor", move |_, _, a| {
            let w = first_widget(a);
            let mut c = Chase {
                base_x: 0.0,
                base_y: 0.0,
                range_x: 0.0,
                range_y: 16.0,
                stride: 8.5,
                phase: 0,
                stopped: true,
                follows: false,
                floating: true,
                ratio: 0.3,
                wait: 60.0,
                clock: 0.0,
                told: Weak::new(),
            };
            if let Some(w) = &w {
                c.attached(w);
            }
            let prologue = w.as_ref().and_then(|w| w.hooks()).is_some_and(|h| h.is_prologue());
            let _ = &hooks;
            if prologue {
                c.follows = true;
                c.range_x = 16.0;
                c.stride = 6.0;
            }
            let follows = c.follows;
            let act = make("MChaseActor", c, &w, false);
            if follows {
                number_field::<Chase, f32>(&act, "ratio", |k| &mut k.ratio);
                flag_field::<Chase>(&act, "floating", |k| &mut k.floating);
                custom::<Chase>(
                    &act,
                    "floating_wait",
                    |k| Value::Float(k.wait / 60.0),
                    |k, _, v| k.wait = v.as_float() * 60.0,
                );
            }
            common_methods(&act);
            method::<Chase>(&act, "doStart", |k, _| {
                k.stopped = false;
                k.phase = 0;
            });
            method::<Chase>(&act, "doStop", |k, _| {
                k.stopped = true;
                k.phase = 0;
            });
            custom::<Chase>(
                &act,
                "period",
                |k| Value::Float(360.0 / max2(k.stride * 60.0, 1e-3)),
                |k, _, v| k.stride = 360.0 / max2(v.as_float() * 60.0, 1e-3),
            );
            number_field::<Chase, f32>(&act, "floating_range_x", |k| &mut k.range_x);
            number_field::<Chase, f32>(&act, "floating_range_y", |k| &mut k.range_y);
            if !follows {
                act.base.set("floating_wait", Value::Int(0));
            }
            Ok(actor_value(act))
        }),
    );

    menu.define(
        "MAnchorActor",
        Vm::native("MAnchorActor", |_, _, a| {
            let w = first_widget(a);
            let anchor = if a.len() > 1 { widget_of(&a[1]) } else { None };
            let mut k = Anchor {
                anchor: anchor.as_ref().map(Rc::downgrade).unwrap_or_default(),
                dx: 0.0,
                dy: 0.0,
                follow_x: arg_number(a, 2, 0.0) != 0.0,
                follow_y: arg_number(a, 3, 0.0) != 0.0,
            };
            if let (Some(w), Some(anchor)) = (&w, &anchor) {
                let (at, to) = (rect_of(w), rect_of(anchor));
                k.dx = at.x - to.x;
                k.dy = at.y - to.y;
            }
            let act = make("MAnchorActor", k, &w, false);
            common_methods(&act);
            Ok(actor_value(act))
        }),
    );

    menu.define(
        "MMagnifyActor",
        Vm::native("MMagnifyActor", |_, _, a| {
            let w = first_widget(a);
            let k = Magnify { home: Rect::default(), s: 1.0, stride: 1.0 / 60.0, repeat: false, reverse_phase: false };
            let act = make("MMagnifyActor", k, &w, true);
            common_methods(&act);
            flag_field::<Magnify>(&act, "repeat", |k| &mut k.repeat);
            flag_field::<Magnify>(&act, "reverse_phase", |k| &mut k.reverse_phase);
            // The script's setter passes 1 for any period but 0 (0x2B9DB0): one second.
            custom::<Magnify>(
                &act,
                "period",
                |k| Value::Float((1.0 / 60.0) / k.stride),
                |k, _, v| k.stride = (1.0 / 60.0) / if v.as_float() != 0.0 { 1.0 } else { 1e-3 },
            );
            Ok(actor_value(act))
        }),
    );

    menu.define(
        "MButtonActor",
        Vm::native("MButtonActor", |_, _, a| {
            let w = first_widget(a);
            let k = ButtonPulse { home: Rect::default(), active_alpha: 1.0, t: 0.0, stride: 1.0 / 30.0 };
            let act = make("MButtonActor", k, &w, true);
            common_methods(&act);
            custom::<ButtonPulse>(
                &act,
                "period",
                |k| Value::Float((1.0 / 60.0) / k.stride),
                |k, _, v| k.stride = (1.0 / 60.0) / max2(v.as_float(), 1e-3),
            );
            Ok(actor_value(act))
        }),
    );

    menu.define(
        "MTextActor",
        Vm::native("MTextActor", |_, _, a| {
            let w = first_widget(a);
            let k = TextReveal { start_point: 0, end_point: 0, length: 0, whole: Vec::new() };
            let act = make("MTextActor", k, &w, true);
            common_methods(&act);
            number_field::<TextReveal, i32>(&act, "start_point", |k| &mut k.start_point);
            number_field::<TextReveal, i32>(&act, "end_point", |k| &mut k.end_point);
            Ok(actor_value(act))
        }),
    );

    let hooks = rt.clone();
    menu.define(
        "MSwitchActor",
        Vm::native("MSwitchActor", move |_, _, a| {
            let w = first_widget(a);
            let colors = hooks.upgrade().and_then(|h| h.switch_colors());
            let k = SwitchPush { home: Rect::default(), t: 0.0, stride: 0.1, period: 0.0, blink: 0, colors };
            let act = make("MSwitchActor", k, &w, true);
            common_methods(&act);
            method::<SwitchPush>(&act, "start", |k, _| k.stride = 0.1);
            method::<SwitchPush>(&act, "end", |k, _| k.stride = -0.1);
            method::<SwitchPush>(&act, "warp", |k, _| k.t = 1.0);
            number_field::<SwitchPush, f32>(&act, "period", |k| &mut k.period);
            Ok(actor_value(act))
        }),
    );

    // The transitions: period gives the step a picture, 1 / (period x 60) (colour 1/15, cross 1/30, block 2/15 when not set).
    for name in ["MColorTransition", "MCrossTransition", "MBlockTransition"] {
        menu.define(
            name,
            Vm::native(name, move |_, _, _| {
                let kind = match name {
                    "MCrossTransition" => TransitionKind::Cross,
                    "MBlockTransition" => TransitionKind::Block,
                    _ => TransitionKind::Color,
                };
                let st = TransitionState {
                    kind,
                    mode: MODE_NONE,
                    state: 3,
                    active: false,
                    cover: 0.0,
                    stride: match kind {
                        TransitionKind::Cross => 1.0 / 30.0,
                        TransitionKind::Block => 2.0 / 15.0,
                        TransitionKind::Color => 1.0 / 15.0,
                    },
                    t: 0.0,
                    at_end: false,
                    range: 0.125,
                    slope: 2.0,
                    ty: 1.0,
                    magnify_ratio: 0.5,
                    magnify_diff: 0.0,
                    with_black: 1.0,
                    timers: Vec::new(),
                    capture_wanted: false,
                    seed: 0x12345678,
                };
                let t = Rc::new(Transition {
                    base: Object { label: name.to_string(), fields: RefCell::new(BTreeMap::new()) },
                    st: RefCell::new(st),
                });
                let start = |mode: i32| {
                    let weak = Rc::downgrade(&t);
                    move |_: &mut Vm, _: &Value, _: Args| {
                        if let Some(t) = weak.upgrade() {
                            t.st.borrow_mut().start(mode);
                        }
                        Ok(Value::Nil)
                    }
                };
                t.base.method("panOut", start(MODE_OUT));
                t.base.method("panIn", start(MODE_IN));
                t.base.method("panOutIn", start(2));
                let wait_while = |in_state: fn(i32) -> bool| {
                    let weak = Rc::downgrade(&t);
                    move |vm: &mut Vm, _: &Value, _: Args| {
                        if let Some(t) = weak.upgrade() {
                            let (active, state) = {
                                let s = t.st.borrow();
                                (s.active, s.state)
                            };
                            if active && in_state(state) {
                                let weak = weak.clone();
                                vm.wait(
                                    Box::new(move || {
                                        weak.upgrade().is_none_or(|t| {
                                            let s = t.st.borrow();
                                            !s.active || !in_state(s.state)
                                        })
                                    }),
                                    None,
                                )?;
                            }
                        }
                        Ok(Value::Nil)
                    }
                };
                t.base.method("syncOut", wait_while(|s| s == 0));
                t.base.method("syncWait", wait_while(|s| s == 1));
                t.base.method("syncIn", wait_while(|s| s == 1 || s == 2));
                let (r, wr) = (Rc::downgrade(&t), Rc::downgrade(&t));
                t.base.property(
                    "period",
                    move || Value::Float(r.upgrade().map_or(0.0, |t| 1.0 / max2(t.st.borrow().stride * 60.0, 1e-6))),
                    Some(Box::new(move |_, v| {
                        if let Some(t) = wr.upgrade() {
                            t.st.borrow_mut().stride = 1.0 / max2(v.as_float() * 60.0, 1e-3);
                        }
                    })),
                );
                fn field(t: &Rc<Transition>, name: &str, get: fn(&mut TransitionState) -> &mut f32) {
                    let (r, w) = (Rc::downgrade(t), Rc::downgrade(t));
                    t.base.property(
                        name,
                        move || Value::Float(r.upgrade().map_or(0.0, |t| *get(&mut t.st.borrow_mut()))),
                        Some(Box::new(move |_, v| {
                            if v.is_number()
                                && let Some(t) = w.upgrade()
                            {
                                *get(&mut t.st.borrow_mut()) = v.as_float();
                            }
                        })),
                    );
                }
                field(&t, "range", |s| &mut s.range);
                field(&t, "slope", |s| &mut s.slope);
                // The cross transition's type and trail (defaults of 0x289888; no script sets them).
                let (r, wr) = (Rc::downgrade(&t), Rc::downgrade(&t));
                t.base.property(
                    "type",
                    move || {
                        Value::string(if r.upgrade().is_some_and(|t| t.st.borrow().ty != 0.0) {
                            "opacity"
                        } else {
                            "capture"
                        })
                    },
                    Some(Box::new(move |_, v| {
                        if let Some(t) = wr.upgrade() {
                            t.st.borrow_mut().ty = match v {
                                Value::Str(s) => {
                                    if s.as_str() == "capture" {
                                        0.0
                                    } else {
                                        1.0
                                    }
                                }
                                _ => v.as_float(),
                            };
                        }
                    })),
                );
                field(&t, "magnify_ratio", |s| &mut s.magnify_ratio);
                field(&t, "magnify_diff", |s| &mut s.magnify_diff);
                field(&t, "with_black", |s| &mut s.with_black);
                Ok(Value::Object(t))
            }),
        );
    }

    let hooks = rt;
    menu.define(
        "MScriptWatcher",
        Vm::native("MScriptWatcher", move |vm, _, a| {
            let context = a.first().cloned().unwrap_or(Value::Nil);
            let mut function = a.get(1).cloned().unwrap_or(Value::Nil);
            // Prologue's scripts name the function by its module and name: (context, module, "onCheck").
            if a.len() > 2
                && let Value::Str(name) = &a[2]
            {
                function = vm.attribute(&a[1], name)?;
            }
            let w = Rc::new(Watcher {
                base: Object { label: "MScriptWatcher".into(), fields: RefCell::new(BTreeMap::new()) },
                function: RefCell::new(function),
                context: RefCell::new(context),
                interval: Cell::new(1),
                frames: Cell::new(0),
                count: Cell::new(0),
                queued: Cell::new(false),
            });
            fn cell(w: &Rc<Watcher>, name: &str, get: fn(&Watcher) -> &Cell<i32>) {
                let (r, wr) = (Rc::downgrade(w), Rc::downgrade(w));
                w.base.property(
                    name,
                    move || Value::Float(r.upgrade().map_or(0.0, |w| get(&w).get() as f32)),
                    Some(Box::new(move |_, v| {
                        if v.is_number()
                            && let Some(w) = wr.upgrade()
                        {
                            get(&w).set(v.as_float() as i32);
                        }
                    })),
                );
            }
            cell(&w, "interval", |w| &w.interval);
            cell(&w, "count", |w| &w.count);
            let (weak, h) = (Rc::downgrade(&w), hooks.clone());
            w.base.method("append", move |_, _, _| {
                if let Some(s) = weak.upgrade() {
                    s.frames.set(0);
                    if let Some(h) = h.upgrade() {
                        h.add_watcher(s);
                    }
                }
                Ok(Value::Nil)
            });
            let (weak, h) = (Rc::downgrade(&w), hooks.clone());
            w.base.method("remove", move |_, _, _| {
                if let (Some(s), Some(h)) = (weak.upgrade(), h.upgrade()) {
                    h.remove_watcher(&*s);
                }
                Ok(Value::Nil)
            });
            Ok(Value::Object(w))
        }),
    );
    let _ = widget_value;
}
