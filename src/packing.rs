// Translated from GT4 Revisited src/gt4r/menu/packing.cpp
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).
//
// The original works on its `LiveWidget` (a widget as the scripts see it), which is the menu runtime and is not translated
// yet. What packing needs of it is the small trait `PackHost`: the layout data of a widget, its children and its parent, and
// setting a number property. `PackTree` is a host made of a layout alone, which is all a page that is only drawn needs; the
// runtime's widget will be another.

//! The boxes' packing as the program runs it every picture (GT4 Revisited `docs/formats/menu.md`, "Boxes"): the size request
//! bottom up (part of a composite's update, slot 96), the allocation top down (part of its draw, slot 97).
//!
//! A widget takes part in its box's packing when it is no face ([`Widget::is_face`]), is visible and its `packing` equals the
//! box's. Four kinds of box place their children: HBox / VBox in a line (mDBox), FBox each by itself in the box (also a page,
//! a ScaleBar, an OptionMenu, a SliderBar), MBox in a grid of `column` columns; any other composite only gives each child the
//! size it asks for. Faces keep their rectangle as fractions of their parent's, so they follow a box that grows.

use crate::layout::Widget;
use std::collections::BTreeMap;

/// Which program's rules the boxes follow.
///
/// `Retail` is the C++ port's: a line box (HBox, VBox) or a grid (MBox) packs its children whether or not the box has
/// `packing` set, as long as its children's `packing` equals its own. That reproduces the retail layouts.
///
/// `Beta` is the rule the Online Public Beta's program, which Spec II is built on, follows as far as its layouts show: such a
/// box packs only when it has `packing` set. Without it, the Spec II layouts keep each child where the file puts it. On Spec II
/// 1.10 this takes the widgets that land away from their saved place from 160 to 14 in the four projects the test reads
/// (`tests/packing.rs`); the 14 left are dialogs that look to depend on a measured text (not proven). It is a reading of what the layouts do, not of the
/// program's code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rules {
    Retail,
    Beta,
}

/// What packing needs of a widget tree. `Id` names a widget in it.
pub trait PackHost {
    type Id: Copy + Ord;
    /// The widget's type and properties (its children are asked of `children`).
    fn widget(&self, id: Self::Id) -> &Widget;
    fn children(&self, id: Self::Id) -> Vec<Self::Id>;
    fn parent(&self, id: Self::Id) -> Option<Self::Id>;
    /// A number property set (`x`, `y`, `w`, `h` set the geometry).
    fn set_number(&mut self, id: Self::Id, name: &str, value: f32);
    /// The size a text face measures (the font's job; none yet).
    fn measure_text(&self, _id: Self::Id) -> (f32, f32) {
        (0.0, 0.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Box4 {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BoxKind {
    None,
    Line,
    Free,
    Grid,
}

/// C++'s std::max on floats.
fn fmax(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

fn kind_of(w: &Widget, rules: Rules) -> BoxKind {
    if rules == Rules::Beta && matches!(w.ty.as_str(), "HBox" | "VBox" | "MBox") && !packing(w) {
        return BoxKind::None;
    }
    match w.ty.as_str() {
        "HBox" | "VBox" => BoxKind::Line,
        "FBox" | "RootWindow" | "ScaleBar" | "OptionMenu" | "SliderBar" => BoxKind::Free,
        "MBox" => BoxKind::Grid,
        _ => BoxKind::None,
    }
}

fn packing(w: &Widget) -> bool {
    w.number("packing", 0.0) != 0.0
}

fn takes_part(box_: &Widget, c: &Widget) -> bool {
    !c.is_face() && c.visible() && packing(box_) == packing(c)
}

fn num(w: &Widget, name: &str, fallback: f32) -> f32 {
    if w.has(name) { w.number(name, 0.0) } else { fallback }
}

fn flag(w: &Widget, a: &str, b: &str) -> bool {
    num(w, a, 0.0) != 0.0 || num(w, b, 0.0) != 0.0
}

/// A widget's rectangle; without one, the prototype's size (the disc's script/Prototypes.mwidget: a page 640 x 480, a window
/// 128 x 128).
fn rect_of(w: &Widget) -> Box4 {
    if let Some(g) = w.rect("geometry") {
        return Box4 { x: g.x, y: g.y, w: g.w, h: g.h };
    }
    match w.ty.as_str() {
        "RootWindow" | "Project" => Box4 { x: 0.0, y: 0.0, w: 640.0, h: 480.0 },
        "ColorWindow" => Box4 { x: 0.0, y: 0.0, w: 100.0, h: 100.0 },
        _ if w.is_face() => Box4::default(),
        _ => Box4 { x: 0.0, y: 0.0, w: 128.0, h: 128.0 },
    }
}

struct Pads {
    l: f32,
    r: f32,
    t: f32,
    b: f32,
}

/// `border_width` sets both pads of its axis; a `pad_*` its own side.
fn pads_of(w: &Widget) -> Pads {
    let bw = num(w, "border_width", 0.0);
    let bh = num(w, "border_height", 0.0);
    Pads {
        l: num(w, "pad_left", bw),
        r: num(w, "pad_right", bw),
        t: num(w, "pad_top", bh),
        b: num(w, "pad_bottom", bh),
    }
}

#[derive(Clone, Copy, Default)]
struct LineInfo {
    count: i32,
    expanding: i32,
}

struct Packer<'a, H: PackHost> {
    host: &'a mut H,
    rules: Rules,
    /// A widget's asked size (its +0x4C, +0x50).
    request: BTreeMap<H::Id, Box4>,
    lines: BTreeMap<H::Id, LineInfo>,
}

impl<H: PackHost> Packer<'_, H> {
    fn w(&self, id: H::Id) -> &Widget {
        self.host.widget(id)
    }

    fn requested(&self, id: H::Id) -> Box4 {
        self.request.get(&id).copied().unwrap_or_default()
    }

    /// A widget's rectangle set; nothing is done when it already is that.
    fn put(&mut self, id: H::Id, b: Box4) {
        if let Some(g) = self.w(id).rect("geometry")
            && g.x == b.x
            && g.y == b.y
            && g.w == b.w
            && g.h == b.h
        {
            return;
        }
        self.host.set_number(id, "x", b.x);
        self.host.set_number(id, "y", b.y);
        self.host.set_number(id, "w", b.w);
        self.host.set_number(id, "h", b.h);
    }

    /// A face follows its parent's size: its rectangle scales when the parent's changes (the program keeps it as fractions of
    /// the parent, 0x268478, and multiplies them by the parent's size whenever the rectangle is read, 0x25B578).
    fn follow(&mut self, c: H::Id, parent: H::Id) {
        let cw = self.w(c);
        if !cw.is_face() || cw.rect("geometry").is_none() {
            return;
        }
        let pb = rect_of(self.w(parent));
        if !cw.has("pack_pw") {
            self.host.set_number(c, "pack_pw", pb.w);
            self.host.set_number(c, "pack_ph", pb.h);
            return;
        }
        let ow = cw.number("pack_pw", 0.0);
        let oh = cw.number("pack_ph", 0.0);
        if ow == pb.w && oh == pb.h {
            return;
        }
        let mut b = rect_of(cw);
        if ow > 0.0 {
            b.x *= pb.w / ow;
            b.w *= pb.w / ow;
        }
        if oh > 0.0 {
            b.y *= pb.h / oh;
            b.h *= pb.h / oh;
        }
        self.put(c, b);
        self.host.set_number(c, "pack_pw", pb.w);
        self.host.set_number(c, "pack_ph", pb.h);
    }

    /// The size a widget of the Beta's layouts was made with (what it asks for when nothing in it packs): noted at the first
    /// request, as packing changes the rectangle itself.
    fn made_size(&mut self, id: H::Id) -> Box4 {
        if !self.w(id).has("pack_ow") {
            let b = rect_of(self.w(id));
            self.host.set_number(id, "pack_ow", b.w);
            self.host.set_number(id, "pack_oh", b.h);
        }
        Box4 { x: 0.0, y: 0.0, w: self.w(id).number("pack_ow", 0.0), h: self.w(id).number("pack_oh", 0.0) }
    }

    /// What a child asks of its box (0x263B80): its size, or with `packing` its request on the axes it allocates
    /// (`pack_allocate_x/y`, on by default), at least its minimum.
    fn asked(&self, c: H::Id) -> Box4 {
        let cw = self.w(c);
        let mut b = rect_of(cw);
        if packing(cw) {
            let r = self.requested(c);
            if num(cw, "pack_allocate_x", 1.0) != 0.0 {
                b.w = r.w;
            }
            if num(cw, "pack_allocate_y", 1.0) != 0.0 {
                b.h = r.h;
            }
            b.w = fmax(b.w, num(cw, "minimum_width", 0.0));
            b.h = fmax(b.h, num(cw, "minimum_height", 0.0));
        }
        b
    }

    /// The size request, bottom up.
    fn update(&mut self, id: H::Id) {
        if self.w(id).ty == "TextFace" {
            let (tw, th) = self.host.measure_text(id);
            self.request.insert(id, Box4 { x: 0.0, y: 0.0, w: tw, h: th });
            return;
        }
        // A widget of the Beta's layouts that has nothing in it that packs asks for its own size.
        let own_size = num(self.w(id), "pack_beta", 0.0) != 0.0;
        let children = self.host.children(id);
        if children.is_empty() || !self.w(id).visible() {
            if own_size {
                let m = self.made_size(id);
                self.request.insert(id, m);
            }
            return;
        }
        for &c in &children {
            self.update(c);
        }
        let k = kind_of(self.w(id), self.rules);
        if k == BoxKind::None {
            if own_size {
                let m = self.made_size(id);
                self.request.insert(id, m);
            }
            return;
        }
        let p = pads_of(self.w(id));
        let mut r = self.request.get(&id).copied().unwrap_or_default();
        match k {
            BoxKind::Line => {
                let across = self.w(id).ty == "HBox";
                let (mut along, mut side) = (0.0f32, 0.0f32);
                let mut li = LineInfo::default();
                for &c in &children {
                    if !takes_part(self.w(id), self.w(c)) {
                        continue;
                    }
                    let a = self.asked(c);
                    if li.count != 0 {
                        along += num(self.w(id), "spacing", 0.0);
                    }
                    along += if across { a.w } else { a.h };
                    side = fmax(side, if across { a.h } else { a.w });
                    let cw = self.w(c);
                    li.expanding += if across {
                        flag(cw, "pack_expand_x", "x_expand")
                    } else {
                        flag(cw, "pack_expand_y", "y_expand")
                    } as i32;
                    li.count += 1;
                }
                self.lines.insert(id, li);
                if across {
                    r.w = along + p.l + p.r;
                    r.h = side + p.t + p.b;
                } else {
                    r.w = side + p.l + p.r;
                    r.h = along + p.t + p.b;
                }
                if li.count == 0 && num(self.w(id), "pack_beta", 0.0) != 0.0 {
                    r = self.made_size(id); // (a box of faces only: its own size)
                }
            }
            BoxKind::Free => {
                let (mut mw, mut mh) = (0.0f32, 0.0f32);
                for &c in &children {
                    if takes_part(self.w(id), self.w(c)) {
                        let a = self.asked(c);
                        mw = fmax(mw, a.w);
                        mh = fmax(mh, a.h);
                    }
                }
                r.w = mw + p.l + p.r;
                r.h = mh + p.t + p.b;
                if mw == 0.0 && mh == 0.0 && num(self.w(id), "pack_beta", 0.0) != 0.0 {
                    r = self.made_size(id); // (a box of faces only: its own size)
                }
            }
            _ => {
                let columns = num(self.w(id), "column", 2.0) as i32;
                let cs = num(self.w(id), "column_spacing", 0.0);
                let rs = num(self.w(id), "row_spacing", 0.0);
                let (mut n, mut rows) = (0i32, 0i32);
                let (mut row_w, mut row_h, mut max_w, mut total_h) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                for &c in &children {
                    if !takes_part(self.w(id), self.w(c)) {
                        continue;
                    }
                    let a = self.asked(c);
                    if n > 0 {
                        row_w += cs;
                    }
                    row_w += a.w;
                    row_h = fmax(row_h, a.h);
                    n += 1;
                    if n == columns {
                        max_w = fmax(max_w, row_w);
                        if rows > 0 {
                            total_h += rs;
                        }
                        total_h += row_h;
                        n = 0;
                        row_h = 0.0;
                        row_w = 0.0;
                        rows += 1;
                    }
                }
                if n > 0 {
                    max_w = fmax(max_w, row_w);
                    if rows > 0 {
                        total_h += rs;
                    }
                    total_h += row_h;
                }
                r.w = max_w + p.l + p.r;
                r.h = total_h + p.t + p.b;
            }
        }
        self.request.insert(id, r);
    }

    /// A child takes the size it asks for (0x263C40).
    fn take_request(&mut self, c: H::Id) {
        let cw = self.w(c);
        if cw.is_face() || !cw.visible() || !packing(cw) {
            return;
        }
        let mut b = rect_of(cw);
        let a = self.asked(c);
        b.w = a.w;
        b.h = a.h;
        self.put(c, b);
    }

    fn child_draw(&mut self, c: H::Id, parent: H::Id) {
        self.follow(c, parent);
        self.draw(c);
    }

    /// The allocation, top down.
    fn draw(&mut self, id: H::Id) {
        if !self.w(id).visible() {
            return;
        }
        let k = kind_of(self.w(id), self.rules);
        let me = rect_of(self.w(id));
        let r = self.requested(id);
        let p = pads_of(self.w(id));
        let children = self.host.children(id);
        match k {
            BoxKind::Line => {
                let across = self.w(id).ty == "HBox";
                let (ps, pe) = if across { (p.l, p.r) } else { (p.t, p.b) };
                let (cs, ce) = if across { (p.t, p.b) } else { (p.l, p.r) };
                let li = self.lines.get(&id).copied().unwrap_or_default();
                let extra = if li.expanding > 0 {
                    (if across { me.w } else { me.h } - if across { r.w } else { r.h }) / li.expanding as f32
                } else {
                    0.0
                };
                let room = if across { me.h } else { me.w } - (cs + ce);
                let gap = if li.count >= 2 { num(self.w(id), "spacing", 0.0) } else { 0.0 };
                let mut front = ps;
                let mut back = if across { me.w } else { me.h } - pe;
                for &c in &children {
                    self.take_request(c);
                    if takes_part(self.w(id), self.w(c)) {
                        let cb = rect_of(self.w(c));
                        let mut cm = if across { cb.w } else { cb.h };
                        let mut cc = if across { cb.h } else { cb.w };
                        let (mut om, mut oc) = (0.0f32, 0.0f32);
                        let slot;
                        let cw = self.w(c);
                        let ex_along = if across {
                            flag(cw, "pack_expand_x", "x_expand")
                        } else {
                            flag(cw, "pack_expand_y", "y_expand")
                        };
                        let fill_along =
                            if across { flag(cw, "pack_fill_x", "x_fill") } else { flag(cw, "pack_fill_y", "y_fill") };
                        let ex_cross = if across {
                            flag(cw, "pack_expand_y", "y_expand")
                        } else {
                            flag(cw, "pack_expand_x", "x_expand")
                        };
                        let fill_cross =
                            if across { flag(cw, "pack_fill_y", "y_fill") } else { flag(cw, "pack_fill_x", "x_fill") };
                        let from_end = num(cw, "pack_end", 0.0) != 0.0 || num(cw, "pack_reverse", 0.0) != 0.0;
                        if ex_along {
                            slot = cm + extra;
                            if fill_along {
                                cm += extra;
                            } else {
                                om = extra * 0.5;
                            }
                        } else {
                            slot = cm;
                        }
                        if ex_cross {
                            if fill_cross {
                                cc = room;
                            } else {
                                oc = (room - cc) * 0.5;
                            }
                        }
                        let pos;
                        if from_end {
                            pos = back - slot + om;
                            back -= slot + gap;
                        } else {
                            pos = front + om;
                            front += slot + gap;
                        }
                        if across {
                            self.put(c, Box4 { x: pos, y: cs + oc, w: fmax(cm, 0.0), h: fmax(cc, 0.0) });
                        } else {
                            self.put(c, Box4 { x: cs + oc, y: pos, w: fmax(cc, 0.0), h: fmax(cm, 0.0) });
                        }
                    }
                    self.child_draw(c, id);
                }
            }
            BoxKind::Free => {
                let ew = me.w - r.w;
                let eh = me.h - r.h;
                for &c in &children {
                    self.take_request(c);
                    if takes_part(self.w(id), self.w(c)) {
                        let mut b = rect_of(self.w(c));
                        let (mut ox, mut oy) = (0.0f32, 0.0f32);
                        let cw = self.w(c);
                        if flag(cw, "pack_expand_x", "x_expand") {
                            b.x = p.l;
                            if flag(cw, "pack_fill_x", "x_fill") {
                                b.w += ew;
                            } else {
                                ox = ew * 0.5;
                            }
                        }
                        if flag(cw, "pack_expand_y", "y_expand") {
                            b.y = p.t;
                            if flag(cw, "pack_fill_y", "y_fill") {
                                b.h += eh;
                            } else {
                                oy = eh * 0.5;
                            }
                        }
                        self.put(c, Box4 { x: b.x + ox, y: b.y + oy, w: fmax(b.w, 0.0), h: fmax(b.h, 0.0) });
                    }
                    self.child_draw(c, id);
                }
            }
            BoxKind::Grid => {
                let columns = num(self.w(id), "column", 2.0) as i32;
                let mut col_w: BTreeMap<i32, f32> = BTreeMap::new();
                let mut row_h: BTreeMap<i32, f32> = BTreeMap::new();
                let mut col_ex: BTreeMap<i32, bool> = BTreeMap::new();
                let mut row_ex: BTreeMap<i32, bool> = BTreeMap::new();
                let (mut col, mut row) = (0i32, 0i32);
                row_h.insert(0, 0.0);
                for &c in &children {
                    if !takes_part(self.w(id), self.w(c)) {
                        continue;
                    }
                    if col == columns {
                        row += 1;
                        row_h.insert(row, 0.0);
                        col = 0;
                    }
                    if row == 0 {
                        col_w.insert(col, 0.0);
                        col_ex.insert(col, false);
                    }
                    let a = self.asked(c);
                    let cw0 = col_w.get(&col).copied().unwrap_or(0.0);
                    col_w.insert(col, fmax(cw0, a.w));
                    let rh0 = row_h.get(&row).copied().unwrap_or(0.0);
                    row_h.insert(row, fmax(rh0, a.h));
                    let cw = self.w(c);
                    if flag(cw, "pack_expand_x", "x_expand") {
                        col_ex.insert(col, true);
                    }
                    if flag(cw, "pack_expand_y", "y_expand") {
                        row_ex.insert(row, true);
                    }
                    col += 1;
                }
                let rows = if col == columns { row + 1 } else { row }; // as the program counts them
                let (mut ncex, mut nrex) = (0i32, 0i32);
                for i in 0..col {
                    ncex += col_ex.get(&i).copied().unwrap_or(false) as i32;
                }
                for i in 0..rows {
                    nrex += row_ex.get(&i).copied().unwrap_or(false) as i32;
                }
                let ew = if ncex > 0 { (me.w - r.w) / ncex as f32 } else { 0.0 };
                let eh = if nrex > 0 { (me.h - r.h) / nrex as f32 } else { 0.0 };
                let cgap = if col >= 2 { num(self.w(id), "column_spacing", 0.0) } else { 0.0 };
                let rgap = if rows >= 2 { num(self.w(id), "row_spacing", 0.0) } else { 0.0 };
                let mut y = p.t;
                let mut front = p.l;
                let mut back = me.w - p.r;
                col = 0;
                row = 0;
                for &c in &children {
                    self.take_request(c);
                    if takes_part(self.w(id), self.w(c)) {
                        let cb = rect_of(self.w(c));
                        let (mut cw_, mut ch_) = (cb.w, cb.h);
                        let mut cellw = col_w.get(&col).copied().unwrap_or(0.0);
                        let mut cellh = row_h.get(&row).copied().unwrap_or(0.0);
                        let (mut ox, mut oy) = (0.0f32, 0.0f32);
                        let cw = self.w(c);
                        if col_ex.get(&col).copied().unwrap_or(false) {
                            cellw += ew;
                            if flag(cw, "pack_fill_x", "x_fill") {
                                cw_ = cellw;
                            } else {
                                ox = (cellw - cw_) * 0.5;
                            }
                        }
                        if row_ex.get(&row).copied().unwrap_or(false) {
                            cellh += eh;
                            if flag(cw, "pack_fill_y", "y_fill") {
                                ch_ = cellh;
                            } else {
                                oy = (cellh - ch_) * 0.5;
                            }
                        }
                        let from_end = num(cw, "pack_end", 0.0) != 0.0 || num(cw, "pack_reverse", 0.0) != 0.0;
                        let x;
                        if from_end {
                            x = back - cellw + ox;
                            back -= cellw + cgap;
                        } else {
                            x = front + ox;
                            front += cellw + cgap;
                        }
                        self.put(c, Box4 { x, y: y + oy, w: fmax(cw_, 0.0), h: fmax(ch_, 0.0) });
                        col += 1;
                        if col == columns {
                            back = me.w - p.r;
                            y += cellh + rgap;
                            col = 0;
                            front = p.l;
                            row += 1;
                        }
                    }
                    self.child_draw(c, id);
                }
            }
            BoxKind::None => {
                for &c in &children {
                    self.take_request(c);
                    self.child_draw(c, id);
                }
            }
        }
    }
}

/// The faces' fractions are of their parent's size as it was before any packing (the program's load, 0x268478): noted when
/// the page is made, before its scripts run; a copy of a widget keeps them.
pub fn note_face_sizes<H: PackHost>(host: &mut H, w: H::Id) {
    for c in host.children(w) {
        let face = host.widget(c);
        if face.is_face() && face.rect("geometry").is_some() && !face.has("pack_pw") {
            let pb = rect_of(host.widget(w));
            host.set_number(c, "pack_pw", pb.w);
            host.set_number(c, "pack_ph", pb.h);
        }
        note_face_sizes(host, c);
    }
}

/// A widget's size set: its faces (and theirs) take their share of it at once, so a script reads a face's new size on its
/// next line (the license page's information text: its box made as tall as the text, then the text's height read for how far
/// it scrolls).
pub fn faces_follow<H: PackHost>(host: &mut H, w: H::Id) {
    let mut p = Packer { host, rules: Rules::Retail, request: BTreeMap::new(), lines: BTreeMap::new() };
    p.faces_follow(w);
}

impl<H: PackHost> Packer<'_, H> {
    fn faces_follow(&mut self, w: H::Id) {
        for c in self.host.children(w) {
            if self.w(c).is_face() {
                self.follow(c, w);
                self.faces_follow(c);
            }
        }
    }
}

/// Packs a page by the retail rules, as the C++ port does: every box's request and allocation.
pub fn pack_page<H: PackHost>(host: &mut H, page: H::Id) {
    pack_page_with(host, page, Rules::Retail);
}

/// Packs a page by the given rules.
pub fn pack_page_with<H: PackHost>(host: &mut H, page: H::Id, rules: Rules) {
    note_face_sizes(host, page); // (widgets made since)
    let mut p = Packer { host, rules, request: BTreeMap::new(), lines: BTreeMap::new() };
    p.update(page);
    p.draw(page);
}

/// A host made of a layout alone: the widgets of a page as a tree, to be packed and read back.
pub struct PackTree {
    nodes: Vec<Node>,
}

struct Node {
    data: Widget,
    children: Vec<usize>,
    parent: Option<usize>,
}

impl Default for PackTree {
    fn default() -> Self {
        PackTree::new()
    }
}

impl PackTree {
    /// An empty tree; widgets are added with `add_node`.
    pub fn new() -> PackTree {
        PackTree { nodes: Vec::new() }
    }

    /// A widget's data (without its children) added under `parent`; its id (the first is the root, `0`).
    pub fn add_node(&mut self, data: Widget, parent: Option<usize>) -> usize {
        let id = self.nodes.len();
        self.nodes.push(Node { data, children: Vec::new(), parent });
        if let Some(p) = parent {
            self.nodes[p].children.push(id);
        }
        id
    }

    /// The widgets of `layout` (a page, or a project). The root is `0`.
    pub fn build(layout: &Widget) -> PackTree {
        let mut t = PackTree { nodes: Vec::new() };
        t.add(layout, None);
        t
    }

    fn add(&mut self, w: &Widget, parent: Option<usize>) -> usize {
        let id = self.nodes.len();
        // (a widget's data is its properties without the children)
        let mut data = Widget { ty: w.ty.clone(), properties: Vec::new() };
        data.properties.extend(w.properties.iter().filter(|p| p.name != "children").cloned());
        self.nodes.push(Node { data, children: Vec::new(), parent });
        for c in w.children() {
            let child = self.add(c, Some(id));
            self.nodes[id].children.push(child);
        }
        id
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The widget's own data, as packing left it.
    pub fn data(&self, id: usize) -> &Widget {
        &self.nodes[id].data
    }

    /// The size of the nearest parent that has a rectangle: what a widget without one fills.
    fn filled_size(&self, id: usize) -> (f32, f32) {
        let mut up = self.nodes[id].parent;
        while let Some(u) = up {
            if let Some(r) = self.nodes[u].data.rect("geometry") {
                return (r.w, r.h);
            }
            up = self.nodes[u].parent;
        }
        (640.0, 480.0)
    }
}

impl PackHost for PackTree {
    type Id = usize;

    fn widget(&self, id: usize) -> &Widget {
        &self.nodes[id].data
    }

    fn children(&self, id: usize) -> Vec<usize> {
        self.nodes[id].children.clone()
    }

    fn parent(&self, id: usize) -> Option<usize> {
        self.nodes[id].parent
    }

    fn set_number(&mut self, id: usize, name: &str, value: f32) {
        let filled = self.filled_size(id);
        self.nodes[id].data.set_number(name, value, filled);
    }
}
