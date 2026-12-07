// Translated from GT4 Revisited src/gt4r/menu/runtime.cpp and runtime.h
// Copyright (c) 2026 Matthew Pulsipher and the GT4 Revisited contributors (MIT, see ../LICENSE).
//
// The original's `Runtime` owns the interpreter. Here the interpreter is the caller's: every method that may run a script takes
// the `&mut Vm` (the natives a script calls are given it, so they hand it on). The runtime is shared (`Rc<Runtime>`: the
// widgets and the natives hold it weakly), so its state is in cells; no borrow of them is held while a script runs.
//
// Not translated yet (each needs a part of the game that is not here, and is listed in docs/RUNTIME.md): the game's own objects
// (`install_game_natives`, race and logger natives, the fallback world), the options file, the saved-games dialogs of
// no_card.h (`card_answer`, `autosave`, `load_saved_game`), the photo film, the replay list, and the car faces' models.

//! The menus running: pages, the focus, the event thread, the pad's keys, and the contexts the scripts call.

use crate::actors::*;
use crate::classes::*;
use crate::layout::{Rect, Widget};
use crate::native::{Object, arg_int, arg_number, arg_text, object_value};
use crate::packing::Rules;
use crate::project::{FileReader, FolderLister, Project};
use crate::vm::{Args, Heap, Module, R, Task, TaskState, Value, Vm};
use crate::widget::{FOCUS, Key, LiveWidget, PRELIGHT, RuntimeHooks, widget_of, widget_value};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::rc::{Rc, Weak};

type W = Rc<LiveWidget>;

const MAX_LOG: usize = 400;
/// Events and calls the event thread goes through in a frame.
const MAX_STEPS_PER_FRAME: usize = 256;
/// Instructions a script may run before it must wait or end.
const CALL_BUDGET: u64 = 40_000_000;
/// The cursor and the dialogs every project uses.
const COMMON_PROJECT: &str = "cursor";

// ---------------------------------------------------------------------------------------------
// Keys
// ---------------------------------------------------------------------------------------------

struct KeyCode {
    key: Key,
    name: &'static str,
    sym: i32,
}

/// The program's key table (US 1.01: 0x6192A0, pairs of pad mask and code). The codes of the buttons other than the directions,
/// accept, cancel and start are named for what the scripts do with them.
const KEYS: [KeyCode; 14] = [
    KeyCode { key: Key::Up, name: "up", sym: 0xFF52 },
    KeyCode { key: Key::Down, name: "down", sym: 0xFF54 },
    KeyCode { key: Key::Left, name: "left", sym: 0xFF51 },
    KeyCode { key: Key::Right, name: "right", sym: 0xFF53 },
    KeyCode { key: Key::Accept, name: "accept", sym: 0xFF0D },
    KeyCode { key: Key::Cancel, name: "cancel", sym: 0xFF1B },
    KeyCode { key: Key::Start, name: "start", sym: 0xFF8D },
    KeyCode { key: Key::Select, name: "select", sym: 0xFF63 },
    KeyCode { key: Key::L1, name: "l1", sym: 0xFFC8 },
    KeyCode { key: Key::R1, name: "r1", sym: 0xFFD2 },
    KeyCode { key: Key::L2, name: "l2", sym: 0xFFC9 },
    KeyCode { key: Key::R2, name: "r2", sym: 0xFFD3 },
    KeyCode { key: Key::Square, name: "square", sym: 0xFFFF },
    KeyCode { key: Key::Triangle, name: "triangle", sym: 0xFF13 },
];

pub fn keysym(k: Key) -> i32 {
    KEYS.iter().find(|c| c.key == k).map_or(0, |c| c.sym)
}

pub fn key_name(k: Key) -> &'static str {
    KEYS.iter().find(|c| c.key == k).map_or("?", |c| c.name)
}

pub fn key_by_name(name: &str) -> Option<Key> {
    if let Some(c) = KEYS.iter().find(|c| c.name == name) {
        return Some(c.key);
    }
    match name {
        "cross" => Some(Key::Accept),
        _ => None,
    }
}

/// The pad as the menu port reads it ("GameMenuPortGT4PS2-1", its table at 0x64D2A0).
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Pad {
    pub buttons: u32,
    /// -1 .. 1: right x, right y, left x, left y.
    pub sticks: [f32; 4],
}

impl Pad {
    pub const UP: u32 = 1;
    pub const DOWN: u32 = 2;
    pub const LEFT: u32 = 4;
    pub const RIGHT: u32 = 8;
    pub const TRIANGLE: u32 = 0x10;
    pub const CROSS: u32 = 0x20;
    pub const SQUARE: u32 = 0x40;
    pub const CIRCLE: u32 = 0x80;
    pub const L1: u32 = 0x100;
    pub const L2: u32 = 0x200;
    pub const L3: u32 = 0x400;
    pub const R1: u32 = 0x800;
    pub const R2: u32 = 0x1000;
    pub const R3: u32 = 0x2000;
    pub const START: u32 = 0x4000;
    pub const SELECT: u32 = 0x8000;
}

/// One call of `main::sound` (or of its `midi` and `stream` objects) by a script: the place a sound player is wired in.
#[derive(Clone, Debug)]
pub struct SoundCall {
    /// "sound", "sound.midi", "sound.stream".
    pub object: String,
    /// "play", "load", "startStream", ...
    pub method: String,
    pub args: Vec<Value>,
}

impl SoundCall {
    /// "sound.play(ok)".
    pub fn text(&self) -> String {
        let args: Vec<String> = self.args.iter().map(Value::to_text).collect();
        format!("{}.{}({})", self.object, self.method, args.join(", "))
    }
}

// ---------------------------------------------------------------------------------------------
// What a runtime is made with, and the game's state it reads
// ---------------------------------------------------------------------------------------------

pub struct RuntimeConfig {
    /// `menu::MSystem::GetRegionCode()`.
    pub region: String,
    /// The projects' language folder.
    pub language: String,
    /// The disc's folders (the car database's).
    pub list: Option<FolderLister>,
    /// Where the options are kept ("": not kept).
    pub data_dir: String,
    /// A console's memory card and its dialogs (the original's pages), instead of saves of their own.
    pub console_card: bool,
    /// How the boxes pack: `Retail` is the C++ port's, `Beta` the Spec II layouts'.
    pub pack_rules: Rules,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        RuntimeConfig {
            region: "us".into(),
            language: "US".into(),
            list: None,
            data_dir: String::new(),
            console_card: false,
            pack_rules: Rules::Retail,
        }
    }
}

/// A race the scripts ask for.
#[derive(Clone, Default, Debug)]
pub struct RaceRequest {
    pub sequence: String,
    pub course: String,
    pub car: String,
    pub paint: i32,
    pub max_entry: i32,
    pub laps: i32,
    pub race: String,
    pub garage_slot: i32,
}

/// The part of the game's state the runtime reads and writes (the original's `GameState`, whose rest is the game's objects).
#[derive(Default)]
pub struct GameState {
    pub money: i64,
    pub next_menu_project: String,
    pub last_menu_project: String,
    pub next_menu_arg: String,
    pub last_menu_arg: String,
    pub next_sequence: String,
    pub last_sequence: String,
    pub sequence_asked: bool,
    pub menu_result: String,
    pub card_action: i32,
    pub replay_file: String,
    pub race: RaceRequest,
}

enum EventKind {
    Key,
    Script,
    Call,
}

struct Event {
    kind: EventKind,
    key: Key,
    /// A Key let go.
    release: bool,
    /// A Key still held.
    repeat: bool,
    /// An MScriptEvent / MFunctionEvent.
    value: Value,
    /// A Call's.
    callee: Value,
    args: Vec<Value>,
    what: String,
}

impl Event {
    fn call(callee: Value, args: Vec<Value>, what: String) -> Event {
        Event {
            kind: EventKind::Call,
            key: Key::Accept,
            release: false,
            repeat: false,
            value: Value::Nil,
            callee,
            args,
            what,
        }
    }
}

type Done = Box<dyn FnOnce(&mut Vm, &Value)>;
type DoneChain = Box<dyn FnOnce(&mut Vm, bool)>;
type Then = Box<dyn FnOnce(&mut Vm)>;
/// What is told of each sound call.
pub type SoundSink = Box<dyn Fn(&SoundCall)>;
/// A native a script reaches: its interpreter, the value it is asked of, its arguments.
type Native = Rc<dyn Fn(&mut Vm, &Value, Args) -> R<Value>>;
type Installer = Rc<dyn Fn(&Rc<Runtime>, &mut Vm, &Rc<Module>)>;

struct Running {
    task: Option<Task>,
    done: Option<Done>,
    what: String,
    /// Inside enterEventLoop: events go on being handled above it.
    looping: bool,
}

/// What a key press goes through: the widgets from the focus up to the page, each seeing it as its class and then its script.
struct KeyRun {
    chain: Vec<W>,
    k: Cell<Key>,
    event: Rc<Object>,
    ev: Value,
    page: W,
}

fn up(w: &Weak<Runtime>) -> Rc<Runtime> {
    w.upgrade().expect("the runtime lives as long as its scripts run")
}

fn is_function(v: &Value) -> bool {
    matches!(v, Value::Function(_))
}

/// A widget's script function by name.
fn script_function(w: &LiveWidget, name: &str) -> Option<Value> {
    let v = w.module.members.borrow().get(name)?.get_value();
    is_function(&v).then_some(v)
}

fn same_widget(a: &Option<W>, b: &Option<W>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Rc::ptr_eq(a, b),
        _ => false,
    }
}

fn same_heap(a: &dyn Heap, b: &dyn Heap) -> bool {
    std::ptr::addr_eq(a as *const dyn Heap, b as *const dyn Heap)
}

pub struct Runtime {
    me: Weak<Runtime>,
    read: FileReader,
    config: RefCell<RuntimeConfig>,
    pub game: RefCell<GameState>,
    booted: Cell<bool>,
    /// is_prologue(): -1 not yet asked.
    prologue: Cell<i32>,
    project: RefCell<Option<Rc<Project>>>,
    common: RefCell<Option<Rc<Project>>>,
    added_text: RefCell<BTreeMap<String, BTreeMap<String, String>>>,
    root_widget: RefCell<Option<W>>,
    common_widget: RefCell<Option<W>>,
    project_name: RefCell<String>,
    pages: RefCell<Vec<W>>,
    render_context: Value,
    events: RefCell<VecDeque<Event>>,
    /// The event thread's calls: the last is the one running.
    running: RefCell<Vec<Running>>,
    actors: RefCell<Vec<Weak<dyn Heap>>>,
    watchers: RefCell<Vec<Rc<dyn Heap>>>,
    due_watchers: RefCell<VecDeque<Rc<dyn Heap>>>,
    /// The frame whose loop turn has stepped the watchers.
    watchers_turn: Cell<u64>,
    log: RefCell<VecDeque<String>>,
    sounds: RefCell<Vec<SoundCall>>,
    frame: Cell<u64>,
    last_input_frame: Cell<u64>,
    motion_frame: Cell<u64>,
    key_repeated: Cell<bool>,
    /// The widget the cursor last went into (its onEnter).
    entered: RefCell<Weak<LiveWidget>>,
    finished: Cell<bool>,
    /// The part of the game running: "boot", then "menu".
    sequence: RefCell<String>,
    pumping: Cell<u32>,
    autosave_due: Cell<bool>,
    saves_asked: Cell<bool>,
    pad: Cell<Pad>,
    pad_last: Cell<Pad>,
    installers: RefCell<Vec<Installer>>,
    pub on_sound: RefCell<Option<SoundSink>>,
    /// Notes every call the event thread makes and every key it handles in the log.
    pub trace_calls: Cell<bool>,
    /// MMovieFace::expandAlpha(on).
    pub movie_expand_alpha: Cell<bool>,
    /// Whether a transition that has covered the page may start coming in; none: at once.
    pub transition_ready: RefCell<Option<Box<dyn Fn() -> bool>>>,
    /// Whether the pages have been drawn since a transition started going out; none: at once.
    pub transition_shown: RefCell<Option<Box<dyn Fn() -> bool>>>,
}

impl Runtime {
    /// A runtime and the interpreter it runs scripts in.
    pub fn new(read: FileReader, config: RuntimeConfig) -> (Rc<Runtime>, Vm) {
        let render = Object::new("MRenderContext");
        let render_context = object_value(render.clone());
        let rt = Rc::new_cyclic(|me| Runtime {
            me: me.clone(),
            read: read.clone(),
            config: RefCell::new(config),
            game: RefCell::new(GameState::default()),
            booted: Cell::new(false),
            prologue: Cell::new(-1),
            project: RefCell::new(None),
            common: RefCell::new(None),
            added_text: RefCell::new(BTreeMap::new()),
            root_widget: RefCell::new(None),
            common_widget: RefCell::new(None),
            project_name: RefCell::new(String::new()),
            pages: RefCell::new(Vec::new()),
            render_context,
            events: RefCell::new(VecDeque::new()),
            running: RefCell::new(Vec::new()),
            actors: RefCell::new(Vec::new()),
            watchers: RefCell::new(Vec::new()),
            due_watchers: RefCell::new(VecDeque::new()),
            watchers_turn: Cell::new(u64::MAX),
            log: RefCell::new(VecDeque::new()),
            sounds: RefCell::new(Vec::new()),
            frame: Cell::new(0),
            last_input_frame: Cell::new(0),
            motion_frame: Cell::new(0),
            key_repeated: Cell::new(false),
            entered: RefCell::new(Weak::new()),
            finished: Cell::new(false),
            sequence: RefCell::new("boot".into()),
            pumping: Cell::new(0),
            autosave_due: Cell::new(false),
            saves_asked: Cell::new(false),
            pad: Cell::new(Pad::default()),
            pad_last: Cell::new(Pad::default()),
            installers: RefCell::new(Vec::new()),
            on_sound: RefCell::new(None),
            trace_calls: Cell::new(false),
            movie_expand_alpha: Cell::new(false),
            transition_ready: RefCell::new(None),
            transition_shown: RefCell::new(None),
        });
        let list = rt.config.borrow().list.clone();
        let reader = read.clone();
        let mut vm = Vm::new(Some(Rc::new(move |name: &str| -> Option<Vec<u8>> {
            let mut path = name.trim_start_matches('/').to_string();
            path.push_str(".adc");
            if let Some(file) = reader(&path) {
                return Some(file);
            }
            // A project's script names files of the disc's top beside its own (gtmode's "usedcar/US_used0000" is
            // usedcar/US_used0000.adc). ❓ The program's search is not read.
            if path.starts_with("projects/")
                && let Some(second) = path[9..].find('/').map(|i| i + 9)
                && path[second + 1..].contains('/')
                && let Some(file) = reader(&path[second + 1..])
            {
                return Some(file);
            }
            // The scripts name some files in another case than the disc has them ("us_carlist" for
            // projects/boot/US_carlist.adc).
            let list = list.as_ref()?;
            let folder = path.rfind('/').map_or(String::new(), |s| path[..=s].to_string());
            let wanted = path[folder.len()..].to_lowercase();
            list(&folder).into_iter().find(|e| e.to_lowercase() == wanted).and_then(|e| reader(&format!("{folder}{e}")))
        })));
        // What is not written stands in and is counted.
        vm.stub_natives = true;
        rt.install_natives(&mut vm, &render);
        (rt, vm)
    }

    fn weak(&self) -> Weak<Runtime> {
        self.me.clone()
    }

    fn hooks(&self) -> Weak<dyn RuntimeHooks> {
        self.me.clone()
    }

    pub fn config(&self) -> std::cell::Ref<'_, RuntimeConfig> {
        self.config.borrow()
    }

    pub fn language(&self) -> String {
        self.config.borrow().language.clone()
    }

    pub fn region(&self) -> String {
        self.config.borrow().region.clone()
    }

    pub fn reader(&self) -> &FileReader {
        &self.read
    }

    /// Adds what a part of the game (its objects, the race's, the logger's) defines in the `menu` module, where
    /// `install_game_natives` and the like are called in the original.
    pub fn add_menu_installer(&self, f: Installer) {
        self.installers.borrow_mut().push(f);
    }

    pub fn booted(&self) -> bool {
        self.booted.get()
    }

    pub fn finished(&self) -> bool {
        self.finished.get()
    }

    pub fn sequence(&self) -> String {
        self.sequence.borrow().clone()
    }

    pub fn frame(&self) -> u64 {
        self.frame.get()
    }

    pub fn motion_frame(&self) -> u64 {
        self.motion_frame.get()
    }

    /// What happened, newest last: pages opened, sounds asked for, script errors.
    pub fn log(&self) -> Vec<String> {
        self.log.borrow().iter().cloned().collect()
    }

    /// Every sound call, in order (also noted in the log).
    pub fn sound_calls(&self) -> Vec<SoundCall> {
        self.sounds.borrow().clone()
    }

    /// `context`: the object the scripts' event functions are given.
    pub fn context(&self) -> Value {
        self.render_context.clone()
    }

    pub fn render_context(&self) -> Value {
        self.render_context.clone()
    }

    pub fn update_context(&self) -> Value {
        self.render_context.clone()
    }

    pub fn project(&self) -> Option<Rc<Project>> {
        self.project.borrow().clone()
    }

    pub fn common_project(&self) -> Option<Rc<Project>> {
        self.common.borrow().clone()
    }

    pub fn current_page(&self) -> Option<W> {
        self.pages.borrow().last().cloned()
    }

    pub fn focused(&self) -> Option<W> {
        self.current_page()?.focus.borrow().focus.upgrade()
    }

    /// What the cursor points at: the focused widget, a list box's focused row (0x2B3670).
    pub fn cursor_widget(&self) -> Option<W> {
        let focus = self.focused()?;
        if focus.is("ListBox") { list_cursor_row(&focus) } else { Some(focus) }
    }

    /// The project's module as a script has it (nil when none runs).
    pub fn project_value(&self) -> Value {
        widget_value(self.root_widget.borrow().as_ref())
    }

    pub fn root_widget(&self) -> Option<W> {
        self.root_widget.borrow().clone()
    }

    /// The player asked for the saved games' page: taken once.
    pub fn take_saves_asked(&self) -> bool {
        self.saves_asked.replace(false)
    }

    /// A text of ours for a key of a page of the text (a mod maker's name under "TunerName"), over every project's.
    pub fn add_text(&self, page: &str, key: &str, text: &str) {
        self.added_text.borrow_mut().entry(page.to_string()).or_default().insert(key.to_string(), text.to_string());
    }

    pub fn seconds_since_input(&self) -> f32 {
        (self.frame.get() - self.last_input_frame.get()) as f32 / 60.0
    }

    /// (A key the menus did not see: a demonstration left with one.)
    pub fn note_input(&self) {
        self.last_input_frame.set(self.frame.get());
    }

    /// Gran Turismo 4 Prologue's disc (its configuration script config-prologue).
    pub fn prologue(&self) -> bool {
        if self.prologue.get() < 0 {
            let on =
                (self.read)("config/config-prologue.adc").is_some() && (self.read)("config/config-main.adc").is_none();
            self.prologue.set(i32::from(on));
        }
        self.prologue.get() == 1
    }

    pub fn note(&self, line: impl Into<String>) {
        let line = line.into();
        if std::env::var_os("GT4R_MENU_LOG").is_some() {
            eprintln!("Menu: {line}");
        }
        let mut log = self.log.borrow_mut();
        log.push_back(line);
        while log.len() > MAX_LOG {
            log.pop_front();
        }
    }

    pub fn sound_call(&self, object: &str, method: &str, args: &[Value]) {
        // (The boot's check of the card plays its sound with the question, which is not asked.)
        if !self.config.borrow().console_card
            && object == "sound"
            && method == "play"
            && *self.project_name.borrow() == "boot"
            && self.current_page().is_some_and(|p| p.name() == "CheckRoot")
        {
            return;
        }
        let call = SoundCall { object: object.to_string(), method: method.to_string(), args: args.to_vec() };
        self.note(call.text());
        if let Some(f) = self.on_sound.borrow().as_ref() {
            f(&call);
        }
        let mut sounds = self.sounds.borrow_mut();
        sounds.push(call);
        if sounds.len() > 4096 {
            sounds.drain(..2048);
        }
    }

    // -----------------------------------------------------------------------------------------
    // The natives the menus' scripts reach
    // -----------------------------------------------------------------------------------------

    fn install_natives(&self, vm: &mut Vm, render: &Rc<Object>) {
        let w = self.weak();
        // The program's own modules, as the main script asks for them (`require "menu"`, `require "gt4app"` inside
        // `module menu`).
        let wm = w.clone();
        vm.add_native_module(
            "menu",
            Rc::new(move |vm: &mut Vm, into: &Rc<Module>| {
                let r = up(&wm);
                // The events a script queues: MScriptEvent(context, module, function name, arguments) and
                // MFunctionEvent(function, arguments...).
                into.define(
                    "MScriptEvent",
                    Vm::native("MScriptEvent", |_, _, a| {
                        let e = Object::new("MScriptEvent");
                        let nth = |i: usize| a.get(i).cloned().unwrap_or_default();
                        e.set("context", nth(0));
                        e.set("module", nth(1));
                        e.set("function", nth(2));
                        e.set("args", nth(3));
                        Ok(object_value(e))
                    }),
                );
                into.define(
                    "MFunctionEvent",
                    Vm::native("MFunctionEvent", |_, _, a| {
                        let e = Object::new("MFunctionEvent");
                        e.set("call", a.first().cloned().unwrap_or_default());
                        e.set("args", Value::array(a.iter().skip(1).cloned().collect()));
                        Ok(object_value(e))
                    }),
                );
                // MKeyPressEvent / MKeyReleaseEvent / MActivateEvent(context, widget[, keysym]): pushed by a script to a widget.
                for cls in ["MKeyPressEvent", "MKeyReleaseEvent", "MActivateEvent"] {
                    into.define(
                        cls,
                        Vm::native(cls, move |_, _, a| {
                            let e = Object::new(cls);
                            e.set("context", a.first().cloned().unwrap_or_default());
                            e.set("widget", a.get(1).cloned().unwrap_or_default());
                            e.set("keysym", a.get(2).cloned().unwrap_or(Value::integer(0)));
                            e.set("state", Value::integer(0));
                            e.set("port", Value::integer(0));
                            Ok(object_value(e))
                        }),
                    );
                }
                // MKeyEvent(keysym): an event a script makes itself.
                into.define(
                    "MKeyEvent",
                    Vm::native("MKeyEvent", |_, _, a| {
                        let e = Object::new("MKeyEvent");
                        e.set("keysym", a.first().cloned().unwrap_or(Value::integer(0)));
                        e.set("state", Value::integer(0));
                        e.set("port", Value::integer(0));
                        e.set("widget", Value::Nil);
                        Ok(object_value(e))
                    }),
                );
                // The manager the widget classes are registered with (script/MenuClassDefine).
                let wr = Rc::downgrade(&r);
                into.define(
                    "MManager",
                    Vm::native("MManager", move |_, _, _| {
                        let m = Object::new("MManager");
                        for nothing in ["registerClass", "registerPrototype", "registerPrototypes", "finishProject"] {
                            m.method(nothing, |_, _, _| Ok(Value::Nil));
                        }
                        for none in ["loadPrototype", "loadWidget", "getPrototype"] {
                            m.method(none, |_, _, _| Ok(Value::Nil));
                        }
                        let wr = wr.clone();
                        m.method("getUpdateContext", move |_, _, _| Ok(up(&wr).update_context()));
                        Ok(object_value(m))
                    }),
                );
                // The widget classes themselves, registered by name (Prologue's MenuClassDefine names the grid box MBox, the
                // later programs' MMBox).
                for cls in [
                    "MBlurFace",
                    "MBox",
                    "MButton",
                    "MCarFace",
                    "MColorChipFace",
                    "MColorFace",
                    "MColorWindow",
                    "MComposite",
                    "MEyetoyFace",
                    "MFBox",
                    "MFlashFace",
                    "MFrameImageFace",
                    "MGraphFace",
                    "MHBox",
                    "MImageFace",
                    "MInputNumberFace",
                    "MInputTextFace",
                    "MListBox",
                    "MLoggerFace",
                    "MMBox",
                    "MModelFace",
                    "MOptionMenu",
                    "MPhotoMapWindow",
                    "MPhotoRenderFace",
                    "MPhotoViewFace",
                    "MProgressFace",
                    "MProject",
                    "MRaceCourseMapFace",
                    "MRootWindow",
                    "MScaleBar",
                    "MSceneViewFace",
                    "MScrollArrow",
                    "MScrollBase",
                    "MScrollBox",
                    "MScrollPinch",
                    "MScrollWindow",
                    "MScrollable",
                    "MSelectBar",
                    "MSelectBox",
                    "MSlideShowFace",
                    "MSliderBar",
                    "MTextBoxFace",
                    "MTextFace",
                    "MToolTipFace",
                    "MVBox",
                    "MVirtualFace",
                    "MWidget",
                ] {
                    let m = Module::new(cls, None, true);
                    into.define(cls, Value::Module(m));
                }
                // MMovieFace's own functions: the movie player is not part of the menus here.
                {
                    let movie = Module::new("MMovieFace", None, true);
                    for f in ["initialize", "terminate", "preload", "loadIpic", "asyncSound", "setPause"] {
                        movie.define(f, Vm::native(&format!("MMovieFace::{f}"), |_, _, _| Ok(Value::Nil)));
                    }
                    let wr = Rc::downgrade(&r);
                    movie.define(
                        "expandAlpha",
                        Vm::native("MMovieFace::expandAlpha", move |_, _, a| {
                            up(&wr).movie_expand_alpha.set(a.first().is_some_and(Value::truthy));
                            Ok(Value::Nil)
                        }),
                    );
                    into.define("MMovieFace", Value::Module(movie));
                }
                install_actor_natives(r.hooks(), into);
                for f in r.installers.borrow().clone() {
                    f(&r, vm, into);
                }
                // Any other name of the program's is a stand-in.
                into.stubbed.set(true);
            }),
        );
        vm.add_native_module("gt4app", Rc::new(|_, _| {}));

        // The update context a project's onLoad is given, and the render context every page's event function is given (the
        // program's MUpdateContext at 0x24F7A0, MRenderContext at 0x22D228: the member names are its tables'). One object
        // stands for both here: Prologue's scripts, written before the two were told apart, open their pages and set the
        // transition on the context onLoad is given.
        let update = render.clone();
        let ctx = self.render_context.clone();
        update.method("createRenderContext", |_, _, _| Ok(Value::Nil));
        {
            let ctx = ctx.clone();
            update.method("getRenderContext", move |_, _, _| Ok(ctx.clone()));
        }
        {
            let w = w.clone();
            update.method("enterEventLoop", move |vm, _, _| {
                up(&w).enter_event_loop(vm);
                Ok(Value::Nil)
            });
        }
        {
            let w = w.clone();
            update.method("leaveEventLoop", move |_, _, _| {
                up(&w).leave_event_loop();
                Ok(Value::Nil)
            });
        }
        update.set("cursor_speed_ratio", Value::number(1.0));
        update.set("repeat_start", Value::integer(20));
        update.set("repeat_speed", Value::integer(4));
        // The pad held (the program's mask) and the sticks (channels 0 and 1 the right one's, 2 and 3 the left one's): set_pad.
        {
            let w = w.clone();
            update.method("getPadButtonState", move |_, _, a| {
                Ok(Value::integer(if arg_int(a, 0, 0) == 0 { up(&w).pad.get().buttons as i32 } else { 0 }))
            });
        }
        {
            let w = w.clone();
            update.method("getLastPadButtonState", move |_, _, a| {
                Ok(Value::integer(if arg_int(a, 0, 0) == 0 { up(&w).pad_last.get().buttons as i32 } else { 0 }))
            });
        }
        {
            let w = w.clone();
            update.method("getPadAnalogChannel", move |_, _, a| {
                let c = arg_int(a, 1, 0);
                Ok(Value::number(if arg_int(a, 0, 0) == 0 && (0..4).contains(&c) {
                    up(&w).pad.get().sticks[c as usize]
                } else {
                    0.0
                }))
            });
        }
        {
            let w = w.clone();
            update.method("getLastPadAnalogChannel", move |_, _, a| {
                let c = arg_int(a, 1, 0);
                Ok(Value::number(if arg_int(a, 0, 0) == 0 && (0..4).contains(&c) {
                    up(&w).pad_last.get().sticks[c as usize]
                } else {
                    0.0
                }))
            });
        }
        for nothing in ["loadGpbFromMC", "setStartPage"] {
            update.method(nothing, |_, _, _| Ok(Value::Nil));
        }
        // existGpbBinary(path): the packs loaded have it (the Endurance hall's tickets: its large picture, else the small one).
        let exists: Native = {
            let w = w.clone();
            Rc::new(move |_, _, a| {
                let rt = up(&w);
                let Some(project) = rt.project() else { return Ok(Value::integer(0)) };
                if a.is_empty() {
                    return Ok(Value::integer(0));
                }
                let path = a[0].to_text();
                let mut found = project.has_entry(&rt.current_page().map(|p| p.name()).unwrap_or_default(), &path);
                for page in rt.pages() {
                    found = found || project.has_entry(&page.name(), &path);
                }
                Ok(Value::integer(i32::from(found)))
            })
        };
        {
            let e = exists.clone();
            update.method("existGpbBinary", move |vm, t, a| e(vm, t, a));
        }
        update.method("getStartPage", |_, _, _| Ok(Value::Nil));
        let translate_fn = {
            let w = w.clone();
            move |_: &mut Vm, _: &Value, a: Args| -> R<Value> {
                // (the page's module, key) or (a module, a page of the text, key)
                if a.len() < 2 {
                    return Ok(Value::Nil);
                }
                let rt = up(&w);
                Ok(Value::string(if a.len() > 2 {
                    rt.translate(&a[0], &a[1].to_text(), &a[2].to_text())
                } else {
                    rt.translate(&a[0], "", &a[1].to_text())
                }))
            }
        };
        update.method("translate", translate_fn.clone());
        render.method("translate", translate_fn);
        {
            let w = w.clone();
            render.method("getUpdateContext", move |_, _, _| Ok(up(&w).update_context()));
        }
        // startPage(page, more...): the pages shown close and the page opens, then each page after it opens over the one
        // before (Arcade's Single Race and its course list go back to the title with Mode Selection over it:
        // startPage(TopRoot, GameRoot)). While a transition covers the page (panOut, panOutIn) the script waits until it is
        // covered.
        {
            let w = w.clone();
            render.method("startPage", move |v, _, a| {
                if a.first().and_then(widget_of).is_none() {
                    return Ok(Value::Nil);
                }
                let rt = up(&w);
                let pages: Vec<Weak<LiveWidget>> = a.iter().filter_map(widget_of).map(|p| Rc::downgrade(&p)).collect();
                let transition = v.attribute(&rt.render_context, "transition")?;
                if transition_phase(&transition) == 0 && v.can_wait() {
                    // Covered first, then the change.
                    let t = transition.clone();
                    v.wait(
                        Box::new(move || transition_phase(&t) != 0),
                        Some(Box::new(move |vm| {
                            rt.open_page_list(vm, pages, 0, true);
                            Ok(())
                        })),
                    )?;
                    return Ok(Value::Nil);
                }
                rt.open_page_list(v, pages, 0, true);
                Ok(Value::Nil)
            });
        }
        {
            let w = w.clone();
            render.method("pushPage", move |vm, _, a| {
                if let Some(p) = a.first().and_then(widget_of) {
                    up(&w).open_page(vm, &p, false, None);
                }
                Ok(Value::Nil)
            });
        }
        {
            let w = w.clone();
            render.method("closePage", move |vm, _, a| {
                let rt = up(&w);
                match a.first().and_then(widget_of) {
                    Some(p) => rt.close_page(vm, &p),
                    None => {
                        if let Some(p) = rt.current_page() {
                            rt.close_page(vm, &p);
                        }
                    }
                }
                Ok(Value::Nil)
            });
        }
        {
            let w = w.clone();
            render.method("getCurrentPage", move |_, _, _| Ok(widget_value(up(&w).current_page().as_ref())));
        }
        {
            let w = w.clone();
            render.method("finish", move |vm, _, _| {
                up(&w).finish(vm);
                Ok(Value::Nil)
            });
        }
        // sync(seconds): the script waits that long while the page goes on drawing; without an argument, one frame (the
        // program's 0x24F748: seconds x 60 frames).
        {
            let w = w.clone();
            render.method("sync", move |v, _, a| {
                let rt = up(&w);
                let frames = if a.is_empty() { 1 } else { ((arg_number(a, 0, 0.0) * 60.0) as i32).max(1) };
                let until = rt.frame.get() + frames as u64;
                v.wait(Box::new(move || rt.frame.get() >= until), None)?;
                Ok(Value::Nil)
            });
        }
        {
            let w = w.clone();
            render.method("pushEvent", move |_, _, a| {
                if let Some(e) = a.first() {
                    up(&w).push_event(e.clone());
                }
                Ok(Value::Nil)
            });
        }
        for name in ["flushKeyEvent", "flushEvent"] {
            let w = w.clone();
            render.method(name, move |_, _, _| {
                up(&w).flush_key_events();
                Ok(Value::Nil)
            });
        }
        render.method("filterEvent", |_, _, _| Ok(Value::Nil));
        {
            // (The ConfirmDialog's open(context, type, message, title, root, yes, no) answers what only a card would ask in
            // no_card.h: not translated yet, so the dialog is the page's own.)
            let w = w.clone();
            render.method("getCommonPage", move |_, _, a| {
                Ok(widget_value(up(&w).common_page(&arg_text(a, 0, "")).as_ref()))
            });
        }
        {
            let w = w.clone();
            render.method("getCursorProject", move |_, _, _| Ok(widget_value(up(&w).common_widget.borrow().as_ref())));
        }
        {
            let w = w.clone();
            render.method("getPrelightWidget", move |_, _, _| Ok(widget_value(up(&w).focused().as_ref())));
        }
        // loadGpb(folder, name): more pictures for the pages shown (a maker's cars); unloadGpb(name).
        for target in [render.clone(), update.clone()] {
            let wl = w.clone();
            target.method("loadGpb", move |_, _, a| {
                let rt = up(&wl);
                let found = rt.project().is_some_and(|p| p.load_pack(&arg_text(a, 0, ""), &arg_text(a, 1, "")));
                if !found {
                    rt.note(format!("no pictures {} {}", arg_text(a, 0, ""), arg_text(a, 1, "")));
                }
                Ok(Value::integer(i32::from(found)))
            });
            let wu = w.clone();
            target.method("unloadGpb", move |_, _, a| {
                if let Some(p) = up(&wu).project() {
                    p.unload_pack(&arg_text(a, 0, ""));
                }
                Ok(Value::Nil)
            });
        }
        for nothing in [
            "captureScreen",
            "releaseScreen",
            "shotScreen",
            "openOSKeyboard",
            "closeOSKeyboard",
            "setMousePositionOnFocus",
        ] {
            render.method(nothing, |_, _, _| Ok(Value::Nil));
        }
        render.method("existGpbBinary", move |vm, t, a| exists(vm, t, a));
        render.set("enable", Value::integer(1));
        render.set("event_mask", Value::integer(0x7FFFFFFF));
        render.set("clear", Value::integer(1));
        render.set("pause", Value::integer(0));
        render.set("transition", Value::Nil);
        render.set("opacity", Value::number(1.0));
        render.set("cursor", Value::Nil);
        render.set("cursor_visible", Value::integer(1));
        render.set("cursor_speed_ratio", Value::number(1.0));
        render.set("follow_mode", Value::integer(0));
        render.set("grab_widget", Value::Nil);
        render.set("popup_widget", Value::Nil);
        {
            let w = w.clone();
            render.property("time_after_last_input", move || Value::number(up(&w).seconds_since_input()), None);
        }
    }

    // -----------------------------------------------------------------------------------------
    // The world
    // -----------------------------------------------------------------------------------------

    /// Sets the world up as the program does before any project: runs the main script (projects/GT4Application) and the
    /// configuration it requires, and loads the common project (the cursor and the dialogs). Without it `start_project` gives
    /// the scripts a bare world.
    pub fn boot(&self, vm: &mut Vm) {
        if self.booted.replace(true) {
            return;
        }
        vm.instructions = 0;
        vm.budget = CALL_BUDGET * 4;
        if (self.read)("projects/GT4Application.adc").is_some()
            && let Err(e) = vm.require("/projects/GT4Application", None)
        {
            self.note(format!("the main script stopped: {}", e.0));
        }
        // (Without a main script, or one that stopped early, the original makes the objects it makes here:
        // `install_fallback_world`, not translated yet.)
        if (self.read)(&format!("projects/{COMMON_PROJECT}/{COMMON_PROJECT}.mproject")).is_some() {
            // The common project: its pages are there for every project (getCommonPage).
            if let Err(e) = self.load_common(vm) {
                self.note(format!("no common project: {e}"));
                *self.common.borrow_mut() = None;
                *self.common_widget.borrow_mut() = None;
            }
        }
        // The program's start ends with the configuration's last_strap (0x108BF8 -> 0x10B268): the zone, the credits a new game
        // has (10,000), the music lists. Credits a caller set before the start (a stand-in for a saved game's) are kept.
        let credits = self.game.borrow().money;
        if let Ok(strap) = vm.lookup("last_strap")
            && strap.heap().is_some_and(|h| h.callable())
        {
            vm.instructions = 0;
            vm.budget = CALL_BUDGET;
            if let Err(e) = vm.call(&strap, &[]) {
                self.note(format!("last_strap stopped: {}", e.0));
            }
        }
        if credits != 0 {
            self.game.borrow_mut().money = credits;
        }
    }

    fn load_common(&self, vm: &mut Vm) -> std::result::Result<(), String> {
        let common = self.load_project_files(COMMON_PROJECT, &self.language()).map_err(|e| e.to_string())?;
        let widget = self.build_root(vm, &common.layout);
        *self.common.borrow_mut() = Some(common);
        *self.common_widget.borrow_mut() = Some(widget.clone());
        vm.instructions = 0;
        vm.budget = CALL_BUDGET;
        vm.require(&format!("/projects/{COMMON_PROJECT}/{COMMON_PROJECT}"), None).map_err(|e| e.0)?;
        fn load(rt: &Runtime, vm: &mut Vm, w: &W) {
            for c in w.children.borrow().clone() {
                load(rt, vm, &c);
            }
            rt.call_widget(vm, w, "onLoad", vec![rt.update_context()]);
        }
        load(self, vm, &widget);
        Ok(())
    }

    /// A project's widgets, the project widget a member of the interpreter's root module by its name.
    fn build_root(&self, vm: &Vm, layout: &Widget) -> W {
        let w = LiveWidget::build(layout, None, Some(self.hooks()));
        *w.module.parent.borrow_mut() = Rc::downgrade(vm.root());
        vm.root().define(&w.name(), widget_value(Some(&w)));
        w
    }

    /// The project the configuration starts with ("boot").
    pub fn first_project(&self, vm: &mut Vm) -> String {
        self.boot(vm);
        match vm.lookup("StartProject") {
            Ok(Value::Str(s)) if !s.is_empty() => s.to_string(),
            _ => "boot".to_string(),
        }
    }

    /// MSystem::SetLanguage (0x436170): the menus' language from now on (the next project loads in it; the common project's
    /// text now). A language the projects have no folder for is kept as asked (its text is the ids).
    pub fn set_language(&self, language: &str) {
        if language.is_empty() || language == self.language() {
            return;
        }
        self.config.borrow_mut().language = language.to_string();
        if self.common.borrow().is_some() {
            match self.load_project_files(COMMON_PROJECT, language) {
                Ok(p) => *self.common.borrow_mut() = Some(p),
                Err(e) => self.note(format!("the common project in {language}: {e}")),
            }
        }
    }

    fn load_project_files(&self, name: &str, language: &str) -> crate::Result<Rc<Project>> {
        // (The original has the pictures of a project's face alpha for Prologue and rewords the card texts here: stage 4 and
        // no_card.h.)
        Ok(Rc::new(Project::open(&self.read, name, language)?))
    }

    /// The project a page belongs to (its pictures and text).
    pub fn project_of(&self, page: &LiveWidget) -> Option<Rc<Project>> {
        let common = self.common_widget.borrow().clone();
        let mut w = Some(page.rc());
        while let Some(x) = w {
            if common.as_ref().is_some_and(|c| Rc::ptr_eq(c, &x)) {
                return self.common.borrow().clone();
            }
            w = x.parent_widget();
        }
        self.project()
    }

    pub fn common_page(&self, name: &str) -> Option<W> {
        if let Some(c) = self.common_widget.borrow().as_ref()
            && let Some(p) = c.child(name)
        {
            return Some(p);
        }
        self.root_widget.borrow().as_ref().and_then(|r| r.child(name))
    }

    pub fn cursor_visible(&self, vm: &mut Vm) -> bool {
        vm.attribute(&self.render_context, "cursor_visible").is_ok_and(|v| v.truthy())
    }

    /// The colour and how much of it covers the page: the transition the scripts started.
    pub fn fade_cover(&self, vm: &mut Vm) -> f32 {
        transition_cover(&vm.attribute(&self.render_context, "transition").unwrap_or_default())
    }

    fn transition_of(&self, vm: &mut Vm) -> Value {
        vm.attribute(&self.render_context, "transition").unwrap_or_default()
    }

    pub fn translate(&self, module: &Value, page: &str, key: &str) -> String {
        if !page.is_empty()
            && let Some(t) = self.added_text.borrow().get(page).and_then(|p| p.get(key))
        {
            return t.clone();
        }
        let m = module.as_module();
        let live = widget_of(module);
        let common_widget = self.common_widget.borrow().clone();
        let project = match &live {
            Some(l) => match l.page() {
                Some(p) => self.project_of(&p),
                None if common_widget.as_ref().is_some_and(|c| Rc::ptr_eq(c, l)) => self.common_project(),
                None => self.project(),
            },
            None => self.project(),
        };
        for p in [project, self.project(), self.common_project()].into_iter().flatten() {
            if !page.is_empty() {
                if let Some(t) = p.text.find(page, key) {
                    return t.clone();
                }
                if let Some(m) = &m
                    && let Some(t) = p.text.find(&format!("{}::{page}", m.path()), key)
                {
                    return t.clone();
                }
            } else if let Some(m) = &m
                && let Some(t) = p.text.find(&m.path(), key)
            {
                return t.clone();
            }
        }
        key.to_string()
    }

    // -----------------------------------------------------------------------------------------
    // Projects
    // -----------------------------------------------------------------------------------------

    fn unload_project(&self, vm: &mut Vm) {
        self.running.borrow_mut().clear();
        self.events.borrow_mut().clear();
        self.pages.borrow_mut().clear();
        self.watchers.borrow_mut().clear();
        self.due_watchers.borrow_mut().clear();
        if let Some(root) = self.root_widget.borrow_mut().take() {
            vm.root().members.borrow_mut().remove(&root.name());
            root.clear();
        }
        *self.project.borrow_mut() = None;
        self.finished.set(false);
    }

    fn reset_context(&self) {
        // A new transition and cursor for each project: the scripts set theirs in onLoad.
        if let Some(render) = self.render_context.object_as::<Object>() {
            render.set("transition", Value::Nil);
            render.set("cursor_visible", Value::integer(1));
        }
    }

    /// Loads a project (its layout as live widgets, its script) and calls its onLoad. Errors when the project cannot start.
    pub fn start_project(&self, vm: &mut Vm, name: &str, language: &str) -> std::result::Result<(), String> {
        self.boot(vm);
        // (Prologue's card project without a card is answered by `load_saved_game` of no_card.h: not translated yet.)
        self.unload_project(vm);
        if !language.is_empty() {
            self.config.borrow_mut().language = language.to_string();
        }
        let project = self.load_project_files(name, &self.language()).map_err(|e| e.to_string())?;
        *self.project_name.borrow_mut() = name.to_string();
        let root = self.build_root(vm, &project.layout);
        *self.project.borrow_mut() = Some(project);
        *self.root_widget.borrow_mut() = Some(root.clone());
        self.note(format!("project {name} ({})", root.name()));
        vm.instructions = 0;
        vm.budget = CALL_BUDGET;
        vm.require(&format!("/projects/{name}/{name}"), None).map_err(|e| e.0)?;
        self.reset_context();
        // onLoad on every widget that has one, the children before their parent, the project last (the program's 0x207010),
        // each given the update context.
        fn load(rt: &Runtime, w: &W) {
            for c in w.children.borrow().clone() {
                load(rt, &c);
            }
            if let Some(f) = script_function(w, "onLoad") {
                rt.events.borrow_mut().push_back(Event::call(
                    f,
                    vec![rt.update_context()],
                    format!("{}::onLoad", w.module.path()),
                ));
            }
        }
        load(self, &root);
        // A project whose onLoad opens no page: Prologue's projects name their first page by their getStartPage(arg), given the
        // project's argument (main::game.next_menu_arg; "" none); else the first page.
        let start_arg = self.game.borrow().next_menu_arg.clone();
        let w = self.weak();
        let first = Vm::native("first page", move |vm, _, _| {
            let rt = up(&w);
            let root = rt.root_widget();
            if rt.pages.borrow().is_empty()
                && !rt.finished.get()
                && let Some(root) = &root
            {
                let page = rt.call_widget(vm, root, "getStartPage", vec![Value::string(start_arg.clone())]);
                if let Some(live) = widget_of(&page)
                    && live.is("RootWindow")
                {
                    rt.open_page(vm, &live, true, None);
                    return Ok(Value::Nil);
                }
            }
            if rt.pages.borrow().is_empty()
                && !rt.finished.get()
                && let Some(root) = &root
            {
                let page = root.children.borrow().iter().find(|p| p.is("RootWindow")).cloned();
                if let Some(page) = page {
                    rt.open_page(vm, &page, true, None);
                }
            }
            Ok(Value::Nil)
        });
        self.events.borrow_mut().push_back(Event::call(first, Vec::new(), "the first page".to_string()));
        self.pump(vm);
        Ok(())
    }

    /// The same from a layout already read, with no files behind it (no script, pictures or text): its widgets' event functions
    /// are whatever the caller defines on them before the next update. The project's first page is not opened by itself.
    pub fn start_layout(&self, vm: &mut Vm, layout: &Widget) -> W {
        self.boot(vm);
        self.unload_project(vm);
        *self.project_name.borrow_mut() = layout.name();
        let root = self.build_root(vm, layout);
        *self.root_widget.borrow_mut() = Some(root.clone());
        self.note(format!("project {}", root.name()));
        self.reset_context();
        root
    }

    /// The project asked for next ("": none).
    pub fn wanted_project(&self) -> String {
        self.game.borrow().next_menu_project.clone()
    }

    /// The race they asked for (`main::game.next_sequence` set to a race's), after the project finished.
    pub fn race_request(&self) -> Option<RaceRequest> {
        let game = self.game.borrow();
        let next = &game.next_sequence;
        // load_replay is a sequence of menus (the Replay Theater); a replay chosen there is "replay".
        if !self.finished.get()
            || next.is_empty()
            || ["menu", "boot", "load_replay", "photo_labo"].contains(&next.as_str())
        {
            return None;
        }
        // (`complete_race_request`: an event's course from its RACE row, the car driven when the scripts name none: with the
        // game's objects.)
        let mut r = game.race.clone();
        r.sequence = next.clone();
        Some(r)
    }

    /// Starts the project asked for; false when there is none (a race was asked for, or nothing).
    pub fn advance(&self, vm: &mut Vm) -> bool {
        if !self.finished.get() || self.race_request().is_some() {
            return false;
        }
        {
            let mut game = self.game.borrow_mut();
            // The program's load_replay sequence (0x10CA50): the next menu argument becomes the page ReplayTheaterRoot
            // (0x42FC98) and the project labomode runs (0x10B290); its card manager in MODE_LOAD_REPLAY lists the replays.
            if game.next_sequence == "load_replay" {
                game.next_menu_project = "labomode".into();
                game.next_menu_arg = "ReplayTheaterRoot".into();
                game.card_action = 0;
                game.replay_file.clear();
            }
            // The photo_labo sequence (0x1C7A88): the project labomode, no page named.
            if game.next_sequence == "photo_labo" {
                game.next_menu_project = "labomode".into();
                game.next_menu_arg.clear();
                game.menu_result.clear();
            }
        }
        // The menu sequence runs the project named next (0x108224 with Status + 0x3A368 + 0x54), which holds the running
        // project's name until a script asks for another: a project that ends asking for none runs again (the options after a
        // language is chosen, in that language).
        let project_name = self.project_name.borrow().clone();
        let sequence = self.sequence();
        let next = {
            let game = self.game.borrow();
            let mut next = game.next_menu_project.clone();
            if next.is_empty() && sequence == "menu" && (game.next_sequence.is_empty() || game.next_sequence == "menu")
            {
                next = project_name.clone();
            }
            next
        };
        if next.is_empty() {
            return false;
        }
        {
            // What the scripts read of where they came from.
            let mut game = self.game.borrow_mut();
            game.last_menu_project = project_name;
            game.last_menu_arg = game.next_menu_arg.clone();
            if !game.next_sequence.is_empty() {
                game.last_sequence = sequence;
                *self.sequence.borrow_mut() = game.next_sequence.clone();
            } else if sequence == "boot" && next != "boot" {
                game.last_sequence = sequence;
                *self.sequence.borrow_mut() = "menu".into();
            }
            game.next_sequence.clear();
            game.next_menu_project.clear();
        }
        if let Err(e) = self.start_project(vm, &next, "") {
            self.note(format!("project {next} did not start: {e}"));
        }
        self.game.borrow_mut().next_menu_arg.clear();
        true
    }

    /// `context.finish()`: the pages close, the project's widgets hear onUnload, and what the scripts asked for next is read.
    pub fn finish(&self, vm: &mut Vm) {
        if self.finished.get() {
            return;
        }
        // The pages close; the project's widgets hear onUnload, the children before their parent.
        while let Some(p) = self.current_page() {
            self.close_page(vm, &p);
            if self.pages.borrow().iter().any(|q| Rc::ptr_eq(q, &p)) {
                self.pages.borrow_mut().retain(|q| !Rc::ptr_eq(q, &p));
            }
        }
        if let Some(root) = self.root_widget() {
            fn unload(rt: &Runtime, vm: &mut Vm, w: &W) {
                for c in w.children.borrow().clone() {
                    unload(rt, vm, &c);
                }
                rt.call_widget(vm, w, "onUnload", vec![rt.update_context()]);
            }
            unload(self, vm, &root);
        }
        self.watchers.borrow_mut().clear();
        self.events.borrow_mut().clear();
        self.finished.set(true);
        // (The options are kept here in the original: not translated yet.)
        let sequence = self.sequence();
        {
            let mut game = self.game.borrow_mut();
            let none_asked = game.next_sequence.is_empty() && game.next_menu_project.is_empty();
            // The Replay Theater ended its project without asking for anything: a replay loaded and the action set (labomode's
            // Play: load, setAction(1), the page closed) is shown, then the theater again (the sequence's loop, 0x10CA50).
            if sequence == "load_replay" && none_asked {
                // (a demo replay is a path on the disc: replay/<name>/<name>)
                if game.card_action == 1 && !game.replay_file.is_empty() {
                    game.next_sequence = "replay".into();
                }
                // (its PlayList folder's Play, menu_result "list": the card's play list one replay after another; the replay
                // list is not translated yet.)
                game.next_menu_project = "labomode".into();
                game.next_menu_arg = "ReplayTheaterRoot".into();
                game.card_action = 0;
            }
            // (A film loaded for its development, Photo Lab's "develop" 0x1C7BF8, needs the film's decoder: not translated yet.)
            // The Photo Lab's project ended: the project print when its result is "print", else the lab again, until its result
            // is "exit" (0x1C7A88; the scripts then ask for a sequence).
            let none_asked = game.next_sequence.is_empty() && game.next_menu_project.is_empty();
            if sequence == "photo_labo" && none_asked && game.menu_result != "exit" {
                let print = game.menu_result == "print";
                game.next_menu_project = if print { "print" } else { "labomode" }.into();
                game.next_menu_arg.clear();
            }
        }
        let race = self.race_request();
        // (A race asked for starts its sequence: the race menus' work object made anew, 0x127E60, and the result routines'
        // session. `start_quick_work` is with the race's natives: not translated yet.)
        if let Some(r) = &race
            && self.game.borrow().sequence_asked
        {
            let mut game = self.game.borrow_mut();
            game.race.car = r.car.clone();
            game.race.garage_slot = r.garage_slot;
        }
        self.game.borrow_mut().sequence_asked = false;
        let line = match &race {
            Some(r) => format!("the project finished; the scripts ask for {}: {} at {}", r.sequence, r.car, r.course),
            None => {
                let next = self.wanted_project();
                format!("the project finished; next: {}", if next.is_empty() { "(none)" } else { &next })
            }
        };
        self.note(line);
    }

    // -----------------------------------------------------------------------------------------
    // The event thread
    // -----------------------------------------------------------------------------------------

    fn run(&self, vm: &mut Vm, callee: &Value, args: Vec<Value>, what: String, done: Option<Done>) {
        vm.instructions = 0;
        vm.budget = CALL_BUDGET;
        if self.trace_calls.get() || std::env::var("GT4R_MENU_LOG").is_ok_and(|v| v == "calls") {
            self.note(format!("call {what}"));
        }
        self.running.borrow_mut().push(Running { task: None, done, what, looping: false });
        let at = self.running.borrow().len() - 1;
        let task = vm.start(callee, &args);
        let mut running = self.running.borrow_mut();
        if at < running.len() {
            running[at].task = Some(task);
        }
    }

    /// Calls `name` on each widget of a chain until one deals with it, then `done(dealt)`.
    fn run_chain(
        &self,
        vm: &mut Vm,
        chain: Vec<W>,
        at: usize,
        name: String,
        args: Vec<Value>,
        done: Option<DoneChain>,
    ) {
        for at in at..chain.len() {
            let Some(callee) = script_function(&chain[at], &name) else { continue };
            let what = format!("{}::{name}", chain[at].module.path());
            // The title's Save Game is the saved games' page (no_card.h).
            if !self.config.borrow().console_card
                && name == "onActivate"
                && *self.project_name.borrow() == "arcade"
                && chain[at].name() == "Save"
                && self.current_page().is_some_and(|p| p.name() == "TopRoot")
            {
                self.saves_asked.set(true);
                if let Some(d) = done {
                    d(vm, true);
                }
                return;
            }
            // An activate or cancel function also gets the widget it belongs to (the scripts' `object.getFocusedWidget()` on a
            // page). ❓ From the scripts' use.
            let mut call_args = args.clone();
            if name == "onActivate" || name == "onCancel" {
                call_args.push(widget_value(Some(&chain[at])));
            }
            let w = self.weak();
            self.run(
                vm,
                &callee,
                call_args,
                what,
                Some(Box::new(move |vm, result| {
                    // A number other than 0 ends it (the program's STOP 1 and FILTER 2).
                    if result.is_number() && result.as_float() != 0.0 {
                        if let Some(d) = done {
                            d(vm, true);
                        }
                    } else {
                        up(&w).run_chain(vm, chain, at + 1, name, args, done);
                    }
                })),
            );
            return;
        }
        if let Some(d) = done {
            d(vm, false);
        }
    }

    fn enter_event_loop(&self, vm: &mut Vm) {
        if self.running.borrow().is_empty() || !vm.can_wait() {
            return;
        }
        let index = {
            let mut running = self.running.borrow_mut();
            let index = running.len() - 1;
            running[index].looping = true;
            index
        };
        let w = self.weak();
        let _ = vm.wait(
            Box::new(move || {
                let rt = up(&w);
                let running = rt.running.borrow();
                index >= running.len() || !running[index].looping
            }),
            None,
        );
    }

    fn leave_event_loop(&self) {
        for r in self.running.borrow_mut().iter_mut().rev() {
            if r.looping {
                r.looping = false;
                return;
            }
        }
    }

    pub fn push_event(&self, event: Value) {
        self.events.borrow_mut().push_back(Event {
            kind: EventKind::Script,
            key: Key::Accept,
            release: false,
            repeat: false,
            value: event,
            callee: Value::Nil,
            args: Vec::new(),
            what: String::new(),
        });
    }

    fn flush_key_events(&self) {
        self.events.borrow_mut().retain(|e| !matches!(e.kind, EventKind::Key));
    }

    fn dispatch(&self, vm: &mut Vm, e: Event) {
        if self.trace_calls.get() && matches!(e.kind, EventKind::Key) {
            self.note(format!("key {}", key_name(e.key)));
        }
        match e.kind {
            EventKind::Key => {
                self.key_repeated.set(e.repeat);
                if e.release {
                    self.dispatch_release(vm, e.key, None)
                } else {
                    self.dispatch_key(vm, e.key, None)
                }
                return;
            }
            EventKind::Call => return self.run(vm, &e.callee, e.args, e.what, None),
            EventKind::Script => {}
        }
        let Some(object) = e.value.object_as::<Object>() else { return };
        // A key or an activation a script pushed to a widget of its own choice.
        if ["MKeyPressEvent", "MKeyReleaseEvent", "MActivateEvent"].contains(&object.label.as_str()) {
            let Some(target) = widget_of(&object.get("widget")) else { return };
            if object.label == "MActivateEvent" {
                let mut chain = Vec::new();
                let mut w = Some(target);
                while let Some(x) = w {
                    w = x.parent_widget();
                    chain.push(x);
                }
                return self.run_chain(
                    vm,
                    chain,
                    0,
                    "onActivate".into(),
                    vec![self.render_context(), e.value.clone()],
                    None,
                );
            }
            let sym = object.number("keysym", 0.0) as i32;
            if let Some(c) = KEYS.iter().find(|c| c.sym == sym) {
                return if object.label == "MKeyPressEvent" {
                    self.dispatch_key(vm, c.key, Some(target))
                } else {
                    self.dispatch_release(vm, c.key, Some(target))
                };
            }
            return;
        }
        let given = object.get("args");
        let mut callee = object.get("call");
        let mut args = Vec::new();
        let mut what = "an event's function".to_string();
        if callee.is_nil() {
            // MScriptEvent: module.function(context, arguments...)
            let name = object.get("function").to_text();
            callee = vm.attribute(&object.get("module"), &name).unwrap_or_default();
            args.push(self.render_context());
            what = name;
        }
        if let Some(items) = given.items() {
            args.extend(items.borrow().iter().cloned());
        }
        if callee.heap().is_some_and(|h| h.callable()) {
            self.run(vm, &callee, args, what, None);
        }
    }

    /// Goes through what the event thread has: the call that waits goes on when its wait is over, the events queued are given
    /// to the scripts, the watchers are counted.
    pub fn pump(&self, vm: &mut Vm) {
        if self.pumping.get() > 0 {
            return;
        }
        self.pumping.set(1);
        self.pump_inner(vm);
        self.pumping.set(0);
    }

    fn pump_inner(&self, vm: &mut Vm) {
        for _ in 0..MAX_STEPS_PER_FRAME {
            let top = {
                let mut running = self.running.borrow_mut();
                let at = running.len().wrapping_sub(1);
                running.last_mut().map(|r| (at, r.task.take(), r.looping))
            };
            if let Some((at, task, looping)) = top {
                // Started inside its own call and left there.
                let Some(mut task) = task else {
                    self.running.borrow_mut().pop();
                    continue;
                };
                if task.state == TaskState::Waiting {
                    if task.wait_over() {
                        vm.instructions = 0;
                        vm.budget = CALL_BUDGET;
                        vm.resume(&mut task);
                        if let Some(r) = self.running.borrow_mut().get_mut(at) {
                            r.task = Some(task);
                        }
                        continue;
                    }
                    if let Some(r) = self.running.borrow_mut().get_mut(at) {
                        r.task = Some(task);
                    }
                    // The script waits: nothing else happens on its thread.
                    if !looping {
                        break;
                    }
                    // In its own event loop: the events go on below.
                } else {
                    let ended = self.running.borrow_mut().pop();
                    if let Some(ended) = ended {
                        if task.state == TaskState::Failed {
                            self.note(format!("script error in {}: {}", ended.what, task.error));
                        } else if let Some(done) = ended.done {
                            done(vm, &task.result);
                        }
                    }
                    continue;
                }
            }
            if self.finished.get() {
                break;
            }
            let next = self.events.borrow_mut().pop_front();
            let Some(e) = next else {
                // The loop's turn (0x251CE8): every queued event, then the watchers, once a picture; a watcher's counter steps
                // only on a turn, so not while a call waits in sync (0x250E08). What a watcher queues waits for the next turn.
                if self.watchers_turn.get() != self.frame.get() {
                    self.watchers_turn.set(self.frame.get());
                    for w in self.watchers.borrow().clone() {
                        if step_watcher(&*w) {
                            self.due_watchers.borrow_mut().push_back(w);
                        }
                    }
                }
                let due = self.due_watchers.borrow_mut().pop_front();
                let Some(w) = due else { break };
                // Removed meanwhile.
                if !self.watchers.borrow().iter().any(|x| same_heap(&**x, &*w)) {
                    continue;
                }
                let Some((function, context)) = watcher_call(&*w) else { continue };
                if !function.heap().is_some_and(|h| h.callable()) {
                    continue;
                }
                watcher_called(&*w);
                let queued = self.events.borrow().len();
                self.run(vm, &function, vec![context], "a watcher's function".to_string(), None);
                if self.events.borrow().len() > queued && self.due_watchers.borrow().is_empty() {
                    break;
                }
                continue;
            };
            self.dispatch(vm, e);
        }
    }

    pub fn idle(&self) -> bool {
        if !self.events.borrow().is_empty() || !self.due_watchers.borrow().is_empty() {
            return false;
        }
        self.running.borrow().iter().all(|r| r.looping)
    }

    fn step_frame_objects(&self, vm: &mut Vm) {
        // A transition held covered while the next page is made ready (transition_ready) holds the pages' movement too
        // (transition_holds_pages): what the page starts moves as it comes in.
        let transition = self.transition_of(vm);
        let ready = self.transition_ready.borrow().as_ref().is_none_or(|f| f());
        let held = transition_holds_pages(&transition, ready);
        let mut i = 0;
        loop {
            let Some(slot) = self.actors.borrow().get(i).cloned() else { break };
            match slot.upgrade() {
                None => {
                    self.actors.borrow_mut().remove(i);
                }
                Some(actor) => {
                    if !held {
                        step_actor(vm, &*actor);
                    }
                    i += 1;
                }
            }
        }
        let shown = self.transition_shown.borrow().as_ref().is_none_or(|f| f());
        step_transition(&transition, ready, shown);
        let rules = self.config.borrow().pack_rules;
        for page in self.pages.borrow().clone() {
            if !held {
                step_widgets(self, &page);
            }
            page.pack(rules);
        }
    }

    /// One frame (1/60 s): the script that waits goes on when its wait is over, the events queued are given to the scripts, the
    /// actors move.
    pub fn update(&self, vm: &mut Vm) {
        self.frame.set(self.frame.get() + 1);
        let defers = transition_defers_focus(&self.transition_of(vm));
        if !defers {
            self.motion_frame.set(self.motion_frame.get() + 1);
        }
        self.step_frame_objects(vm);
        if !transition_defers_focus(&self.transition_of(vm)) {
            self.queue_focus_events();
        }
        self.pump(vm);
        // (An autosave is made here when one is due, with no console card: no_card.h, not translated yet.)
        if self.autosave_due.get() && self.running.borrow().is_empty() && self.events.borrow().is_empty() {
            self.autosave_due.set(false);
        }
    }

    /// Frames until nothing runs or waits and no event is queued (at most `max_frames`); false when it did not settle.
    pub fn settle(&self, vm: &mut Vm, max_frames: usize) -> bool {
        let mut calm = 0;
        for _ in 0..max_frames {
            self.update(vm);
            if self.finished.get() {
                return true;
            }
            let phase = transition_phase(&self.transition_of(vm));
            calm = if self.idle() && phase < 0 { calm + 1 } else { 0 };
            // An event queued by the last frame's has had its turn.
            if calm >= 2 {
                return true;
            }
        }
        self.idle()
    }

    // -----------------------------------------------------------------------------------------
    // Pages and the focus
    // -----------------------------------------------------------------------------------------

    /// Calls a widget's script function now, to its end (a wait in it is passed over); what it gives, nil when it has none.
    pub fn call_widget(&self, vm: &mut Vm, w: &W, name: &str, args: Vec<Value>) -> Value {
        let Some(f) = script_function(w, name) else { return Value::Nil };
        match vm.call(&f, &args) {
            Ok(v) => v,
            Err(e) => {
                self.note(format!("script error in {}::{name}: {}", w.module.path(), e.0));
                Value::Nil
            }
        }
    }

    /// The same, on the widget and then each parent until one deals with it (returns a number other than 0).
    pub fn bubble_now(&self, vm: &mut Vm, from: &W, name: &str, args: Vec<Value>) -> Value {
        let mut w = Some(from.clone());
        while let Some(x) = w {
            let r = self.call_widget(vm, &x, name, args.clone());
            if r.is_number() && r.as_float() != 0.0 {
                return r;
            }
            w = x.parent_widget();
        }
        Value::Nil
    }

    /// The pages shown, the lowest first.
    pub fn pages(&self) -> Vec<W> {
        self.pages.borrow().clone()
    }

    /// `then`: called once the page's onInitialize has returned (a page opened after it runs its own then).
    pub fn open_page(&self, vm: &mut Vm, page: &W, replace: bool, then: Option<Then>) {
        if replace {
            while let Some(p) = self.current_page() {
                self.close_page(vm, &p);
                self.pages.borrow_mut().retain(|q| !Rc::ptr_eq(q, &p));
            }
        }
        if self.pages.borrow().iter().any(|p| Rc::ptr_eq(p, page)) {
            return;
        }
        self.pages.borrow_mut().push(page.clone());
        self.autosave_due.set(true);
        self.note(format!("page {}", page.name()));
        // A page opened again has its focus entered again, though the focus is the widget it had when it closed: the license
        // tests' page, opened for another license, fills in that license's title and car on its first test's focus enter
        // (❓ the program's mechanism is not read).
        page.focus.borrow_mut().seen = Weak::new();
        // (A page opened again starts its car faces afresh: the car faces' models are not translated yet.)
        // A page that names its music: the same as the scripts' keepMusic of it.
        if page.data.borrow().has("bgm") {
            let group = Value::string(page.data.borrow().text("bgm", ""));
            self.sound_call("sound", "keepMusic", &[group]);
        }
        // onInitialize(context), then the focus goes to the page's first widget when the script gave it none. The function is
        // called in the script's own call, so it can wait.
        let w = self.weak();
        let weak_page = Rc::downgrade(page);
        let after: crate::vm::AfterCall = Box::new(move |vm, _| {
            let rt = up(&w);
            if let Some(p) = weak_page.upgrade()
                && rt.pages.borrow().iter().any(|q| Rc::ptr_eq(q, &p))
            {
                rt.focus_first(&p);
                transition_page_opened(&rt.transition_of(vm));
            }
            if let Some(then) = then {
                then(vm);
            }
            Ok(Value::Nil)
        });
        match script_function(page, "onInitialize") {
            Some(f) => {
                if let Err(e) = vm.then_call(&f, vec![self.render_context()], Some(after)) {
                    self.note(format!("script error in {}::onInitialize: {}", page.module.path(), e.0));
                }
            }
            None => {
                let _ = after(vm, &Value::Nil);
            }
        }
    }

    /// Each page opens once the one before has run its onInitialize (the title's builds its items there), the first in place of
    /// the pages shown when `replace`.
    pub fn open_page_list(&self, vm: &mut Vm, pages: Vec<Weak<LiveWidget>>, mut at: usize, replace: bool) {
        while at < pages.len() && pages[at].upgrade().is_none() {
            at += 1;
        }
        if at >= pages.len() {
            return;
        }
        let page = pages[at].upgrade().unwrap();
        let then: Option<Then> = if at + 1 < pages.len() {
            let w = self.weak();
            Some(Box::new(move |vm| up(&w).open_page_list(vm, pages, at + 1, false)))
        } else {
            None
        };
        self.open_page(vm, &page, replace, then);
    }

    pub fn close_page(&self, vm: &mut Vm, page: &W) {
        if !self.pages.borrow().iter().any(|p| Rc::ptr_eq(p, page)) {
            return;
        }
        self.call_widget(vm, page, "onFinalize", vec![self.render_context()]);
        let mut pages = self.pages.borrow_mut();
        if let Some(i) = pages.iter().position(|p| Rc::ptr_eq(p, page)) {
            pages.remove(i);
        }
        drop(pages);
        self.autosave_due.set(true);
        self.note(format!("page {} closed", page.name()));
    }

    fn focus_first(&self, page: &W) {
        if page.focus.borrow().focus.upgrade().is_some() {
            return;
        }
        if let Some(w) = first_focus(page) {
            self.set_focus_widget(page, Some(&w));
        }
    }

    fn set_focus_widget(&self, page: &W, w: Option<&W>) {
        let before = page.focus.borrow().focus.upgrade();
        if same_widget(&before, &w.cloned()) {
            return;
        }
        // Only the reference changes here: the picture after, the focus leave and enter events are queued (0x22FBE0), so a
        // page's onInitialize can set the focus before its widgets' actors are made.
        page.focus.borrow_mut().focus = w.map(Rc::downgrade).unwrap_or_default();
        self.mark_focus(page);
        if let Some(w) = w {
            scroll_into_view(w);
        }
    }

    /// The focus bits: the focused widget's, and every parent's of a widget that has them, each picture (0x263A68, 0x207208).
    /// Only the top page's focus has them (vf92: the focus bit is "this is the focus of the context's top page", 0x2319C0 /
    /// 0x235C00): a page under a dialog shows its focused widget at rest. (❓ Prelight is the widget the cursor points at: here
    /// the focused one.)
    fn mark_focus(&self, page: &W) {
        let top = self.current_page().is_some_and(|p| Rc::ptr_eq(&p, page));
        let mut now: Vec<W> = Vec::new();
        let mut w = if top { page.focus.borrow().focus.upgrade() } else { None };
        while let Some(x) = w {
            w = if Rc::ptr_eq(&x, page) { None } else { x.parent_widget() };
            now.push(x);
        }
        {
            let chain = &page.focus.borrow().chain;
            if now.len() == chain.len()
                && now.iter().zip(chain.iter()).all(|(a, b)| b.upgrade().is_some_and(|b| Rc::ptr_eq(a, &b)))
            {
                return;
            }
        }
        for w in page.focus.borrow().chain.iter().filter_map(Weak::upgrade) {
            w.state.set(w.state.get() & !(FOCUS | PRELIGHT));
        }
        for w in &now {
            w.state.set(w.state.get() | (FOCUS | PRELIGHT));
        }
        page.focus.borrow_mut().chain = now.iter().map(Rc::downgrade).collect();
    }

    /// Each picture (0x22FBE0): a page whose focus is not the one its last picture had queues an MFocusLeaveEvent for the old and
    /// an MFocusEnterEvent for the new.
    fn queue_focus_events(&self) {
        let ctx = self.render_context();
        for page in self.pages() {
            self.mark_focus(&page);
            let now = page.focus.borrow().focus.upgrade();
            let seen = page.focus.borrow().seen.upgrade();
            if same_widget(&now, &seen) {
                continue;
            }
            page.focus.borrow_mut().seen = now.as_ref().map(Rc::downgrade).unwrap_or_default();
            let queue = |w: &W, enter: bool| {
                let weak_w = Rc::downgrade(w);
                let rt = self.weak();
                let what = format!("{}{}", w.module.path(), if enter { "::onFocusEnter" } else { "::onFocusLeave" });
                let ctx = ctx.clone();
                let callee = Vm::native(&what.clone(), move |vm, _, _| {
                    let Some(target) = weak_w.upgrade() else { return Ok(Value::Nil) };
                    let rt = up(&rt);
                    if enter {
                        widget_focus_entered(&*rt, &target);
                    }
                    let event = Object::new(if enter { "MFocusEnterEvent" } else { "MFocusLeaveEvent" });
                    event.set("widget", widget_value(Some(&target)));
                    event.set("context", ctx.clone());
                    rt.bubble_now(
                        vm,
                        &target,
                        if enter { "onFocusEnter" } else { "onFocusLeave" },
                        vec![ctx.clone(), object_value(event)],
                    );
                    Ok(Value::Nil)
                });
                self.events.borrow_mut().push_back(Event::call(callee, Vec::new(), what));
            };
            if let Some(s) = &seen {
                queue(s, false);
            }
            if let Some(n) = &now {
                queue(n, true);
            }
        }
        // The cursor's crossings (0x22FFD0): when the widget it aims at (the shown page's focus) is not the one it last went into,
        // an mLeaveEvent for that one and an mEnterEvent for the new (the widgets' onLeave / onEnter: the map's places spin and
        // show their notices).
        let aim = self.current_page().and_then(|p| p.focus.borrow().focus.upgrade());
        let was = self.entered.borrow().upgrade();
        if !same_widget(&aim, &was) {
            *self.entered.borrow_mut() = aim.as_ref().map(Rc::downgrade).unwrap_or_default();
            let cross = |w: &W, enter: bool| {
                let weak_w = Rc::downgrade(w);
                let rt = self.weak();
                let what = format!("{}{}", w.module.path(), if enter { "::onEnter" } else { "::onLeave" });
                let ctx = ctx.clone();
                let callee = Vm::native(&what.clone(), move |vm, _, _| {
                    let Some(target) = weak_w.upgrade() else { return Ok(Value::Nil) };
                    let event = Object::new(if enter { "MEnterEvent" } else { "MLeaveEvent" });
                    event.set("widget", widget_value(Some(&target)));
                    event.set("context", ctx.clone());
                    up(&rt).bubble_now(
                        vm,
                        &target,
                        if enter { "onEnter" } else { "onLeave" },
                        vec![ctx.clone(), object_value(event)],
                    );
                    Ok(Value::Nil)
                });
                self.events.borrow_mut().push_back(Event::call(callee, Vec::new(), what));
            };
            if let Some(w) = &was {
                cross(w, false);
            }
            if let Some(a) = &aim {
                cross(a, true);
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // The pad
    // -----------------------------------------------------------------------------------------

    /// The pad as it is held now (the program's mask) and its sticks: once a picture. What the scripts ask of it
    /// (getPadButtonState, getPadAnalogChannel); a button let go queues its key release.
    pub fn set_pad(&self, vm: &mut Vm, pad: Pad) {
        const BUTTONS: [(u32, Key); 12] = [
            (Pad::UP, Key::Up),
            (Pad::DOWN, Key::Down),
            (Pad::LEFT, Key::Left),
            (Pad::RIGHT, Key::Right),
            (Pad::L1, Key::L1),
            (Pad::L2, Key::L2),
            (Pad::R1, Key::R1),
            (Pad::R2, Key::R2),
            (Pad::CROSS, Key::Accept),
            (Pad::TRIANGLE, Key::Cancel),
            (Pad::SQUARE, Key::Cancel),
            (Pad::START, Key::Start),
        ];
        let released = self.pad.get().buttons & !pad.buttons;
        self.pad_last.set(self.pad.get());
        self.pad.set(pad);
        if !self.keys_taken(vm) {
            return;
        }
        for (bit, key) in BUTTONS {
            if released & bit != 0 {
                self.events.borrow_mut().push_back(Event {
                    kind: EventKind::Key,
                    key,
                    release: true,
                    repeat: false,
                    value: Value::Nil,
                    callee: Value::Nil,
                    args: Vec::new(),
                    what: String::new(),
                });
            }
        }
    }

    pub fn pad(&self) -> Pad {
        self.pad.get()
    }

    pub fn last_pad(&self) -> Pad {
        self.pad_last.get()
    }

    /// The context's event mask lets no event through at 0 (the photo map's drags).
    fn keys_taken(&self, vm: &mut Vm) -> bool {
        match vm.attribute(&self.render_context, "event_mask") {
            Ok(mask) if mask.is_number() => mask.as_float() as i32 != 0 || mask.as_float() != 0.0,
            _ => true,
        }
    }

    /// A call waiting outside an event loop (`context.sync`, a page's transition, the tune shop's "now working") holds the event
    /// thread: the loop takes no key until the call goes on.
    fn held(&self) -> bool {
        self.running
            .borrow()
            .last()
            .is_some_and(|top| top.task.as_ref().is_some_and(|t| t.state == TaskState::Waiting) && !top.looping)
    }

    /// A press of a pad button: queued for the event thread. `repeat`: the key is held since an earlier press of it.
    pub fn key(&self, vm: &mut Vm, k: Key, repeat: bool) {
        if !self.keys_taken(vm) || self.held() {
            return;
        }
        self.events.borrow_mut().push_back(Event {
            kind: EventKind::Key,
            key: k,
            release: false,
            repeat,
            value: Value::Nil,
            callee: Value::Nil,
            args: Vec::new(),
            what: String::new(),
        });
        self.last_input_frame.set(self.frame.get());
    }

    /// A press of `k` queued and not yet dealt with taken back: whether there was one.
    pub fn take_key(&self, k: Key) -> bool {
        let mut events = self.events.borrow_mut();
        match events.iter().position(|e| matches!(e.kind, EventKind::Key) && e.key == k && !e.release) {
            Some(i) => {
                events.remove(i);
                true
            }
            None => false,
        }
    }

    /// The widgets from the focus (or the page) up to the page.
    fn chain_from(&self, page: &W, focus: Option<W>) -> Vec<W> {
        let mut chain = Vec::new();
        let mut w = Some(focus.unwrap_or_else(|| page.clone()));
        while let Some(x) = w {
            let at_page = Rc::ptr_eq(&x, page);
            w = x.parent_widget();
            chain.push(x);
            if at_page {
                break;
            }
        }
        chain
    }

    /// A key press goes to the focused widget and then to each parent up to the page until one deals with it (the program's
    /// 0x235A20). A widget's class sees it first (a select box moves its index, 0x2DAD18), then its script
    /// (onKeyPress(context, event)). The page, last, turns accept and cancel into their own events and the directions into a move
    /// of the focus (0x235680).
    fn dispatch_key(&self, vm: &mut Vm, pressed: Key, to: Option<W>) {
        let Some(page) = self.current_page() else { return };
        let focus = to.or_else(|| page.focus.borrow().focus.upgrade());
        let chain = self.chain_from(&page, focus);
        let event = Object::new("MKeyPressEvent");
        event.set("keysym", Value::integer(keysym(pressed)));
        event.set("state", Value::integer(0));
        event.set("port", Value::integer(0));
        event.set("widget", widget_value(Some(&page)));
        event.set("context", self.render_context());
        let ev = object_value(event.clone());
        let run = Rc::new(KeyRun { chain, k: Cell::new(pressed), event, ev, page });
        // The calls it starts hold it until they end.
        self.key_step(vm, run, 0);
    }

    /// One widget after the other: the class, then the script.
    fn key_step(&self, vm: &mut Vm, run: Rc<KeyRun>, at: usize) {
        // (A script may give the event another key: the photo map's directions.)
        let sym = run.event.number("keysym", 0.0) as i32;
        if let Some(c) = KEYS.iter().find(|c| c.sym == sym) {
            run.k.set(c.key);
        }
        let k = run.k.get();
        let page = run.page.clone();
        if at >= run.chain.len() {
            // The page's own handling. Prologue's page (mRootWindow slot 64, 0x230548) takes Start as Accept, and makes its
            // activate event on the page itself, so a page without a focus hears onActivate (its opening movie's skip).
            let prologue = self.prologue();
            if k == Key::Accept || k == Key::Cancel || (prologue && k == Key::Start) {
                let accept = k != Key::Cancel;
                let focus = page.focus.borrow().focus.upgrade();
                let target = match focus {
                    Some(f) => Some(f),
                    None if accept && !prologue => None,
                    None => Some(page.clone()),
                };
                let Some(target) = target else { return };
                let e = Object::new(if accept { "MActivateEvent" } else { "MCancelEvent" });
                e.set("widget", widget_value(Some(&target)));
                e.set("context", self.render_context());
                let chain = self.chain_from_to_top(&target);
                self.run_chain(
                    vm,
                    chain,
                    0,
                    if accept { "onActivate" } else { "onCancel" }.into(),
                    vec![self.render_context(), object_value(e)],
                    None,
                );
            } else if matches!(k, Key::Up | Key::Down | Key::Left | Key::Right) {
                self.navigate(k);
            }
            return;
        }
        let w = run.chain[at].clone();
        if !Rc::ptr_eq(&w, &page) && widget_key(self, vm, &w, k) {
            return;
        }
        // A ScaleBar moves its value (0x238D10) and a ListBox its focus (0x2B3918) after the widget's script, when that did not
        // take the key.
        let scale = !Rc::ptr_eq(&w, &page) && (w.is("ScaleBar") || w.is("ListBox"));
        let Some(f) = script_function(&w, "onKeyPress") else {
            if scale && class_key_after(self, &w, k) {
                return;
            }
            return self.key_step(vm, run, at + 1);
        };
        let weak = self.weak();
        let what = format!("{}::onKeyPress", w.module.path());
        let args = vec![self.render_context(), run.ev.clone()];
        self.run(
            vm,
            &f,
            args,
            what,
            Some(Box::new(move |vm, result| {
                if result.is_number() && result.as_float() != 0.0 {
                    return;
                }
                let rt = up(&weak);
                if scale && class_key_after(&*rt, &w, k) {
                    return;
                }
                rt.key_step(vm, run, at + 1);
            })),
        );
    }

    /// The widget and each parent, up to the project.
    fn chain_from_to_top(&self, from: &W) -> Vec<W> {
        let mut chain = Vec::new();
        let mut w = Some(from.clone());
        while let Some(x) = w {
            w = x.parent_widget();
            chain.push(x);
        }
        chain
    }

    /// A key let go: the focused widget's script and then each parent's, until one deals with it.
    fn dispatch_release(&self, vm: &mut Vm, k: Key, to: Option<W>) {
        let Some(page) = self.current_page() else { return };
        let focus = to.or_else(|| page.focus.borrow().focus.upgrade());
        let chain = self.chain_from(&page, focus);
        let event = Object::new("MKeyReleaseEvent");
        event.set("keysym", Value::integer(keysym(k)));
        event.set("state", Value::integer(0));
        event.set("port", Value::integer(0));
        event.set("widget", widget_value(Some(&page)));
        event.set("context", self.render_context());
        self.run_chain(vm, chain, 0, "onKeyRelease".into(), vec![self.render_context(), object_value(event)], None);
    }

    /// The focus moves as the program's search orders the page's candidates (0x270118; the collector 0x26F9E0, the measure
    /// 0x26F0A8, the order 0x26F2B8), with the page's navigate_clip_angle (0), navigate_start_front (off) and
    /// navigate_wraparound (on):
    ///   - every rectangle is turned so the key's direction is +x ("along"; "across" the other);
    ///   - the focused entry is the topmost widget above the focus that can take it; F is its navigate source, S and T a
    ///     candidate's source and target;
    ///   - a candidate must lie ahead: the middle of S further along than the middle of F;
    ///   - from F's back edge (its front edge with navigate_start_front), a = T.x0 - edge + 1 and b = T.x1 - edge + 1; in line
    ///     (T and F overlap across): the smaller of the two that are not negative, angle 0; to the side: the one of smaller size,
    ///     the angle of the gap across to it, valid only below the clip angle (so never with the default 0);
    ///   - order: the larger group (inside the focus's scroll space first), the smaller angle, the nearer, the closer across (S
    ///     against F), the earlier made;
    ///   - with nothing valid and wraparound on, everything is measured again 10000 further along.
    ///
    /// The key is the page's whether or not the focus moved; the sound plays on a move.
    fn navigate(&self, k: Key) {
        #[derive(Clone, Copy, Default)]
        struct Bx {
            a0: f32,
            c0: f32,
            a1: f32,
            c1: f32,
        }
        #[derive(Clone, Copy)]
        struct Measure {
            valid: bool,
            angle: f32,
            distance: f32,
            across: f32,
            group: i32,
            order: usize,
        }
        let Some(page) = self.current_page() else { return };
        let all = focus_candidates(&page, true);
        if all.is_empty() {
            return;
        }
        let Some(mut focus) = page.focus.borrow().focus.upgrade() else {
            let first = first_focus(&page);
            self.set_focus_widget(&page, first.as_ref());
            return;
        };
        // The topmost focusable widget above the focus (a candidate hides what is inside it).
        let mut up_ = focus.parent_widget();
        while let Some(w) = up_ {
            if Rc::ptr_eq(&w, &page) {
                break;
            }
            if w.can_focus() && condition_holds(&w) && !w.insensitive() && !w.is("ListBox") {
                focus = w.clone();
            }
            up_ = w.parent_widget();
        }
        let turn = |r: &Rect, shift: f32| -> Bx {
            match k {
                Key::Right => Bx { a0: r.x + shift, c0: r.y, a1: r.x + r.w + shift, c1: r.y + r.h },
                Key::Left => Bx { a0: -(r.x + r.w) + shift, c0: -(r.y + r.h), a1: -r.x + shift, c1: -r.y },
                Key::Down => Bx { a0: r.y + shift, c0: -(r.x + r.w), a1: r.y + r.h + shift, c1: -r.x },
                _ => Bx { a0: -(r.y + r.h) + shift, c0: r.x, a1: -r.y + shift, c1: r.x + r.w },
            }
        };
        let (clip_angle, start_front, wraparound) = {
            let d = page.data.borrow();
            (
                d.number("navigate_clip_angle", 0.0),
                d.number("navigate_start_front", 0.0) != 0.0,
                !d.has("navigate_wraparound") || d.number("navigate_wraparound", 0.0) != 0.0,
            )
        };
        let mut f = Bx::default();
        let mut found = false;
        for c in &all {
            if Rc::ptr_eq(&c.widget, &focus) {
                f = turn(&c.source, 0.0);
                found = true;
            }
        }
        if !found {
            f = turn(&focus.screen_rect(), 0.0);
        }
        let measure = |c: &FocusCandidate, shift: f32| -> Measure {
            let mut m = Measure { valid: false, angle: 0.0, distance: 10000.0, across: 0.0, group: c.group, order: 0 };
            let s = turn(&c.source, shift);
            let t = turn(&c.target, shift);
            m.across = ((s.c0 + s.c1) * 0.5 - (f.c0 + f.c1) * 0.5).abs();
            // (Written as the original does: a NaN is not ahead.)
            #[allow(clippy::neg_cmp_op_on_partial_ord)]
            if !((f.a0 + f.a1) * 0.5 < (s.a0 + s.a1) * 0.5) {
                return m;
            }
            let edge = if start_front { f.a1 } else { f.a0 };
            let a = t.a0 - edge + 1.0;
            let b = t.a1 - edge + 1.0;
            let mut gap = -1.0;
            if t.c1 <= f.c0 {
                gap = f.c0 - t.c1;
            } else if f.c1 <= t.c0 {
                gap = t.c0 - f.c1;
            }
            if gap >= 0.0 {
                // to the side
                let along = if a.abs() < b.abs() { a } else { b };
                m.angle = gap.atan2(along) / std::f32::consts::PI * 180.0;
                m.distance = (along * along + gap * gap).sqrt();
                m.valid = m.angle < clip_angle;
                return m;
            }
            if a >= 0.0 && b >= 0.0 {
                m.distance = a.min(b);
                m.valid = true;
            } else if a >= 0.0 {
                m.distance = a;
                m.valid = true;
            } else if b >= 0.0 {
                m.distance = b;
                m.valid = true;
            }
            m
        };
        let before = |x: &Measure, y: &Measure| -> bool {
            if x.group != y.group {
                return x.group > y.group;
            }
            if x.angle != y.angle {
                return x.angle < y.angle;
            }
            if x.distance != y.distance {
                return x.distance < y.distance;
            }
            if x.across != y.across {
                return x.across < y.across;
            }
            x.order < y.order
        };
        let mut best: Option<W> = None;
        for pass in 0..2 {
            if best.is_some() || (pass == 1 && !wraparound) {
                break;
            }
            let mut best_m: Option<Measure> = None;
            for (i, c) in all.iter().enumerate() {
                if Rc::ptr_eq(&c.widget, &focus) {
                    continue;
                }
                let mut m = measure(c, if pass == 1 { 10000.0 } else { 0.0 });
                m.order = i;
                if !m.valid {
                    continue;
                }
                if best.is_none() || before(&m, &best_m.unwrap()) {
                    best = Some(c.widget.clone());
                    best_m = Some(m);
                }
            }
        }
        let Some(best) = best else { return };
        self.set_focus_widget(&page, Some(&best));
        self.navigate_sound_of(&page);
    }

    /// The page's sound for a move of the focus: its `navigate_sound`. ❓ "cursor" when the layout gives none (the name the
    /// page's constructor refers to, 0x232E00).
    fn navigate_sound_of(&self, page: &W) {
        let name = {
            let d = page.data.borrow();
            if d.has("navigate_sound") { d.text("navigate_sound", "") } else { "cursor".to_string() }
        };
        if name.is_empty() {
            return;
        }
        self.sound_call("sound", "play", &[Value::string(name)]);
    }
}

// ---------------------------------------------------------------------------------------------
// What the widgets and the actors ask of the runtime
// ---------------------------------------------------------------------------------------------

impl RuntimeHooks for Runtime {
    fn is_prologue(&self) -> bool {
        self.prologue()
    }

    fn context(&self) -> Value {
        self.render_context()
    }

    fn open_pages(&self) -> Vec<Rc<LiveWidget>> {
        self.pages()
    }

    fn translate(&self, page: &Rc<LiveWidget>, place: &str, key: &str) -> String {
        Runtime::translate(self, &widget_value(Some(page)), place, key)
    }

    fn attribute_of(&self, vm: &mut Vm, of: &Value, name: &str) -> Value {
        vm.attribute(of, name).unwrap_or_default()
    }

    fn track_actor(&self, actor: Rc<dyn Heap>) {
        let mut actors = self.actors.borrow_mut();
        if actors.iter().any(|w| w.upgrade().is_some_and(|a| same_heap(&*a, &*actor))) {
            return;
        }
        actors.push(Rc::downgrade(&actor));
    }

    fn add_watcher(&self, watcher: Rc<dyn Heap>) {
        let mut watchers = self.watchers.borrow_mut();
        if !watchers.iter().any(|w| same_heap(&**w, &*watcher)) {
            watchers.push(watcher);
        }
    }

    fn remove_watcher(&self, watcher: &dyn Heap) {
        self.watchers.borrow_mut().retain(|w| !same_heap(&**w, watcher));
    }

    fn sound(&self, object: &str, method: &str, args: &[Value]) {
        self.sound_call(object, method, args);
    }

    fn call_now(&self, vm: &mut Vm, w: &Rc<LiveWidget>, name: &str, args: Vec<Value>) {
        self.call_widget(vm, w, name, args);
    }

    /// The widget's script function queued as an event (run after the event being dispatched); nothing when the widget has no
    /// such function.
    fn queue_call(&self, w: &Rc<LiveWidget>, name: &str, args: Vec<Value>) {
        let Some(f) = script_function(w, name) else { return };
        self.events.borrow_mut().push_back(Event::call(f, args, format!("{}::{name}", w.module.path())));
    }

    fn set_focus(&self, page: &Rc<LiveWidget>, w: Option<&Rc<LiveWidget>>) {
        self.set_focus_widget(page, w);
    }

    fn key_repeated(&self) -> bool {
        self.key_repeated.get()
    }

    fn navigate_sound(&self, page: &Rc<LiveWidget>) {
        self.navigate_sound_of(page);
    }

    /// A function value queued the same way (a list box's callbacks).
    fn queue_function(&self, f: Value, args: Vec<Value>, label: String) {
        self.events.borrow_mut().push_back(Event::call(f, args, label));
    }
}
