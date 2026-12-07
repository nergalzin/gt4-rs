// Translated from GT4 Revisited src/gt4r/menu/widgets.cpp and the LiveWidget part of src/gt4r/menu/runtime.h
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).
//
// The original's widget is a script module (`struct LiveWidget : script::Module`). Here a widget has a module inside it
// (`LiveWidget::module`: its script functions, statics and children by name) and is a `Heap` of its own that answers
// `Value::Module`. What the original reaches through its `Runtime*` is the trait `RuntimeHooks`: the runtime is translated
// later and implements it. Packing works on a copy of the widgets' data (see `LiveWidget::pack`).

//! The widgets as the scripts see them: the members the program's widget classes register
//! (GT4 Revisited `docs/formats/menu.md` lists them per class) over a layout's properties.

use crate::layout::{Property, Rect, Rgba, Widget, number_text, strtof, strtol};
use crate::native::{Accessor, arg_int, arg_number, object_value};
use crate::packing::{PackTree, Rules, note_face_sizes, pack_page_with};
use crate::vm::{Args, Heap, Kind, Module, R, Reference, Value, Variable, Vm};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::rc::{Rc, Weak};

/// A widget's states: the bits a face's "visible_condition" is tested against.
pub const ACTIVE: i32 = 1;
pub const FOCUS: i32 = 2;
pub const PRELIGHT: i32 = 4;
pub const INSENSITIVE: i32 = 8;

/// The pad as the menus read it (the program turns each button into a key code).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Cancel,
    Start,
    Select,
    L1,
    R1,
    L2,
    R2,
    Square,
    Triangle,
}

/// What a widget asks of the runtime it is in (the original reaches it through a `Runtime*`). All have an answer for a widget
/// with no runtime, which is what a page only drawn has.
pub trait RuntimeHooks {
    /// Gran Turismo 4 Prologue's layout reader has no `visible`: only its scripts set it.
    fn is_prologue(&self) -> bool {
        false
    }
    /// `widget.context`.
    fn context(&self) -> Value {
        Value::Nil
    }
    /// A member that needs what the runtime has and the classes do not: the photo mode's widgets, the camera face (`device`,
    /// `processor`), a car face's car and model (`car_data`, `car_garage`, `car_code`, `car_model`, `loadModelMotion`,
    /// `loadModelOptionMotion`). None: the plain member (or a stand-in) stands.
    fn special_member(&self, _w: &Rc<LiveWidget>, _name: &str) -> Option<Rc<dyn Reference>> {
        None
    }
    /// The pages open now, bottom first.
    fn open_pages(&self) -> Vec<Rc<LiveWidget>> {
        Vec::new()
    }
    /// `setExtraGpbName(name)`: the pictures of `<project>/<LANG>/<name>.gpb` beside the page's own.
    fn load_extra_pack(&self, _name: &str) {}
    /// The text of `key` in `place` (a page's name) as the project's texts give it; the key itself when there is none.
    fn translate(&self, _page: &Rc<LiveWidget>, _place: &str, key: &str) -> String {
        key.to_string()
    }
    /// A picture face's picture size as drawn (none without a picture).
    fn picture_size(&self, _w: &Rc<LiveWidget>) -> Option<(f32, f32)> {
        None
    }
    /// A text face's text measured as the page's font draws it (none without fonts).
    fn text_measure(&self, _w: &Rc<LiveWidget>) -> Option<(f32, f32)> {
        None
    }
    /// An attribute of a script's object (a color object's `r`), as the interpreter reads it.
    fn attribute_of(&self, _vm: &mut Vm, _of: &Value, _name: &str) -> Value {
        Value::Nil
    }
    /// `widget.index = i`; `notify`: the script's onValueChanged is called.
    fn set_index(&self, _w: &Rc<LiveWidget>, _index: i32, _notify: bool) {}
    fn children_changed(&self, _w: &Rc<LiveWidget>) {}
    /// An actor given to a widget: the runtime steps it each picture from now on.
    fn track_actor(&self, _actor: Rc<dyn Heap>) {}
    /// A watcher appended: the runtime counts its frames and calls its function when due (`actors::step_watcher`).
    fn add_watcher(&self, _watcher: Rc<dyn Heap>) {}
    fn remove_watcher(&self, _watcher: &dyn Heap) {}
    /// Prologue's license buttons' colours (`MSwitchActor`); none outside Prologue.
    fn switch_colors(&self) -> Option<crate::actors::SwitchColors> {
        None
    }
    /// One call of `main::sound` (or of its `midi` and `stream` objects): `sound("sound", "play", ["cursor"])`.
    fn sound(&self, _object: &str, _method: &str, _args: &[Value]) {}
    /// The widget's script function `name` called now (when it has one).
    fn call_now(&self, _vm: &mut Vm, _w: &Rc<LiveWidget>, _name: &str, _args: Vec<Value>) {}
    /// The same, queued for the event thread.
    fn queue_call(&self, _w: &Rc<LiveWidget>, _name: &str, _args: Vec<Value>) {}
    /// The focus put on `w` in `page` (none: taken off).
    fn set_focus(&self, _page: &Rc<LiveWidget>, _w: Option<&Rc<LiveWidget>>) {}
    /// Whether the key being dealt with is held since an earlier press of it.
    fn key_repeated(&self) -> bool {
        false
    }
    /// The page's sound for a move of the focus.
    fn navigate_sound(&self, _page: &Rc<LiveWidget>) {}
    /// A key for a logger face (the Analyzer's), true when it dealt with it.
    fn logger_face_key(&self, _w: &Rc<LiveWidget>, _key: Key) -> bool {
        false
    }
    /// One picture of the faces whose step is not the classes' own: the logger, model and camera faces.
    fn step_face(&self, _w: &Rc<LiveWidget>) {}
    /// A script function (a value) queued for the event thread; `label` says where it came from.
    fn queue_function(&self, _f: Value, _args: Vec<Value>, _label: String) {}
}

// ---------------------------------------------------------------------------------------------
// What the layouts' properties are to the scripts
// ---------------------------------------------------------------------------------------------

/// The attributes the program's widget classes register, whether or not the layout gives them (MWidget's, and each face's and
/// box's own).
fn class_attribute(n: &str) -> bool {
    const NAMES: &[&str] = &[
        // MWidget
        "x",
        "y",
        "w",
        "h",
        "sx",
        "sy",
        "visible",
        "can_focus",
        "can_default",
        "active",
        "insensitive",
        "scale",
        "rotate",
        "translate",
        "skew",
        "opacity",
        "navigate_source",
        "navigate_target",
        "navigate_box",
        "tooltip_key",
        "tooltip",
        "packing",
        "pack_allocate_x",
        "pack_allocate_y",
        "pack_reverse",
        "pack_expand_x",
        "pack_expand_y",
        "pack_fill_x",
        "pack_fill_y",
        "minimum_width",
        "minimum_height",
        // MColorFace, MColorWindow
        "alpha",
        // MImageFace, MFlashFace
        "image_path",
        "image_chunk",
        "cache",
        "from_disk",
        "block",
        "texcoord_top",
        "texcoord_bottom",
        "texcoord_left",
        "texcoord_right",
        "flash_path",
        "repeat",
        "pause",
        // MTextFace, MToolTipFace
        "key",
        "value",
        "text",
        "color",
        "shadow_color",
        "align",
        "scale_x",
        "scale_y",
        "proportional",
        "aligned",
        "equalized",
        "multiline",
        "lock",
        "action_type",
        // MOptionMenu, MScaleBar, MSliderBar, the select boxes, MListBox
        "index",
        "current_value",
        "repeat_start",
        "min",
        "max",
        "display_min",
        "display_max",
        "range",
        "step",
        "popup",
        "cancel",
        "is_popuped",
        "focus_index",
        "drag_index",
        "step_min",
        "step_max",
        "interpolate_ratio",
        "magnify_ratio",
        "focus_active",
        "alignment",
        "h_justify",
        "v_justify",
        "justify",
        "update_callback",
        "visible_callback",
        "focus_callback",
        // MProgressFace, MInputNumberFace, MInputTextFace, MMovieFace, MModelFace, MCarFace, MColorChipFace, MBlurFace,
        // MGraphFace, MVirtualFace
        "progress",
        "raw_mode",
        "final_width",
        "movie_name",
        "AC3",
        "audio_track",
        "interlace",
        "model_translate",
        "model_rotate",
        "rotate_v",
        "model_rotate_v",
        "target_mode",
        "car_code",
        "wheel",
        "wing",
        "car_color",
        "perfect_dark",
        "quality_level",
        "mirror",
        "car_model",
        "car_data",
        "car_garage",
        "stream",
        "debug_display",
        "image_path0",
        "image_path1",
        "scale_target",
        "type",
        "line_width",
        "points",
        "callback",
        "parameter",
        "pipe",
        // MRaceCourseMapFace (the Analyzer's course map, not drawn): the parts of the lap the logger's script shows (0 or 1)
        "display_span",
        "display_main_point",
        // layout properties the scripts also write
        "text_color",
        "width",
        "height",
        "font",
    ];
    NAMES.contains(&n)
}

/// The widgets' attributes the program's classes give as floats (each registration's accessor makes an hFloat, 0x2F9360; US
/// v1.01, registered through 0x2F3860): read as floats whatever number they hold, so a script's arithmetic on them is the
/// float's (`Pane.opacity += diff * 0.1` fades; an int there would take the integer of the fraction).
fn float_attribute(n: &str) -> bool {
    const FLOATS: &[&str] = &[
        "a",
        "additionalModelScale",
        "alignment",
        "alpha",
        "alphaInterpolateSpeed",
        "b",
        "cursor_speed_ratio",
        "destinationX",
        "destinationY",
        "floating_range_x",
        "floating_range_y",
        "g",
        "h_justify",
        "imageHeight",
        "imageScale",
        "imageWidth",
        "interpolate_ratio",
        "lightness",
        "line_width",
        "magnify_diff",
        "magnify_ratio",
        "minimum_height",
        "minimum_width",
        "ofs_x",
        "ofs_y",
        "opacity",
        "period",
        "posInterpolateSpeed",
        "r",
        "ratio",
        "rotInterpolateSpeed",
        "rotate",
        "rx",
        "ry",
        "rz",
        "scale",
        "scale_target",
        "scale_x",
        "scale_y",
        "skew",
        "slope",
        "sx",
        "sy",
        "tx",
        "ty",
        "tz",
        "velocity",
        "view_angle",
        "wheel_angle",
    ];
    FLOATS.contains(&n)
}

/// A property's text as a value: an integer when it has no `.`, `e` or `E`, else a float.
fn number_value(s: &str) -> Value {
    if !s.contains(['.', 'e', 'E']) { Value::Int(strtol(s) as i32) } else { Value::Float(strtof(s)) }
}

fn rect_index(n: &str) -> Option<usize> {
    match n {
        "x" => Some(0),
        "y" => Some(1),
        "w" | "width" => Some(2),
        "h" | "height" => Some(3),
        _ => None,
    }
}

/// Moves a value a ratio of the way to its target; within one unit it arrives. True once there (the program's 0x25BFE0).
pub fn interpolate(v: &mut f32, target: f32, ratio: f32) -> bool {
    let d = target - *v;
    if d > -1.0 && d < 1.0 {
        *v = target;
        return true;
    }
    *v += d * ratio;
    false
}

pub fn is_select_box(w: &LiveWidget) -> bool {
    w.is("SelectBox") || w.is("SelectBar")
}

/// Whether a widget shows in `state` by its `visible_condition` and `visible_compare` (0x265DC8): the compared bits equal the
/// condition's; without a compare any bit of the condition; without either always.
pub fn state_shows(state: i32, condition: i32, compare: i32) -> bool {
    if compare != 0 {
        return ((state ^ condition) & compare) == 0;
    }
    condition == 0 || (state & condition) != 0
}

/// The state a widget is drawn in (0x231508): a face its parent's, any other widget its own.
pub fn drawn_state(w: &LiveWidget, parent_state: i32) -> i32 {
    if w.is_face() { parent_state } else { w.state.get() }
}

/// A face's own alpha (mWidget's slots 56 to 59; mColorFace 0x2862C0): its first color's, or what a script or an actor set.
pub fn own_alpha(w: &LiveWidget) -> f32 {
    let d = w.data.borrow();
    if d.has("alpha") {
        return d.number("alpha", 1.0);
    }
    let colors: Vec<Rgba> = if w.is("TextFace") { Vec::new() } else { d.colors("color") };
    colors.first().map_or(1.0, |c| c.a as f32 / 255.0)
}

// ---------------------------------------------------------------------------------------------
// Live widgets
// ---------------------------------------------------------------------------------------------

/// A list box's row (mListBox's items): the widget the scripts gave or made for the row (none: the template is drawn there,
/// `drawn` its copy for the row), its place and size in the list, its update countdown and flags.
#[derive(Default)]
pub struct ListItem {
    pub widget: Option<Rc<LiveWidget>>,
    pub drawn: Option<Rc<LiveWidget>>,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub update: i32,
    pub visible: bool,
    pub active: bool,
    pub insensitive: bool,
}

/// A list box's state.
pub struct ListState {
    pub items: Vec<ListItem>,
    pub template: Option<Rc<LiveWidget>>,
    /// The rows in range, now and the picture before.
    pub first: i32,
    pub last: i32,
    pub was_first: i32,
    pub was_last: i32,
    /// The focus `focus_callback` last heard.
    pub told: i32,
    /// The row being dragged (enterDragMode), -1 none.
    pub drag: i32,
    /// postRedraw: every row in range enters again.
    pub redraw: bool,
}

impl Default for ListState {
    fn default() -> Self {
        ListState {
            items: Vec::new(),
            template: None,
            first: 0,
            last: -1,
            was_first: 0,
            was_last: -1,
            told: -1,
            drag: -1,
            redraw: false,
        }
    }
}

/// A page's focus: the widget that has it, the widgets that have the focus bits (the focus and its parents), and the focus its
/// last picture had (the focus events).
#[derive(Default)]
pub struct FocusState {
    pub focus: Weak<LiveWidget>,
    pub chain: Vec<Weak<LiveWidget>>,
    pub seen: Weak<LiveWidget>,
}

/// A widget as the scripts see them: a module (its script functions and its children by name) with the layout's properties as
/// attributes (`widget.visible = 0`, `label.text = "..."`).
pub struct LiveWidget {
    /// Its script side: functions, statics and the children by name. Its name and parent are the widget's.
    pub module: Rc<Module>,
    me: Weak<LiveWidget>,
    /// Its type and properties (without the children).
    pub data: RefCell<Widget>,
    pub children: RefCell<Vec<Rc<LiveWidget>>>,
    parent: RefCell<Weak<LiveWidget>>,
    pub state: Cell<i32>,
    /// What moves or fades it (`widget.actor`).
    pub actor: RefCell<Option<Rc<dyn Heap>>>,
    /// Attributes the program keeps that are no layout property.
    pub extras: RefCell<BTreeMap<String, Rc<dyn Reference>>>,
    /// Inside `element()`: a name that is not there is nil.
    by_name: Cell<bool>,
    pub runtime: RefCell<Option<Weak<dyn RuntimeHooks>>>,
    /// A select box's: the size of its rows (its first row's).
    pub item_w: Cell<f32>,
    pub item_h: Cell<f32>,
    /// A list box's rows.
    pub list: RefCell<ListState>,
    /// Of a scroll window or list: how far its content is moved.
    pub scroll: Cell<f32>,
    pub scroll_target: Cell<f32>,
    /// A page's focus.
    pub focus: RefCell<FocusState>,
    /// A model face's spin stops when it next comes round to the home rotation (stopRotate).
    pub stop_rotate: Cell<bool>,
}

/// The widget a value is, if it is one.
pub fn widget_of(v: &Value) -> Option<Rc<LiveWidget>> {
    v.object_as::<LiveWidget>().and_then(|w| w.me.upgrade())
}

pub fn widget_value(w: Option<&Rc<LiveWidget>>) -> Value {
    match w {
        Some(w) => {
            let h: Rc<dyn Heap> = w.clone();
            Value::Module(h)
        }
        None => Value::Nil,
    }
}

impl LiveWidget {
    fn make(
        data: Widget,
        name: &str,
        parent: Option<&Rc<LiveWidget>>,
        runtime: Option<Weak<dyn RuntimeHooks>>,
    ) -> Rc<LiveWidget> {
        Rc::new_cyclic(|me| LiveWidget {
            module: Module::new(name, parent.map(|p| &p.module), false),
            me: me.clone(),
            data: RefCell::new(data),
            children: RefCell::new(Vec::new()),
            parent: RefCell::new(parent.map(Rc::downgrade).unwrap_or_default()),
            state: Cell::new(0),
            actor: RefCell::new(None),
            extras: RefCell::new(BTreeMap::new()),
            by_name: Cell::new(false),
            runtime: RefCell::new(runtime),
            item_w: Cell::new(16.0),
            item_h: Cell::new(16.0),
            list: RefCell::new(ListState::default()),
            scroll: Cell::new(0.0),
            scroll_target: Cell::new(0.0),
            focus: RefCell::new(FocusState::default()),
            stop_rotate: Cell::new(false),
        })
    }

    /// The widgets of a layout, each child a member of its parent by name.
    pub fn build(
        layout: &Widget,
        parent: Option<&Rc<LiveWidget>>,
        runtime: Option<Weak<dyn RuntimeHooks>>,
    ) -> Rc<LiveWidget> {
        let hooks = runtime.as_ref().and_then(Weak::upgrade);
        // (Prologue's layout reader, mWidget::vf57, has no `visible`: only its scripts set it. The board's film and the
        // options' OK buttons, which the layouts mark hidden, show; the second board waits beside the screen.)
        let reads_visible = hooks.as_ref().is_none_or(|h| !h.is_prologue());
        let mut data = Widget { ty: layout.ty.clone(), properties: Vec::new() };
        for p in &layout.properties {
            if p.name != "children" && (reads_visible || p.name != "visible") {
                data.properties.push(p.clone());
            }
        }
        let name = layout.name();
        let w = LiveWidget::make(data, &name, parent, runtime);
        if layout.number("active", 0.0) != 0.0 {
            w.state.set(w.state.get() | ACTIVE);
        }
        if layout.number("insensitive", 0.0) != 0.0 {
            w.state.set(w.state.get() | INSENSITIVE);
        }
        if let Some(p) = parent
            && !name.is_empty()
        {
            p.module.define(&name, widget_value(Some(&w)));
        }
        for c in layout.children() {
            let child = LiveWidget::build(c, Some(&w), w.runtime.borrow().clone());
            w.children.borrow_mut().push(child);
        }
        // A text face's key is looked up in the page the layout has it in, wherever the scripts move or copy the widget to
        // afterwards (a header kept in a template page): the page's name goes with it. ❓ When the program looks the text up
        // is not read.
        if layout.ty == "RootWindow" {
            fn mark(x: &LiveWidget, page: &str) {
                {
                    let mut d = x.data.borrow_mut();
                    if d.has("key") && !d.has("key_page") {
                        d.properties.push(Property {
                            name: "key_page".into(),
                            ty: "string".into(),
                            values: vec![page.to_string()],
                            ..Property::default()
                        });
                    }
                }
                for c in x.children.borrow().iter() {
                    mark(c, page);
                }
            }
            mark(&w, &name);
            w.note_face_sizes();
        }
        if is_select_box(&w) {
            for c in w.children.borrow().iter() {
                if c.is_composite() {
                    if let Some(g) = c.data.borrow().rect("geometry") {
                        w.item_w.set(g.w);
                        w.item_h.set(g.h);
                    }
                    break;
                }
            }
            crate::classes::select_box_layout(&w, true);
        }
        w
    }

    /// Makes `parent` its parent without putting it among the parent's children (a list box's rows are its children by turns).
    pub fn set_parent(&self, parent: &Rc<LiveWidget>) {
        *self.parent.borrow_mut() = Rc::downgrade(parent);
        *self.module.parent.borrow_mut() = Rc::downgrade(&parent.module);
    }

    pub fn rc(&self) -> Rc<LiveWidget> {
        self.me.upgrade().expect("a widget is alive while it is used")
    }

    pub fn name(&self) -> String {
        self.module.name.borrow().clone()
    }

    pub fn ty(&self) -> String {
        self.data.borrow().ty.clone()
    }

    pub fn is(&self, ty: &str) -> bool {
        self.data.borrow().ty == ty
    }

    pub fn hooks(&self) -> Option<Rc<dyn RuntimeHooks>> {
        self.runtime.borrow().as_ref().and_then(Weak::upgrade)
    }

    pub fn parent_widget(&self) -> Option<Rc<LiveWidget>> {
        self.parent.borrow().upgrade()
    }

    pub fn visible(&self) -> bool {
        self.data.borrow().visible()
    }

    /// A face (`is_face`: the ...Face classes, unless the layout says; the bit 13 of the program's flags word).
    pub fn is_face(&self) -> bool {
        self.data.borrow().is_face()
    }

    /// It and every parent visible.
    pub fn shown(&self) -> bool {
        let mut w = Some(self.rc());
        while let Some(x) = w {
            if !x.visible() {
                return false;
            }
            w = x.parent_widget();
        }
        true
    }

    pub fn insensitive(&self) -> bool {
        self.state.get() & INSENSITIVE != 0
    }

    pub fn index(&self) -> i32 {
        self.data.borrow().number("index", 0.0) as i32
    }

    pub fn opacity(&self) -> f32 {
        let d = self.data.borrow();
        if d.has("opacity") { d.number("opacity", 0.0) } else { 1.0 }
    }

    pub fn is_composite(&self) -> bool {
        const FACES: &[&str] = &[
            "ImageFace",
            "TextFace",
            "ColorFace",
            "FrameImageFace",
            "ToolTipFace",
            "ColorChipFace",
            "ModelFace",
            "InputTextFace",
            "InputNumberFace",
            "CarFace",
            "SceneViewFace",
            "MovieFace",
            "FlashFace",
            "PhotoRenderFace",
            "GraphFace",
            "SlideShowFace",
            "ProgressFace",
            "EyetoyFace",
            "LoggerFace",
            "RaceCourseMapFace",
            "PhotoViewFace",
            "BlurFace",
            "VirtualFace",
        ];
        !FACES.contains(&self.data.borrow().ty.as_str())
    }

    /// The kinds that take the focus by themselves, and any widget the layout or a script says can.
    pub fn can_focus(&self) -> bool {
        let d = self.data.borrow();
        if d.has("can_focus") {
            return d.number("can_focus", 0.0) != 0.0;
        }
        matches!(
            d.ty.as_str(),
            "Button" | "OptionMenu" | "SliderBar" | "ScaleBar" | "InputTextFace" | "InputNumberFace"
        )
    }

    /// A state bit on or off; a face's is its parent's too, up to the first that is no face (active 0x265FF0, focus 0x266098,
    /// insensitive 0x266200).
    pub fn set_state(&self, bit: i32, on: bool) {
        let s = self.state.get();
        self.state.set(if on { s | bit } else { s & !bit });
        if !self.is_face() {
            return;
        }
        if let Some(up) = self.parent_widget() {
            up.set_state(bit, on);
        }
    }

    /// The root window it is in.
    pub fn page(&self) -> Option<Rc<LiveWidget>> {
        let mut w = Some(self.rc());
        while let Some(x) = w {
            if x.is("RootWindow") {
                return Some(x);
            }
            w = x.parent_widget();
        }
        None
    }

    /// The project widget above it.
    pub fn project(&self) -> Option<Rc<LiveWidget>> {
        let mut w = Some(self.rc());
        while let Some(x) = w {
            if x.is("Project") {
                return Some(x);
            }
            w = x.parent_widget();
        }
        None
    }

    pub fn child(&self, name: &str) -> Option<Rc<LiveWidget>> {
        self.children.borrow().iter().find(|c| c.name() == name).cloned()
    }

    /// Where it is on the screen. A widget without a rectangle of its own fills its parent; the page is the screen.
    pub fn screen_rect(&self) -> Rect {
        let mut r = match self.parent_widget() {
            Some(up) if !up.is("Project") => up.screen_rect(),
            _ => Rect { x: 0.0, y: 0.0, w: 640.0, h: 480.0 },
        };
        if let Some(g) = self.data.borrow().rect("geometry") {
            r = Rect { x: r.x + g.x, y: r.y + g.y, w: g.w, h: g.h };
        }
        r
    }

    pub fn value(&self) -> Value {
        widget_value(Some(&self.rc()))
    }

    // A property read and written as a number, the way the class code does.

    pub fn has(&self, name: &str) -> bool {
        self.data.borrow().has(name)
    }

    /// The property as a number; 0 when it is not there.
    pub fn num(&self, name: &str) -> f32 {
        self.data.borrow().number(name, 0.0)
    }

    pub fn num_or(&self, name: &str, fallback: f32) -> f32 {
        let d = self.data.borrow();
        if d.has(name) { d.number(name, 0.0) } else { fallback }
    }

    pub fn set_num(&self, name: &str, v: f32) {
        self.set_property(name, &Value::Float(v));
    }

    pub fn set_int(&self, name: &str, v: i32) {
        self.set_property(name, &Value::Int(v));
    }

    /// Its rectangle, when it has one.
    pub fn rect(&self) -> Option<Rect> {
        self.data.borrow().rect("geometry")
    }

    // -----------------------------------------------------------------------------------------
    // The tree
    // -----------------------------------------------------------------------------------------

    /// Drops what it holds (the interpreter's teardown).
    fn teardown(&self) {
        let held = std::mem::take(&mut *self.children.borrow_mut());
        let ex = std::mem::take(&mut *self.extras.borrow_mut());
        for cell in ex.values() {
            cell.clear();
        }
        if let Some(a) = self.actor.borrow_mut().take() {
            a.clear();
        }
        self.module.clear();
        for c in &held {
            c.teardown();
        }
    }

    /// A copy with copies of its children and the same script functions; in no parent yet.
    pub fn copy(&self) -> Rc<LiveWidget> {
        let parent = self.parent_widget();
        let w =
            LiveWidget::make(self.data.borrow().clone(), &self.name(), parent.as_ref(), self.runtime.borrow().clone());
        w.state.set(self.state.get() & (ACTIVE | INSENSITIVE));
        w.item_w.set(self.item_w.get());
        w.item_h.set(self.item_h.get());
        w.module.is_class.set(self.module.is_class.get());
        *w.module.base.borrow_mut() = self.module.base.borrow().clone();
        *w.module.attributes.borrow_mut() = self.module.attributes.borrow().clone();
        // The script's functions and values; the children are copied below.
        for (n, cell) in self.module.members.borrow().iter() {
            if cell.get_value().object_as::<LiveWidget>().is_none() {
                w.module.members.borrow_mut().insert(n.clone(), Variable::new(cell.get_value()));
            }
        }
        let kids: Vec<Rc<LiveWidget>> = self.children.borrow().clone();
        for c in &kids {
            w.append(&c.copy(), None);
        }
        w
    }

    /// Whether `value` is this very widget (a member holding a child).
    fn holds(value: &Value, child: &Rc<LiveWidget>) -> bool {
        widget_of(value).is_some_and(|w| Rc::ptr_eq(&w, child))
    }

    /// Adds a child, before `before` when that is one of the children.
    pub fn append(&self, child: &Rc<LiveWidget>, before: Option<&LiveWidget>) {
        let me = self.rc();
        if let Some(old) = child.parent_widget()
            && !Rc::ptr_eq(&old, &me)
        {
            old.remove(child);
        }
        self.children.borrow_mut().retain(|c| !Rc::ptr_eq(c, child));
        // A name a sibling has already is made its own (0x206888 -> 0x25AD20, 0x25ADF8): its letters without the digits at its
        // end, and the first number from 0 on that is free ("Item", "Item0", "Item1" ...).
        let name = child.name();
        if !name.is_empty() {
            let taken: HashSet<String> = self.children.borrow().iter().map(|c| c.name()).collect();
            let base = name.trim_end_matches(|c: char| c.is_ascii_digit()).to_string();
            let mut now = name;
            let mut i = 0;
            while taken.contains(&now) {
                now = format!("{base}{i}");
                i += 1;
            }
            *child.module.name.borrow_mut() = now;
        }
        *child.parent.borrow_mut() = Rc::downgrade(&me);
        *child.module.parent.borrow_mut() = Rc::downgrade(&self.module);
        *child.runtime.borrow_mut() = self.runtime.borrow().clone();
        let at = before
            .and_then(|b| self.children.borrow().iter().position(|c| std::ptr::eq(Rc::as_ptr(c), b)))
            .unwrap_or(self.children.borrow().len());
        // A select box's rows are all the size of the first one it is given (the program's 0x2DB8B8).
        if is_select_box(self) && child.is_composite() {
            let first = self.children.borrow().iter().all(|c| !c.is_composite());
            if first && let Some(g) = child.data.borrow().rect("geometry") {
                self.item_w.set(g.w);
                self.item_h.set(g.h);
            }
        }
        self.children.borrow_mut().insert(at, child.clone());
        let n = child.name();
        if !n.is_empty() {
            self.module.define(&n, child.value());
        }
        self.arrange();
    }

    pub fn remove(&self, child: &Rc<LiveWidget>) {
        self.unlink_member(child);
        self.children.borrow_mut().retain(|c| !Rc::ptr_eq(c, child));
        self.arrange();
    }

    /// The member that names a child goes, when it is that child.
    fn unlink_member(&self, child: &Rc<LiveWidget>) {
        let n = child.name();
        let held = self.module.members.borrow().get(&n).map(|c| c.get_value());
        if held.is_some_and(|v| LiveWidget::holds(&v, child)) {
            self.module.members.borrow_mut().remove(&n);
        }
    }

    pub fn remove_children(&self) {
        let kids: Vec<Rc<LiveWidget>> = self.children.borrow().clone();
        for c in &kids {
            self.unlink_member(c);
        }
        self.children.borrow_mut().clear();
    }

    pub fn rename(&self, to: &str) {
        let me = self.rc();
        if let Some(up) = self.parent_widget() {
            up.unlink_member(&me);
            if !to.is_empty() {
                up.module.define(to, me.value());
            }
        }
        *self.module.name.borrow_mut() = to.to_string();
        self.set_property("name", &Value::string(to));
    }

    /// A box's children are placed anew after one is added or taken away: a select box's rows go to their places at once (the
    /// program's 0x2DA5D0).
    pub fn arrange(&self) {
        if is_select_box(self) {
            crate::classes::select_box_layout(self, true);
        }
    }

    // -----------------------------------------------------------------------------------------
    // Properties
    // -----------------------------------------------------------------------------------------

    /// What the widget fills of its parent: the nearest parent that has a rectangle.
    fn filled_size(&self) -> (f32, f32) {
        let mut up = self.parent_widget();
        while let Some(u) = up {
            if let Some(r) = u.data.borrow().rect("geometry") {
                return (r.w, r.h);
            }
            up = u.parent_widget();
        }
        (640.0, 480.0)
    }

    pub fn get(&self, n: &str) -> Value {
        if n == "rotate_v" && self.is("ModelFace") {
            return self.get("model_rotate_v"); // one speed by two names (0x2BBCC0)
        }
        if let Some(i) = rect_index(n) {
            let mut r = self.data.borrow().rect("geometry");
            if r.is_none() && i >= 2 {
                // it fills its parent
                let mut up = self.parent_widget();
                while let (Some(u), None) = (up.clone(), r) {
                    if let Some(g) = u.data.borrow().rect("geometry") {
                        r = Some(Rect { x: 0.0, y: 0.0, w: g.w, h: g.h });
                    }
                    up = u.parent_widget();
                }
            }
            let r = r.unwrap_or_default();
            return Value::Float([r.x, r.y, r.w, r.h][i]);
        }
        if n == "active" || n == "insensitive" {
            // A face has its parent's state from its last picture on.
            let mut from = self.rc();
            while from.is_face() {
                match from.parent_widget() {
                    Some(up) => from = up,
                    None => break,
                }
            }
            let bit = if n == "active" { ACTIVE } else { INSENSITIVE };
            return Value::Int((from.state.get() & bit != 0) as i32);
        }
        if n == "can_focus" {
            return Value::Int(self.can_focus() as i32);
        }
        let d = self.data.borrow();
        let p = d.find(n).filter(|p| !p.values.is_empty());
        let Some(p) = p else {
            drop(d);
            if n == "visible" {
                return Value::Int(1);
            }
            if n == "alpha" {
                return Value::Float(own_alpha(self));
            }
            if matches!(n, "opacity" | "scale_x" | "scale_y" | "sx" | "sy") {
                return Value::Float(1.0);
            }
            if matches!(n, "text" | "key" | "image_path" | "movie_name" | "car_code" | "tooltip_key") {
                return Value::string("");
            }
            if n == "value" && (self.is("TextFace") || self.is("ToolTipFace") || self.is("InputTextFace")) {
                // A text face without a value gives its key: Prologue's car page keeps the formats of its figures there
                // ("%Cfff%d %C222%s") and hands `face.value` to getCatPs and the others. ❓ From the scripts' use.
                let d = self.data.borrow();
                if let Some(key) = d.find("key")
                    && !key.values.is_empty()
                    && key.ty == "string"
                {
                    return Value::string(key.values[0].clone());
                }
                return Value::string("");
            }
            return if float_attribute(n) { Value::Float(0.0) } else { Value::Int(0) };
        };
        if p.ty == "string" {
            return Value::string(p.values[0].clone());
        }
        if p.values.len() == 1 {
            let v = number_value(&p.values[0]);
            return if float_attribute(n) { Value::Float(v.as_float()) } else { v };
        }
        Value::array(p.values.iter().map(|s| number_value(s)).collect())
    }

    pub fn set(&self, n: &str, v: &Value) {
        if n == "active" || n == "insensitive" {
            self.set_state(if n == "active" { ACTIVE } else { INSENSITIVE }, v.truthy());
            self.set_property(n, &Value::Int(v.truthy() as i32));
            return;
        }
        if n == "index"
            && let Some(h) = self.hooks()
        {
            h.set_index(&self.rc(), if v.is_number() { v.as_float() as i32 } else { 0 }, false);
            return;
        }
        // A text's scale set after adjustScale() is the one drawn (the Replay Theater's titles).
        let bit = match n {
            "scale_x" => 1,
            "scale_y" => 2,
            _ => 0,
        };
        if bit != 0 && self.data.borrow().has("adjust_scale") {
            let was = self.data.borrow().number("adjust_scale", 0.0) as i32;
            self.set_property("adjust_scale", &Value::Int(was & !bit));
        }
        self.set_property(n, v);
        if rect_index(n).is_some_and(|i| i >= 2) {
            self.faces_follow(); // (a face's rectangle is a share of its parent's)
        }
        if n == "index" && is_select_box(self) {
            crate::classes::select_box_layout(self, true);
        }
        // A text given directly replaces the one looked up by key.
        if n == "text" && v.is_nil() {
            self.set_property("text", &Value::string(""));
        }
    }

    /// The value alone, with nothing the program does on a change.
    pub fn set_property(&self, n: &str, v: &Value) {
        if n == "rotate_v" && self.is("ModelFace") {
            return self.set_property("model_rotate_v", v);
        }
        if let Some(i) = rect_index(n) {
            let filled = self.filled_size();
            let mut d = self.data.borrow_mut();
            if !d.has("geometry") {
                // Until now it filled its parent: it keeps that size.
                let made = d.property_mut("geometry", "rectangle");
                made.ty = "rectangle".into();
                made.values = vec!["0".into(), "0".into(), number_text(filled.0), number_text(filled.1)];
            }
            let g = d.property_mut("geometry", "rectangle");
            g.values.resize(4, "0".into());
            g.values[i] = number_text(v.as_float());
            return;
        }
        // A face's text is text: a number given to it is kept as the number's text (the quick menus' tooltip: Laps.text =
        // quick_work.Laps; Laps.text += translate("lap")).
        if n == "text" && v.is_number() {
            return self.set_property(n, &Value::string(v.to_text()));
        }
        let mut d = self.data.borrow_mut();
        match v {
            Value::Str(s) => {
                let p = d.property_mut(n, "string");
                p.ty = "string".into();
                p.values = vec![s.to_string()];
                p.is_list = false;
                p.items.clear();
            }
            Value::Int(_) | Value::Float(_) => {
                let p = d.property_mut(n, "digit");
                p.ty = "digit".into();
                p.values = vec![match v {
                    Value::Int(i) => i.to_string(),
                    _ => number_text(v.as_float()),
                }];
                p.is_list = false;
                p.items.clear();
            }
            Value::Array(list) => {
                let p = d.property_mut(n, "vector");
                p.values.clear();
                for item in list.borrow().iter() {
                    // A list of pairs (a graph face's points) is kept as its numbers in order.
                    if let Value::Array(pair) = item {
                        for v2 in pair.borrow().iter() {
                            p.values.push(number_text(if v2.is_number() { v2.as_float() } else { 0.0 }));
                        }
                    } else {
                        p.values.push(number_text(if item.is_number() { item.as_float() } else { 0.0 }));
                    }
                }
            }
            Value::Nil => {
                if let Some(p) = d.properties.iter_mut().find(|p| p.name == n) {
                    p.values.clear();
                }
            }
            _ => {}
        }
    }

    // -----------------------------------------------------------------------------------------
    // Packing, on a copy of the widgets' data
    // -----------------------------------------------------------------------------------------

    fn snapshot(&self, tree: &mut PackTree, parent: Option<usize>, order: &mut Vec<Rc<LiveWidget>>) {
        let id = tree.add_node(self.data.borrow().clone(), parent);
        order.push(self.rc());
        for c in self.children.borrow().iter() {
            c.snapshot(tree, Some(id), order);
        }
    }

    /// Runs `f` on a copy of this widget and what is under it, then keeps what it changed.
    fn on_tree(&self, f: impl FnOnce(&mut PackTree)) {
        let (mut tree, mut order) = (PackTree::new(), Vec::new());
        self.snapshot(&mut tree, None, &mut order);
        f(&mut tree);
        for (i, w) in order.iter().enumerate() {
            *w.data.borrow_mut() = tree.data(i).clone();
        }
    }

    /// Sizes and places the widgets of this page that are packed by their boxes (every picture, in the program).
    pub fn pack(&self, rules: Rules) {
        self.on_tree(|t| pack_page_with(t, 0, rules));
    }

    /// The faces under it: their parents' sizes they are fractions of.
    pub fn note_face_sizes(&self) {
        self.on_tree(|t| note_face_sizes(t, 0));
    }

    /// Its faces sized anew after its own size changed.
    pub fn faces_follow(&self) {
        self.on_tree(|t| crate::packing::faces_follow(t, 0));
    }
}

// ---------------------------------------------------------------------------------------------
// What the scripts call on a widget
// ---------------------------------------------------------------------------------------------

/// An attribute of a widget that is one of its layout's properties.
struct PropertyRef {
    widget: RefCell<Option<Rc<LiveWidget>>>,
    name: String,
}

impl Reference for PropertyRef {
    fn get(&self, _vm: &mut Vm) -> R<Value> {
        Ok(self.widget.borrow().as_ref().map_or(Value::Nil, |w| w.get(&self.name)))
    }
    fn set(&self, _vm: &mut Vm, v: &Value) -> R<()> {
        if let Some(w) = self.widget.borrow().as_ref() {
            w.set(&self.name, v);
        }
        Ok(())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn clear(&self) {
        *self.widget.borrow_mut() = None;
    }
}

pub(crate) fn constant(v: Value) -> Rc<dyn Reference> {
    Variable::new(v)
}

fn sibling(w: &Rc<LiveWidget>, step: isize, windows_only: bool) -> Option<Rc<LiveWidget>> {
    let up = w.parent_widget()?;
    let kids = up.children.borrow();
    let it = kids.iter().position(|c| Rc::ptr_eq(c, w))? as isize;
    let mut at = it + step;
    while at >= 0 && (at as usize) < kids.len() {
        let c = &kids[at as usize];
        if !windows_only || c.is_composite() {
            return Some(c.clone());
        }
        at += step;
    }
    None
}

fn edge_child(w: &Rc<LiveWidget>, first: bool, windows_only: bool) -> Option<Rc<LiveWidget>> {
    let kids = w.children.borrow();
    if first {
        kids.iter().find(|c| !windows_only || c.is_composite()).cloned()
    } else {
        kids.iter().rev().find(|c| !windows_only || c.is_composite()).cloned()
    }
}

/// The widget argument of appendChild(context, widget) / appendChild(widget), and the like: the `skip`-th widget among them.
fn widget_arg(a: Args, skip: usize) -> Option<Rc<LiveWidget>> {
    a.iter().filter_map(widget_of).nth(skip)
}

type NativeBox = Box<dyn Fn(&mut Vm, &Value, Args) -> R<Value>>;

/// MWidget's and MComposite's members (the program's tables at 0x258670 and 0x205C80).
fn common_member(w: &Rc<LiveWidget>, n: &str) -> Option<Rc<dyn Reference>> {
    let func = |f: NativeBox| constant(Vm::native(n, f));
    match n {
        "next" => return Some(constant(widget_value(sibling(w, 1, false).as_ref()))),
        "prev" => return Some(constant(widget_value(sibling(w, -1, false).as_ref()))),
        "next_window" => return Some(constant(widget_value(sibling(w, 1, true).as_ref()))),
        "prev_window" => return Some(constant(widget_value(sibling(w, -1, true).as_ref()))),
        "is_composite" => return Some(constant(Value::Int(w.is_composite() as i32))),
        "is_face" => return Some(constant(Value::Int(w.is_face() as i32))),
        "context" | "window_context" => return Some(constant(w.hooks().map_or(Value::Nil, |h| h.context()))),
        "actor" => {
            let (r, wr) = (Rc::downgrade(w), Rc::downgrade(w));
            let read = move || match r.upgrade().and_then(|s| s.actor.borrow().clone()) {
                Some(a) => object_value(a),
                None => Value::Nil,
            };
            let write: crate::native::Write = Box::new(move |_, v| {
                if let Some(s) = wr.upgrade() {
                    crate::actors::attach_actor(&s, v);
                }
            });
            let a: Rc<dyn Reference> = Accessor::new(read, Some(write));
            return Some(a);
        }
        "getActor" => {
            let w = w.clone();
            return Some(func(Box::new(move |_, _, _| {
                Ok(match w.actor.borrow().clone() {
                    Some(a) => object_value(a),
                    None => Value::Nil,
                })
            })));
        }
        "setActor" => {
            let w = w.clone();
            return Some(func(Box::new(move |_, _, a| {
                crate::actors::attach_actor(&w, a.first().unwrap_or(&Value::Nil));
                Ok(Value::Nil)
            })));
        }
        _ => {}
    }
    // setColor(color, index = -1) on a colored face (mColorFace's and mColorWindow's, 0x284FB8 / 0x286210): an MColorObject's
    // r, g, b, a (0..1) into every one of its colors, or with an index into that one (the last past the end); a face with none
    // takes it as its one color. (Also on a text face: Prologue's paint page tints its color balls so,
    // chip["base"].setColor(car.getColors()[i]).)
    if n == "setColor"
        && [
            "ColorFace",
            "ColorWindow",
            "GraphFace",
            "ImageFace",
            "FrameImageFace",
            "MovieFace",
            "ProgressFace",
            "TextFace",
        ]
        .iter()
        .any(|t| w.is(t))
    {
        let w = w.clone();
        return Some(func(Box::new(move |vm, _, a| {
            if a.is_empty() || a[0].kind() != Kind::Object {
                return Ok(Value::Nil);
            }
            let mut part = |c: &str, otherwise: f32| -> R<f32> {
                let v = vm.attribute(&a[0], c)?;
                Ok(if v.is_number() { v.as_float().clamp(0.0, 1.0) } else { otherwise })
            };
            let mut rgba = Property { ty: "RGBA".into(), ..Property::default() };
            for f in [part("r", 1.0)?, part("g", 1.0)?, part("b", 1.0)?, part("a", 1.0)?] {
                rgba.values.push(((f * 255.0).round() as i32).to_string());
            }
            let mut d = w.data.borrow_mut();
            let p = d.property_mut("color", "");
            if p.items.is_empty() {
                p.ty.clear();
                p.values.clear();
                p.widgets.clear();
                p.is_list = true;
                p.items = vec![rgba];
                return Ok(Value::Nil);
            }
            let index = if a.len() > 1 && a[1].is_number() { a[1].as_float() as i32 } else { -1 };
            if index < 0 {
                for item in p.items.iter_mut() {
                    *item = rgba.clone();
                }
            } else {
                let last = p.items.len() - 1;
                p.items[(index as usize).min(last)] = rgba;
            }
            Ok(Value::Nil)
        })));
    }
    // (Prologue's scripts name it getDeepCopy.)
    if n == "doCopy" || n == "getDeepCopy" {
        let w = w.clone();
        return Some(func(Box::new(move |_, _, _| Ok(w.copy().value()))));
    }
    // Reads its properties again (a picture's path changed): nothing is kept here that needs it.
    if n == "doInitialize" {
        return Some(func(Box::new(|_, _, _| Ok(Value::Nil))));
    }
    // interpolateX(target, ratio): moves a ratio of the way; within one unit it arrives and gives 1 (the program's 0x25BFE0).
    if n == "interpolateX" || n == "interpolateY" {
        let axis = if n == "interpolateX" { "x" } else { "y" };
        let w = w.clone();
        return Some(func(Box::new(move |_, _, a| {
            let (target, ratio) = (arg_number(a, 0, 0.0), arg_number(a, 1, 1.0));
            let mut v = w.get(axis).as_float();
            let there = interpolate(&mut v, target, ratio);
            w.set_property(axis, &Value::Float(v));
            Ok(Value::Int(there as i32))
        })));
    }
    if !w.is_composite() {
        return None;
    }
    match n {
        "first" => Some(constant(widget_value(edge_child(w, true, false).as_ref()))),
        "last" => Some(constant(widget_value(edge_child(w, false, false).as_ref()))),
        "first_window" => Some(constant(widget_value(edge_child(w, true, true).as_ref()))),
        "last_window" => Some(constant(widget_value(edge_child(w, false, true).as_ref()))),
        // (context, widget) or (widget)
        "appendChild" | "movetoLast" => {
            let w = w.clone();
            Some(func(Box::new(move |_, _, a| {
                if let Some(c) = widget_arg(a, 0) {
                    w.append(&c, None);
                }
                Ok(Value::Nil)
            })))
        }
        // (widget, before) or (context, widget, before)
        "insertChild" => {
            let w = w.clone();
            Some(func(Box::new(move |_, _, a| {
                if let Some(c) = widget_arg(a, 0) {
                    let before = widget_arg(a, 1);
                    w.append(&c, before.as_deref());
                }
                Ok(Value::Nil)
            })))
        }
        "removeChild" => {
            let w = w.clone();
            Some(func(Box::new(move |_, _, a| {
                if let Some(c) = widget_arg(a, 0) {
                    w.remove(&c);
                }
                Ok(Value::Nil)
            })))
        }
        // (new, old)
        "replaceChild" => {
            let w = w.clone();
            Some(func(Box::new(move |_, _, a| {
                if let (Some(c), Some(old)) = (widget_arg(a, 0), widget_arg(a, 1)) {
                    w.append(&c, Some(&old));
                    w.remove(&old);
                }
                Ok(Value::Nil)
            })))
        }
        "clearChildren" | "clearWindow" => {
            let w = w.clone();
            let clear_all = n == "clearChildren";
            Some(func(Box::new(move |_, _, _| {
                if clear_all {
                    w.remove_children();
                    // A select box emptied starts again at its first row (0x2DB870).
                    if is_select_box(&w) {
                        w.set_property("index", &Value::Int(0));
                    }
                } else {
                    // The windows go; the faces (the box's own pictures) stay.
                    let gone: Vec<Rc<LiveWidget>> =
                        w.children.borrow().iter().filter(|c| c.is_composite()).cloned().collect();
                    for c in &gone {
                        w.remove(c);
                    }
                }
                if let Some(h) = w.hooks() {
                    h.children_changed(&w);
                }
                Ok(Value::Nil)
            })))
        }
        "countChild" => {
            let w = w.clone();
            Some(func(Box::new(move |_, _, _| Ok(Value::Int(w.children.borrow().len() as i32)))))
        }
        "getChild" => {
            let w = w.clone();
            Some(func(Box::new(move |_, _, a| {
                let i = arg_int(a, 0, -1);
                let kids = w.children.borrow();
                Ok(if i >= 0 && (i as usize) < kids.len() { kids[i as usize].value() } else { Value::Nil })
            })))
        }
        _ => None,
    }
}

impl Heap for LiveWidget {
    fn member(&self, vm: &mut Vm, this: &Value, n: &str) -> R<Option<Rc<dyn Reference>>> {
        if let Some(cell) = self.module.find(n) {
            return Ok(Some(cell)); // script functions, children, statics
        }
        let extra = self.extras.borrow().get(n).cloned();
        if extra.is_some() {
            return Ok(extra);
        }
        let me = self.rc();
        if n == "name" {
            let (r, w) = (Rc::downgrade(&me), Rc::downgrade(&me));
            let read = move || Value::string(r.upgrade().map(|s| s.name()).unwrap_or_default());
            let write: crate::native::Write = Box::new(move |_, v| {
                if let Some(s) = w.upgrade() {
                    s.rename(&v.to_text());
                }
            });
            let a: Rc<dyn Reference> = Accessor::new(read, Some(write));
            return Ok(Some(a));
        }
        if let Some(r) = common_member(&me, n) {
            return Ok(Some(r));
        }
        if self.hooks().is_some()
            && let Some(r) = crate::members::widget_class_member(&me, n)
        {
            return Ok(Some(r));
        }
        if self.data.borrow().has(n) || class_attribute(n) {
            let r: Rc<dyn Reference> = Rc::new(PropertyRef { widget: RefCell::new(Some(me)), name: n.to_string() });
            return Ok(Some(r));
        }
        if let Some(r) = vm.builtin_member(this, n)? {
            return Ok(Some(r));
        }
        if vm.probing() {
            return Ok(None);
        }
        // Anything else of the program's is a stand-in, kept so a value assigned to it stays.
        let v = if vm.stub_natives && !self.by_name.get() {
            vm.make_stub(&format!("{}.{n}", self.ty()))?
        } else {
            Value::Nil
        };
        let cell: Rc<dyn Reference> = Variable::new(v);
        self.extras.borrow_mut().insert(n.to_string(), cell.clone());
        Ok(Some(cell))
    }

    /// widget["label"]: a child or an attribute by name; nil when the widget has nothing of that name (the scripts ask
    /// `w["label"] != nil` of every widget of a page), and a value assigned to it stays.
    fn element(&self, vm: &mut Vm, this: &Value, n: &str) -> R<Option<Rc<dyn Reference>>> {
        let was = self.by_name.replace(true);
        let r = self.member(vm, this, n);
        self.by_name.set(was);
        r
    }

    fn dotted(&self, vm: &mut Vm, this: &Value, n: &str) -> R<Option<Rc<dyn Reference>>> {
        let me = self.rc();
        if self.hooks().is_some() {
            if n == "popup"
                && self.is("ScaleBar")
                && let Some(r) = crate::members::widget_class_member(&me, n)
            {
                return Ok(Some(r));
            }
            // A list box's callbacks are its own attributes before its script's names: the music list's
            // `list_box.visible_callback = visible_callback` gives the box the function of the same name.
            if matches!(n, "visible_callback" | "update_callback" | "focus_callback")
                && self.is("ListBox")
                && let Some(r) = crate::members::widget_class_member(&me, n)
            {
                return Ok(Some(r));
            }
        }
        self.member(vm, this, n)
    }

    fn describe(&self) -> String {
        format!("<{} {}>", self.ty(), self.module.path())
    }

    fn clear(&self) {
        self.teardown();
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn module(&self) -> Option<Rc<Module>> {
        Some(self.module.clone())
    }
}
