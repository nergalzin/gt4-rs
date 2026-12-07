// Translated from GT4 Revisited src/gt4r/menu/layout.{h,cpp}
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).

//! A menu project's layout (.mproject, and the widget files .mwidget): text, a tree of widgets with their properties.
//!
//! ```text
//!   RootWindow {
//!     name string {"LanguageRoot"}
//!     children [2] {
//!       ImageFace { name string {"bg"}  image_path string {"image/boot/lang_bg_4.png"} }
//!       TextFace { geometry rectangle {0 0 640 56}  text_color RGBA {154 154 161 255} ... }
//!     }
//!   }
//! ```

use crate::{Result, fmt_err};

const MAX_DEPTH: u32 = 64;
const MAX_ITEMS: usize = 1 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Default for Rgba {
    fn default() -> Self {
        Rgba { r: 255, g: 255, b: 255, a: 255 }
    }
}

/// A property's value: `digit {1}`, `rectangle {0 0 640 56}`, `string {"bg"}`, or a list
/// (`color [1] { RGBA {0 0 0 255} }`, `children [2] { ... }`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Property {
    pub name: String,
    /// "digit", "string", "rectangle", "RGBA", ...; empty for a list.
    pub ty: String,
    /// A value's items as written (a string without its quotes).
    pub values: Vec<String>,
    /// A list's values.
    pub items: Vec<Property>,
    /// A list's widgets.
    pub widgets: Vec<Widget>,
    pub is_list: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Widget {
    /// "RootWindow", "TextFace".
    pub ty: String,
    pub properties: Vec<Property>,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    End,
    Word(String),
    Str(String),
    Open,
    Close,
    ListOpen,
    ListClose,
}

struct Lexer<'a> {
    s: &'a [u8],
    at: usize,
    peeked: Option<Token>,
}

impl Lexer<'_> {
    fn read(&mut self) -> Result<Token> {
        while self.at < self.s.len() && matches!(self.s[self.at], b' ' | b'\t' | b'\n' | b'\r') {
            self.at += 1;
        }
        if self.at >= self.s.len() {
            return Ok(Token::End);
        }
        let c = self.s[self.at];
        let single = match c {
            b'{' => Some(Token::Open),
            b'}' => Some(Token::Close),
            b'[' => Some(Token::ListOpen),
            b']' => Some(Token::ListClose),
            _ => None,
        };
        if let Some(t) = single {
            self.at += 1;
            return Ok(t);
        }
        if c == b'"' {
            let mut text = Vec::new();
            self.at += 1;
            while self.at < self.s.len() && self.s[self.at] != b'"' {
                if self.s[self.at] == b'\\' && self.at + 1 < self.s.len() {
                    self.at += 1;
                    let e = self.s[self.at];
                    text.push(match e {
                        b'n' => b'\n',
                        b't' => b'\t',
                        b'r' => b'\r',
                        other => other,
                    });
                } else {
                    text.push(self.s[self.at]);
                }
                self.at += 1;
            }
            if self.at >= self.s.len() {
                return fmt_err("layout: a string does not end");
            }
            self.at += 1;
            return Ok(Token::Str(String::from_utf8_lossy(&text).into_owned()));
        }
        let from = self.at;
        while self.at < self.s.len() && !b" \t\r\n{}[]\"".contains(&self.s[self.at]) {
            self.at += 1;
        }
        Ok(Token::Word(String::from_utf8_lossy(&self.s[from..self.at]).into_owned()))
    }

    fn peek(&mut self) -> Result<&Token> {
        if self.peeked.is_none() {
            self.peeked = Some(self.read()?);
        }
        Ok(self.peeked.as_ref().unwrap())
    }

    fn next(&mut self) -> Result<Token> {
        match self.peeked.take() {
            Some(t) => Ok(t),
            None => self.read(),
        }
    }

    fn expect(&mut self, want: Token, what: &str) -> Result<()> {
        if self.next()? != want {
            return fmt_err(format!("layout: expected {what}"));
        }
        Ok(())
    }
}

fn number_like(w: &str) -> bool {
    matches!(w.bytes().next(), Some(c) if c.is_ascii_digit() || c == b'-' || c == b'+' || c == b'.')
}

/// What follows "<type> {": a value's items, or a widget's properties.
enum Body {
    Value { ty: String, values: Vec<String> },
    Widget(Widget),
}

fn read_property(lx: &mut Lexer, name: String, depth: u32) -> Result<Property> {
    let mut p = Property { name, ..Default::default() };
    if *lx.peek()? == Token::ListOpen {
        // name [n] { items }
        lx.next()?;
        let n = lx.next()?;
        lx.expect(Token::ListClose, "]")?;
        lx.expect(Token::Open, "{")?;
        p.is_list = true;
        while *lx.peek()? != Token::Close {
            let Token::Word(ty) = lx.next()? else { return fmt_err("layout: expected a list item") };
            lx.expect(Token::Open, "{")?;
            match read_body(lx, ty, depth + 1)? {
                Body::Widget(w) => p.widgets.push(w),
                Body::Value { ty, values } => p.items.push(Property { ty, values, ..Default::default() }),
            }
            if p.items.len() + p.widgets.len() > MAX_ITEMS {
                return fmt_err("layout: too many items");
            }
        }
        lx.next()?;
        // The count is only a hint: edited files (Spec II's) state one that is not the items' number, and the game reads the items.
        let _stated = match n {
            Token::Word(s) | Token::Str(s) => s.parse::<usize>().unwrap_or(0),
            _ => 0,
        };
        return Ok(p);
    }
    let Token::Word(ty) = lx.next()? else { return fmt_err("layout: expected a property's type") };
    lx.expect(Token::Open, "{")?;
    match read_body(lx, ty, depth + 1)? {
        Body::Widget(w) => {
            p.widgets.push(w);
            p.is_list = true; // a widget as a value
        }
        Body::Value { ty, values } => {
            p.ty = ty;
            p.values = values;
        }
    }
    Ok(p)
}

fn read_body(lx: &mut Lexer, ty: String, depth: u32) -> Result<Body> {
    if depth > MAX_DEPTH {
        return fmt_err("layout: nested too deep");
    }
    let is_value = match lx.peek()? {
        Token::Close | Token::Str(_) => true,
        Token::Word(w) => number_like(w),
        _ => false,
    };
    if is_value {
        let mut values = Vec::new();
        loop {
            match lx.next()? {
                Token::Close => break,
                Token::Word(s) | Token::Str(s) => values.push(s),
                _ => return fmt_err("layout: a value does not end"),
            }
            if values.len() > MAX_ITEMS {
                return fmt_err("layout: too many items");
            }
        }
        return Ok(Body::Value { ty, values });
    }
    Ok(Body::Widget(read_widget(lx, ty, depth)?))
}

fn digit(name: &str, value: i32) -> Property {
    Property { name: name.into(), ty: "digit".into(), values: vec![value.to_string()], ..Default::default() }
}

/// The older files' conditions (Prologue's): `cond_active`, `cond_focus`, `cond_prelight`, `cond_insensitive`, each 0
/// (either), 2 (the state's bit off) or 3 (on), become the `visible_condition` / `visible_compare` pair over the bits 1,
/// 2, 4, 8. Read from the files' use (a license sign's grey face 2 / its colored face 3 on `cond_active`), not from the
/// program.
fn add_visible_condition(w: &mut Widget) {
    if w.find("visible_condition").is_some() || w.find("visible_compare").is_some() {
        return;
    }
    const BITS: [(&str, i32); 4] =
        [("cond_active", 1), ("cond_focus", 2), ("cond_prelight", 4), ("cond_insensitive", 8)];
    let (mut condition, mut compare) = (0, 0);
    for (name, bit) in BITS {
        let Some(p) = w.find(name) else { continue };
        let Some(v) = p.values.first() else { continue };
        let v = strtol(v);
        if v & 2 != 0 {
            compare |= bit;
            if v & 1 != 0 {
                condition |= bit;
            }
        }
    }
    if compare == 0 {
        return;
    }
    w.properties.push(digit("visible_condition", condition));
    w.properties.push(digit("visible_compare", compare));
}

/// After "<type> {": properties up to "}".
fn read_widget(lx: &mut Lexer, ty: String, depth: u32) -> Result<Widget> {
    let mut w = Widget { ty, properties: Vec::new() };
    loop {
        match lx.next()? {
            Token::Close => break,
            Token::Word(name) => {
                let p = read_property(lx, name, depth)?;
                w.properties.push(p);
            }
            _ => return fmt_err(format!("layout: expected a property in {}", w.ty)),
        }
    }
    add_visible_condition(&mut w);
    Ok(w)
}

/// C's strtol, base 10: the leading digits (after blanks and a sign); 0 when there are none.
pub(crate) fn strtol(s: &str) -> i64 {
    let b = s.trim_start().as_bytes();
    let (neg, mut i) = match b.first() {
        Some(b'-') => (true, 1),
        Some(b'+') => (false, 1),
        _ => (false, 0),
    };
    let mut v: i64 = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        v = v.saturating_mul(10).saturating_add((b[i] - b'0') as i64);
        i += 1;
    }
    if neg { -v } else { v }
}

/// C's strtof: the longest leading number; 0 when there is none.
pub(crate) fn strtof(s: &str) -> f32 {
    let t = s.trim_start();
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let digits_from = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut had = i > digits_from;
    if i < b.len() && b[i] == b'.' {
        let f = i + 1;
        let mut j = f;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        had = had || j > f;
        i = j;
    }
    if !had {
        return 0.0;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let e = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > e {
            i = j;
        }
    }
    t[..i].parse::<f32>().unwrap_or(0.0)
}

fn to_byte(s: &str) -> u8 {
    strtol(s).clamp(0, 255) as u8
}

fn to_rgba(p: &Property) -> Rgba {
    if p.values.len() >= 4 {
        Rgba { r: to_byte(&p.values[0]), g: to_byte(&p.values[1]), b: to_byte(&p.values[2]), a: to_byte(&p.values[3]) }
    } else {
        Rgba::default()
    }
}

/// The older files (Prologue's: conditions as `cond_*`) have no `clip`: the select bar of a scroll box shows only what
/// lies inside it (the title's one item of eight, the arcade's first page's Start alone, a course list's five pictures),
/// while the box's arrows and name around it stay. Judged from the original's pages, not read from the program.
fn clip_select_bars(w: &mut Widget, in_scroll_box: bool) {
    if in_scroll_box && w.ty == "SelectBar" && w.find("clip").is_none() {
        w.properties.push(digit("clip", 1));
    }
    let scroll = w.ty == "ScrollBox";
    for p in &mut w.properties {
        for c in &mut p.widgets {
            clip_select_bars(c, scroll);
        }
    }
}

// ---- Spec II: what the Online Public Beta's layouts say their own way (not in the original) ----

fn set_digit(w: &mut Widget, name: &str, value: i32) {
    if let Some(p) = w.properties.iter_mut().find(|p| p.name == name) {
        p.ty = "digit".into();
        p.values = vec![value.to_string()];
        return;
    }
    w.properties.push(digit(name, value));
}

fn face_like(w: &Widget) -> bool {
    if let Some(f) = w.find("is_face")
        && let Some(v) = f.values.first()
    {
        return strtol(v) != 0;
    }
    w.ty.ends_with("Face")
}

/// The Online Public Beta's layouts (and Spec II's) state the boxes' packing their own way, which the runtime reads as the
/// retail files give it:
///   - `pack_children` on a window: everything in it that is no face packs (the retail files give each `packing`); a
///     widget's `packable 0` leaves it out.
///   - `pack_type_x/y`: 4 expands and fills, 1 expands (centered), 2 and 3 stay at their side.
///   - `pack_side` 3: packed from the end.
///   - `pack_allocate_w/h`: whether the width/height is allocated (the retail files' `pack_allocate_x/y`); the Beta's own
///     `pack_allocate_x/y` are the position, which a box always allocates.
///   - `inner_pad_<side>`: the box's pad (the retail files' `pad_<side>`).
fn beta_packing(w: &mut Widget, packed: bool) {
    let packed = packed || w.number("pack_children", 0.0) != 0.0;
    if packed {
        if !face_like(w) && !(w.has("packable") && w.number("packable", 0.0) == 0.0) && !w.has("packing") {
            set_digit(w, "packing", 1);
            set_digit(w, "pack_beta", 1);
        }
        for axis in ["x", "y"] {
            let (ty, expand, fill) =
                (format!("pack_type_{axis}"), format!("pack_expand_{axis}"), format!("pack_fill_{axis}"));
            if !w.has(&ty) || w.has(&expand) {
                continue;
            }
            let t = w.number(&ty, 0.0) as i32;
            if t == 4 || t == 1 {
                set_digit(w, &expand, 1);
            }
            if t == 4 {
                set_digit(w, &fill, 1);
            }
        }
        if w.number("pack_side", 0.0) == 3.0 && !w.has("pack_end") {
            set_digit(w, "pack_end", 1);
        }
        // (the position's flags go before the size's take their names)
        w.properties.retain(|p| p.name != "pack_allocate_x" && p.name != "pack_allocate_y");
        for p in &mut w.properties {
            if p.name == "pack_allocate_w" {
                p.name = "pack_allocate_x".into();
            } else if p.name == "pack_allocate_h" {
                p.name = "pack_allocate_y".into();
            }
        }
        for (beta, ours) in [
            ("inner_pad_left", "pad_left"),
            ("inner_pad_right", "pad_right"),
            ("inner_pad_top", "pad_top"),
            ("inner_pad_bottom", "pad_bottom"),
        ] {
            if let Some(p) = w.find(beta)
                && !w.has(ours)
            {
                let mut q = p.clone();
                q.name = ours.into();
                w.properties.push(q);
            }
        }
    }
    for p in &mut w.properties {
        for c in &mut p.widgets {
            beta_packing(c, packed);
        }
    }
}

/// Throws FormatError.
pub fn parse_layout(text: &str) -> Result<Widget> {
    let mut lx = Lexer { s: text.as_bytes(), at: 0, peeked: None };
    let Token::Word(ty) = lx.next()? else { return fmt_err("layout: no widget") };
    lx.expect(Token::Open, "{")?;
    let mut w = read_widget(&mut lx, ty, 0)?;
    if lx.next()? != Token::End {
        return fmt_err("layout: text after the widget");
    }
    if text.contains("cond_active") && !text.contains("visible_condition") {
        clip_select_bars(&mut w, false);
    }
    if text.contains("pack_children") {
        beta_packing(&mut w, false);
    }
    Ok(w)
}

impl Widget {
    pub fn find(&self, name: &str) -> Option<&Property> {
        self.properties.iter().find(|p| p.name == name)
    }

    pub fn name(&self) -> String {
        self.text("name", "")
    }

    pub fn text(&self, property: &str, fallback: &str) -> String {
        match self.find(property).and_then(|p| p.values.first()) {
            Some(v) => v.clone(),
            None => fallback.to_string(),
        }
    }

    pub fn number(&self, property: &str, fallback: f32) -> f32 {
        match self.find(property).and_then(|p| p.values.first()) {
            Some(v) => strtof(v),
            None => fallback,
        }
    }

    pub fn has(&self, property: &str) -> bool {
        self.find(property).is_some()
    }

    pub fn rect(&self, property: &str) -> Option<Rect> {
        let p = self.find(property)?;
        if p.values.len() < 4 {
            return None;
        }
        Some(Rect {
            x: strtof(&p.values[0]),
            y: strtof(&p.values[1]),
            w: strtof(&p.values[2]),
            h: strtof(&p.values[3]),
        })
    }

    /// An RGBA value.
    pub fn color(&self, property: &str) -> Option<Rgba> {
        let p = self.find(property)?;
        if p.values.len() < 4 {
            return None;
        }
        Some(to_rgba(p))
    }

    /// A list of them (a face's "color").
    pub fn colors(&self, property: &str) -> Vec<Rgba> {
        self.find(property).map(|p| p.items.iter().map(to_rgba).collect()).unwrap_or_default()
    }

    pub fn children(&self) -> &[Widget] {
        self.find("children").map(|p| p.widgets.as_slice()).unwrap_or(&[])
    }

    /// A child by name; a path's parts by "/" or "::" ("Title/label").
    pub fn child(&self, path: &str) -> Option<&Widget> {
        let mut at = self;
        for part in path.split(['/', ':']).filter(|p| !p.is_empty()) {
            at = at.children().iter().find(|c| c.name() == part)?;
        }
        Some(at)
    }

    /// A face (`is_face`: the ...Face classes, unless the layout says; the bit 13 of the program's flags word).
    /// Translated from GT4 Revisited `src/gt4r/menu/widgets.cpp` `is_face`.
    pub fn is_face(&self) -> bool {
        if self.has("is_face") {
            return self.number("is_face", 0.0) != 0.0;
        }
        self.ty.len() >= 4 && self.ty.ends_with("Face")
    }

    /// Whether the layout leaves it visible (`runtime.h` `LiveWidget::visible`).
    pub fn visible(&self) -> bool {
        !self.has("visible") || self.number("visible", 0.0) != 0.0
    }

    /// A number property set, as the runtime's `set_property` does for a number: `x`, `y`, `w`, `h` (also `width`, `height`)
    /// are the geometry's parts, made first when the widget has none (it filled its parent: it keeps that size, `filled`);
    /// any other name is a `digit` property. Translated from GT4 Revisited `src/gt4r/menu/widgets.cpp`
    /// `LiveWidget::set_property`.
    pub fn set_number(&mut self, name: &str, value: f32, filled: (f32, f32)) {
        let index = match name {
            "x" => Some(0),
            "y" => Some(1),
            "w" | "width" => Some(2),
            "h" | "height" => Some(3),
            _ => None,
        };
        let text = number_text(value);
        if let Some(i) = index {
            if !self.has("geometry") {
                let made = self.property_mut("geometry", "rectangle");
                made.ty = "rectangle".into();
                made.values = vec!["0".into(), "0".into(), number_text(filled.0), number_text(filled.1)];
            }
            let g = self.property_mut("geometry", "rectangle");
            g.values.resize(4, "0".into());
            g.values[i] = text;
            return;
        }
        let p = self.property_mut(name, "digit");
        p.ty = "digit".into();
        p.values = vec![text];
        p.is_list = false;
        p.items.clear();
    }

    pub(crate) fn property_mut(&mut self, name: &str, ty: &str) -> &mut Property {
        if let Some(at) = self.properties.iter().position(|p| p.name == name) {
            return &mut self.properties[at];
        }
        self.properties.push(Property { name: name.to_string(), ty: ty.to_string(), ..Property::default() });
        self.properties.last_mut().expect("just pushed")
    }

    /// Itself and every widget below.
    pub fn count(&self) -> usize {
        1 + self.properties.iter().flat_map(|p| p.widgets.iter()).map(Widget::count).sum::<usize>()
    }
}

/// A number as a layout property holds it, as the original writes it: an integer as one, anything else so that it reads back as
/// the very same float (the original uses 9 significant digits, Rust's shortest form reads back the same). A whole number past
/// a billion has an exponent, so it reads back as a float and not as an integer.
pub fn number_text(v: f32) -> String {
    if v == v.floor() && v.abs() < 1e9 {
        format!("{}", v as i32)
    } else if v == v.floor() {
        format!("{v:e}")
    } else {
        format!("{v}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The original's own test (tests/test_menu.cpp "layout_parses").
    const TEXT: &str = "Project {
\tname string {\"DemoProject\"}
\tchildren [1] {
\t\tRootWindow {
\t\t\tname string {\"TopRoot\"}
\t\t\thas_script digit {1}
\t\t\tchildren [3] {
\t\t\t\tColorFace {
\t\t\t\t\tname string {\"bg\"}
\t\t\t\t\tcolor [4] {
\t\t\t\t\t\tRGBA {1 2 3 255}
\t\t\t\t\t\tRGBA {4 5 6 255}
\t\t\t\t\t\tRGBA {7 8 9 0}
\t\t\t\t\t\tRGBA {10 11 12 0}
\t\t\t\t\t}
\t\t\t\t}
\t\t\t\tComposite {
\t\t\t\t\tname string {\"Title\"}
\t\t\t\t\tgeometry rectangle {0 8.5 640 56}
\t\t\t\t\tchildren [1] {
\t\t\t\t\t\tTextFace {
\t\t\t\t\t\t\tname string {\"label\"}
\t\t\t\t\t\t\ttext_color RGBA {154 154 161 255}
\t\t\t\t\t\t\tfont string {\"tr_30\"}
\t\t\t\t\t\t\talign digit {7}
\t\t\t\t\t\t\ttext string {\"Say \\\"hi\\\" {now}\"}
\t\t\t\t\t\t}
\t\t\t\t\t}
\t\t\t\t}
\t\t\t\tModelFace {
\t\t\t\t\tname string {\"car\"}
\t\t\t\t\tcamera_trans [3] {
\t\t\t\t\t\tdigit {0}
\t\t\t\t\t\tdigit {1.5}
\t\t\t\t\t\tdigit {-4}
\t\t\t\t\t}
\t\t\t\t\tmodel_rotate vector3 {0 90 0}
\t\t\t\t}
\t\t\t}
\t\t}
\t}
}
";

    #[test]
    fn layout_parses() {
        let project = parse_layout(TEXT).unwrap();
        assert!(
            project.ty == "Project"
                && project.name() == "DemoProject"
                && project.children().len() == 1
                && project.count() == 6
        );
        let root = &project.children()[0];
        assert!(root.ty == "RootWindow" && root.number("has_script", 0.0) == 1.0 && root.children().len() == 3);
        let colors = root.children()[0].colors("color");
        assert!(colors.len() == 4 && colors[1].g == 5 && colors[3].a == 0);
        let title = root.child("Title").unwrap();
        assert!(title.rect("geometry").unwrap().y == 8.5 && title.rect("geometry").unwrap().h == 56.0);
        let label = project.child("TopRoot/Title/label").unwrap();
        assert!(
            label.ty == "TextFace" && label.text("text", "") == "Say \"hi\" {now}" && label.number("align", 0.0) == 7.0
        );
        assert!(label.color("text_color").unwrap().r == 154 && label.text("font", "") == "tr_30");
        assert!(
            std::ptr::eq(project.child("TopRoot::Title::label").unwrap(), label)
                && project.child("TopRoot/None").is_none()
                && !label.has("geometry")
        );
        let car = root.child("car").unwrap();
        assert!(
            car.find("camera_trans").unwrap().items.len() == 3
                && car.find("camera_trans").unwrap().items[1].values[0] == "1.5"
        );
        assert!(
            car.find("model_rotate").unwrap().ty == "vector3" && car.find("model_rotate").unwrap().values.len() == 3
        );
    }

    #[test]
    fn a_wrong_count_is_read_and_broken_text_is_not() {
        // A list whose count is wrong (Spec II's files have some: the items are read), a widget that does not end, text after the end.
        assert!(parse_layout("A { children [2] { B { name string {\"x\"} } } }").is_ok());
        assert!(parse_layout("A { name string {\"x\"}").is_err());
        assert!(parse_layout("A { } B { }").is_err());
    }

    #[test]
    fn prologue_conditions_become_visible_condition() {
        let w = parse_layout("A { cond_active digit {3} cond_focus digit {2} }").unwrap();
        assert_eq!(w.number("visible_condition", -1.0), 1.0);
        assert_eq!(w.number("visible_compare", -1.0), 3.0);
    }

    #[test]
    fn beta_packing_names_are_mapped() {
        let w = parse_layout("W { pack_children digit {1} children [2] { VBox { name string {\"v\"} pack_type_x digit {4} inner_pad_left digit {10} pack_allocate_h digit {0} } ImageFace { packable digit {1} } } }").unwrap();
        let v = w.child("v").unwrap();
        assert_eq!(v.number("packing", 0.0), 1.0);
        assert_eq!((v.number("pack_expand_x", 0.0), v.number("pack_fill_x", 0.0)), (1.0, 1.0));
        assert_eq!(v.number("pad_left", 0.0), 10.0);
        assert!(v.has("pack_allocate_y") && !v.has("pack_allocate_h"));
        assert!(!w.children()[1].has("packing")); // a face does not pack
    }
}
