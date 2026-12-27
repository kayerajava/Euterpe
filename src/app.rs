mod beat;
mod library;
mod look;
mod mix;
mod notes;
mod song;
mod sound;

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use euterpe_engine::*;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Theme as KitTheme, ThemeConfig};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::discord::{self, Activity};
use crate::settings::{self, Settings};
use crate::themes::{self, ui};
use library::Library;
use look::*;
use notes::Roll;
use song::Lanes;

const TOP: f32 = 56.;
/// The width of the names on the left, the same in every view.
const HEADS: f32 = 232.;
const UNDO: usize = 200;
/// How often unsaved work is kept aside.
const KEEP: Duration = Duration::from_secs(20);
/// After this long without playing or a change, Discord shows nothing.
const IDLE: Duration = Duration::from_secs(600);
const ON_DISCORD: &str = "discord";
const SONG_ON_DISCORD: &str = "discord_song";

actions!(euterpe, [New, Open, Save, SaveAs, Export, Undo, Redo, Copy, Cut, Paste, Duplicate, SelectAll, Delete, ShowBeat, ShowNotes, ShowSong, ShowMix,
    TogglePanel, ToggleLibrary, Sharp, Flat, OctaveUp, OctaveDown]);

pub struct Assets;

macro_rules! icons {
    ($path:expr, $($name:literal),*) => {
        match $path {
            $(concat!("euterpe/", $name, ".svg") => Some(&include_bytes!(concat!("../assets/icons/", $name, ".svg"))[..]),)*
            _ => None,
        }
    };
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let own = icons!(
            path, "beat", "check", "chevron-down", "chevron-right", "close", "copy", "export", "file", "folder", "keyboard", "knobs", "library", "loud", "lyre", "lyre-strings", "metronome", "minus",
            "mix", "moon", "mute", "note", "palette", "play", "plus", "record", "redo", "repeat", "save", "search", "settings", "solo", "song", "stop", "sun", "system", "trash",
            "undo", "win-close", "win-max", "win-min"
        );
        match own {
            Some(bytes) => Ok(Some(Cow::Borrowed(bytes))),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}

pub fn init(cx: &mut App) {
    cx.text_system()
        .add_fonts(vec![
            Cow::Borrowed(&include_bytes!("../assets/fonts/Inter-Regular.ttf")[..]),
            Cow::Borrowed(&include_bytes!("../assets/fonts/Inter-SemiBold.ttf")[..]),
        ])
        .expect("the bundled fonts load");
    let own = Some("Euterpe && !Input");
    cx.bind_keys([
        KeyBinding::new("ctrl-n", New, None),
        KeyBinding::new("ctrl-o", Open, None),
        KeyBinding::new("ctrl-s", Save, None),
        KeyBinding::new("ctrl-shift-s", SaveAs, None),
        KeyBinding::new("ctrl-e", Export, None),
        KeyBinding::new("ctrl-1", ShowBeat, None),
        KeyBinding::new("ctrl-2", ShowNotes, None),
        KeyBinding::new("ctrl-3", ShowSong, None),
        KeyBinding::new("ctrl-4", ShowMix, None),
        KeyBinding::new("ctrl-b", TogglePanel, None),
        KeyBinding::new("ctrl-l", ToggleLibrary, None),
        // In a field with text these belong to the text.
        KeyBinding::new("ctrl-z", Undo, own),
        KeyBinding::new("ctrl-y", Redo, own),
        KeyBinding::new("ctrl-shift-z", Redo, own),
        KeyBinding::new("ctrl-c", Copy, own),
        KeyBinding::new("ctrl-x", Cut, own),
        KeyBinding::new("ctrl-v", Paste, own),
        KeyBinding::new("ctrl-d", Duplicate, own),
        KeyBinding::new("ctrl-a", SelectAll, own),
        KeyBinding::new("delete", Delete, own),
        KeyBinding::new("backspace", Delete, own),
        KeyBinding::new("up", Sharp, own),
        KeyBinding::new("down", Flat, own),
        KeyBinding::new("shift-up", OctaveUp, own),
        KeyBinding::new("shift-down", OctaveDown, own),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Beat,
    Notes,
    Song,
    Mix,
}

/// Whose knob it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Sound(u32),
    Strip(u32),
    Master,
}

/// What the mouse is doing while its button is down.
enum Drag {
    Knob { owner: Owner, knob: usize, from: Pixels, place: f32 },
    Fader { owner: Owner, area: Place },
    Tempo { from: Pixels, bpm: f32 },
    Steps { channel: u32, on: bool, last: u32 },
    Roll(notes::Pull),
    Lanes(song::Pull),
}

/// What a menu entry does.
#[derive(Clone, Debug)]
enum Act {
    /// Turns a setting on or off.
    Flip(&'static str),
    New,
    Open,
    OpenPath(PathBuf),
    Save,
    SaveAs,
    Export,
    Demo,
    RenameChannel(u32),
    SwapSound(u32),
    CopyChannel(u32),
    MoveChannel(u32, i32),
    PaintChannel(u32, u8),
    Pumps(u32),
    ClearChannel(u32),
    DropChannel(u32),
    RenamePattern(u32),
    CopyPattern(u32),
    PaintPattern(u32, u8),
    DropPattern(u32),
    PickPattern(u32),
    NewPattern,
    Key(u8),
    Scale(usize),
    Snap(u32),
    Swing(f32),
    Stamp(usize),
    Theme(Option<&'static str>),
    Program(u32, i32, i32),
}

enum Entry {
    Line,
    Title(&'static str),
    /// Words, a shortcut, whether it is ticked, and what it does.
    Do(SharedString, &'static str, bool, Act),
    Colors(Vec<(u8, Act)>),
    Look(&'static themes::Theme, bool),
}

struct Menu {
    at: Point<Pixels>,
    entries: Vec<Entry>,
}

#[derive(Clone, Copy, PartialEq)]
enum Named {
    Channel(u32),
    Pattern(u32),
}

struct Naming {
    what: Named,
    input: Entity<InputState>,
    _watch: Subscription,
}

pub struct Euterpe {
    project: Project,
    studio: Studio,
    path: Option<PathBuf>,
    dirty: bool,
    past: Vec<Project>,
    future: Vec<Project>,
    view: View,
    /// The sound and the pattern that are worked on.
    channel: u32,
    pattern: u32,
    /// The master strip is picked in the mixer.
    on_master: bool,
    /// The bar that the step sequencer shows.
    page: u32,
    whole_song: bool,
    repeat: Option<(u32, u32)>,
    recording: bool,
    click: bool,
    panel: bool,
    all_knobs: bool,
    drag: Option<Drag>,
    /// Where the steps of the step sequencer are.
    steps_area: Place,
    roll: Roll,
    lanes: Lanes,
    library: Library,
    menu: Option<Menu>,
    naming: Option<Naming>,
    /// Keys of the computer keyboard that are down: which, the note, the sound, when.
    held: Vec<(String, u8, u32, u32)>,
    levels: Vec<f32>,
    master: Frame,
    /// Redraws until then, so meters can fall.
    awake: Instant,
    said: Option<(SharedString, Instant)>,
    export: Option<Arc<AtomicU32>>,
    settings: Settings,
    /// What Discord was told last, and the way to it once it is needed.
    discord: Option<Sender<Option<Activity>>>,
    told: Option<Activity>,
    since: u64,
    focus: FocusHandle,
    _watch: Subscription,
}

impl Euterpe {
    pub fn new(start: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let look = cx.observe_window_appearance(window, |this, window, cx| this.apply_theme(window, cx));
        let project = demo::project();
        let mut this = Self {
            studio: Studio::new(!cfg!(feature = "driver")),
            path: None,
            dirty: false,
            past: Vec::new(),
            future: Vec::new(),
            view: View::Beat,
            channel: 0,
            pattern: 0,
            on_master: false,
            page: 0,
            whole_song: false,
            repeat: None,
            recording: false,
            click: false,
            panel: true,
            all_knobs: false,
            drag: None,
            steps_area: Place::default(),
            roll: Roll::default(),
            lanes: Lanes::default(),
            library: Library::new(window, cx),
            menu: None,
            naming: None,
            held: Vec::new(),
            levels: Vec::new(),
            master: [0.; 2],
            awake: Instant::now(),
            said: None,
            export: None,
            settings: Settings::load(),
            discord: None,
            told: None,
            since: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs()),
            focus: cx.focus_handle(),
            project,
            _watch: look,
        };
        this.apply_theme(window, cx);
        this.show_project(demo::project(), None, cx);
        // Work that a crash left behind comes first.
        if let Some(text) = aside().and_then(|p| std::fs::read_to_string(p).ok()) {
            if let Ok(project) = Project::read(&text) {
                this.show_project(project, None, cx);
                this.dirty = true;
                this.say("Your unsaved work from last time is back.", cx);
            }
        } else if let Some(path) = start {
            this.open_path(&path, cx);
        }
        this.focus.focus(window, cx);
        let view = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| view.update(cx, |this, cx| this.may_quit(window, cx)).unwrap_or(true));
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(KEEP).await;
                let Ok(work) = this.update(cx, |this, _| {
                    this.tell_discord();
                    this.dirty.then(|| this.project.clone())
                }) else { break };
                if let (Some(project), Some(path)) = (work, aside()) {
                    cx.background_executor().spawn(async move { settings::write_safely(&path, &project.write()).ok() }).await;
                }
            }
        })
        .detach();
        this
    }

    fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = matches!(window.appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark);
        let theme = themes::pick(self.settings.theme(), dark);
        themes::set(theme.colors);
        let config: ThemeConfig = serde_json::from_value(themes::config(theme)).expect("the theme has the right form");
        KitTheme::update(cx, |t| {
            t.apply_config(&Rc::new(config));
            t.font_family = "Inter".into();
        });
        cx.refresh_windows();
        cx.notify();
    }

    fn say(&mut self, words: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.said = Some((words.into(), Instant::now()));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
        cx.notify();
    }

    // Changing the project

    /// Remembers how it was, for undo.
    fn remember(&mut self) {
        if self.past.len() >= UNDO {
            self.past.remove(0);
        }
        self.past.push(self.project.clone());
        self.future.clear();
    }

    /// Changes the project in one step that can be undone.
    fn edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Project)) {
        self.remember();
        change(&mut self.project);
        self.changed(cx);
    }

    /// Lets everyone know that the project is different now.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.dirty = true;
        self.settle();
        self.studio.update(&self.project);
        self.studio.send(Msg::Range(self.range()));
        cx.notify();
    }

    /// Makes sure that what is picked still exists.
    fn settle(&mut self) {
        if self.project.channel(self.channel).is_none() {
            self.channel = self.project.channels.first().map_or(0, |c| c.id);
        }
        if self.project.pattern(self.pattern).is_none() {
            self.pattern = self.project.patterns.first().map_or(0, |p| p.id);
        }
        self.page = self.page.min(self.pattern().bars.max(1) - 1);
        let count = self.project.pattern(self.pattern).map_or(0, |p| p.of(self.channel).len());
        self.roll.picked.retain(|i| *i < count);
        if self.repeat.is_some_and(|(_, to)| to > self.project.bars().max(1)) {
            self.repeat = None;
            self.studio.send(Msg::Loop(None));
        }
    }

    fn step_back(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(old) = self.past.pop() {
            self.future.push(std::mem::replace(&mut self.project, old));
            self.roll.picked.clear();
            self.changed(cx);
        }
    }

    fn step_forward(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(new) = self.future.pop() {
            self.past.push(std::mem::replace(&mut self.project, new));
            self.roll.picked.clear();
            self.changed(cx);
        }
    }

    fn pattern(&self) -> &Pattern {
        self.project.pattern(self.pattern).unwrap_or(&self.project.patterns[0])
    }

    /// The notes of the picked sound in the picked pattern.
    fn notes_mut(&mut self) -> Option<&mut Vec<Note>> {
        let channel = self.channel;
        self.project.channel(channel)?;
        Some(self.project.pattern_mut(self.pattern)?.notes.entry(channel).or_default())
    }

    fn pick_channel(&mut self, id: u32, cx: &mut Context<Self>) {
        if self.channel != id {
            self.channel = id;
            self.roll.picked.clear();
            self.roll.center = true;
        }
        self.on_master = false;
        cx.notify();
    }

    fn pick_pattern(&mut self, id: u32, cx: &mut Context<Self>) {
        self.pattern = id;
        self.page = 0;
        // Shows a sound that plays in it, if the picked one does not.
        if let Some(pattern) = self.project.pattern(id).filter(|p| p.of(self.channel).is_empty())
            && let Some(c) = self.project.channels.iter().find(|c| !pattern.of(c.id).is_empty())
        {
            self.channel = c.id;
        }
        self.roll.picked.clear();
        self.roll.center = true;
        self.settle();
        self.studio.send(Msg::Range(self.range()));
        cx.notify();
    }

    // Playing

    fn range(&self) -> Range {
        if self.whole_song { Range::Song } else { Range::Pattern(self.pattern) }
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.studio.meters.playing() {
            self.studio.send(Msg::Stop);
            self.recording = false;
            if !self.whole_song {
                self.studio.send(Msg::Seek(0));
            }
        } else {
            if self.whole_song && self.project.clips.is_empty() {
                self.say("The song is empty. Draw patterns into it first.", cx);
                return;
            }
            let range = self.range();
            self.studio.play(range);
        }
        self.wake(cx);
    }

    fn seek(&mut self, tick: u32, cx: &mut Context<Self>) {
        self.studio.send(Msg::Seek(tick));
        self.wake(cx);
    }

    fn play_whole(&mut self, whole: bool, cx: &mut Context<Self>) {
        if self.whole_song != whole {
            self.whole_song = whole;
            self.studio.send(Msg::Range(self.range()));
            self.wake(cx);
        }
    }

    fn show(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        // What is seen is what plays, unless it plays already.
        if !self.studio.meters.playing() && view != View::Mix {
            self.play_whole(view == View::Song, cx);
        }
        self.wake(cx);
    }

    fn wake(&mut self, cx: &mut Context<Self>) {
        self.awake = Instant::now() + Duration::from_millis(1500);
        cx.notify();
    }

    fn press(&mut self, channel: u32, key: u8, vel: f32, cx: &mut Context<Self>) {
        self.studio.send(Msg::Press { channel, key, vel });
        self.wake(cx);
    }

    /// The key that a key of the computer keyboard plays, as on a piano in two rows.
    fn piano_key(&self, key: &str) -> Option<u8> {
        const LOW: [&str; 12] = ["z", "s", "x", "d", "c", "v", "g", "b", "h", "n", "j", "m"];
        const HIGH: [&str; 13] = ["q", "2", "w", "3", "e", "r", "5", "t", "6", "y", "7", "u", "i"];
        let base = self.roll.octave as usize * 12;
        let step = LOW.iter().position(|k| *k == key).or_else(|| HIGH.iter().position(|k| *k == key).map(|i| i + 12))?;
        u8::try_from(base + step).ok().filter(|k| *k < 128)
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        if stroke.key == "escape" {
            if self.menu.take().is_none() && self.naming.take().is_none() && !self.library.open {
                self.roll.picked.clear();
            }
            self.library.open = false;
            self.focus.focus(window, cx);
            return cx.notify();
        }
        if !self.focus.is_focused(window) || stroke.modifiers.control || stroke.modifiers.alt || stroke.modifiers.platform || event.is_held {
            return;
        }
        if stroke.key == "space" {
            return self.toggle_play(cx);
        }
        let Some(channel) = self.project.channel(self.channel) else { return };
        let (id, drum) = (channel.id, channel.sound.is_drum());
        // Every key hits a drum as it is.
        let Some(key) = self.piano_key(&stroke.key).map(|k| if drum { ROOT } else { k }) else { return };
        let now = self.studio.meters.place() as u32;
        self.held.push((stroke.key.clone(), key, id, now));
        self.press(id, key, 0.8, cx);
    }

    fn key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.held.iter().position(|h| h.0 == event.keystroke.key) else { return };
        let (_, key, channel, from) = self.held.remove(at);
        self.studio.send(Msg::Lift { channel, key });
        if self.recording && self.studio.meters.playing() && !self.whole_song && self.project.channel(channel).is_some() {
            let len = self.pattern().len();
            let snap = self.roll.snap.max(1);
            let at = (from + snap / 2) / snap * snap % len;
            let long = (self.studio.meters.place() as u32 + len - from) % len;
            let note = Note { at, len: long.max(STEP / 2).min(len - at), key, vel: 0.8 };
            let pattern = self.pattern;
            self.edit(cx, |p| {
                if let Some(p) = p.pattern_mut(pattern) {
                    let notes = p.notes.entry(channel).or_default();
                    notes.retain(|n| (n.at, n.key) != (note.at, note.key));
                    notes.push(note);
                }
            });
        }
    }

    // Files

    fn show_project(&mut self, project: Project, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.studio.send(Msg::Stop);
        self.studio.send(Msg::Seek(0));
        self.project = project;
        (self.path, self.dirty) = (path, false);
        self.past.clear();
        self.future.clear();
        (self.channel, self.pattern, self.page, self.on_master, self.recording) = (0, 0, 0, false, false);
        self.repeat = None;
        self.studio.send(Msg::Loop(None));
        self.roll = Roll::default();
        self.lanes = Lanes::default();
        self.settle();
        self.studio.update(&self.project);
        self.studio.send(Msg::Range(self.range()));
        let missing = self.project.channels.iter().filter(|c| c.sound.file().is_some_and(|f| self.studio.shelf.is_missing(f))).count();
        if missing > 0 {
            self.say(format!("{missing} sound files are missing. Right click a sound and pick another one."), cx);
        }
        cx.notify();
    }

    fn open_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        match std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|t| Project::read(&t)) {
            Ok(project) => {
                self.show_project(project, Some(path.into()), cx);
                self.settings.used(path);
                forget_aside();
            }
            Err(e) => self.say(format!("Could not open {}: {e}", name_of(path)), cx),
        }
    }

    fn save_to(&mut self, path: PathBuf, cx: &mut Context<Self>) -> bool {
        self.project.name = path.file_stem().map_or("Untitled".into(), |n| n.to_string_lossy().into_owned());
        match settings::write_safely(&path, &self.project.write()) {
            Ok(()) => {
                self.settings.used(&path);
                self.say(format!("Saved {}", name_of(&path)), cx);
                (self.path, self.dirty) = (Some(path), false);
                forget_aside();
                true
            }
            Err(e) => {
                self.say(format!("Could not save: {e}"), cx);
                false
            }
        }
    }

    fn save(&mut self, then: Option<After>, window: &mut Window, cx: &mut Context<Self>) {
        match self.path.clone() {
            Some(path) => {
                if self.save_to(path, cx) {
                    self.after(then, window, cx);
                }
            }
            None => self.save_as(then, window, cx),
        }
    }

    fn save_as(&mut self, then: Option<After>, window: &mut Window, cx: &mut Context<Self>) {
        let dir = self.path.as_ref().and_then(|p| p.parent()).map_or_else(music_dir, Path::to_path_buf);
        let picked = cx.prompt_for_new_path(&dir, Some(&format!("{}.euterpe", self.project.name)));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut path))) = picked.await else { return };
            if path.extension().is_none() {
                path.set_extension("euterpe");
            }
            this.update_in(cx, |this, window, cx| {
                if this.save_to(path, cx) {
                    this.after(then, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn after(&mut self, then: Option<After>, window: &mut Window, cx: &mut Context<Self>) {
        match then {
            None => {}
            Some(After::Quit) => {
                forget_aside();
                window.remove_window();
            }
            Some(After::New) => {
                forget_aside();
                self.show_project(starter(), None, cx);
            }
            Some(After::Demo) => {
                forget_aside();
                self.show_project(demo::project(), None, cx);
            }
            Some(After::Open(Some(path))) => self.open_path(&path, cx),
            Some(After::Open(None)) => {
                let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
                cx.spawn_in(window, async move |this, cx| {
                    let Ok(Ok(Some(paths))) = picked.await else { return };
                    this.update(cx, |this, cx| paths.first().into_iter().for_each(|p| this.open_path(p, cx))).ok();
                })
                .detach();
            }
        }
    }

    /// Asks about unsaved work first.
    fn leave(&mut self, then: After, window: &mut Window, cx: &mut Context<Self>) {
        if !self.dirty {
            return self.after(Some(then), window, cx);
        }
        let answer = window.prompt(PromptLevel::Warning, &format!("Save \"{}\" first?", self.project.name), None, &["Save", "Don't save", "Cancel"], cx);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            this.update_in(cx, |this, window, cx| match answer {
                Ok(0) => this.save(Some(then), window, cx),
                Ok(1) => this.after(Some(then), window, cx),
                _ => {}
            })
            .ok();
        })
        .detach();
    }

    fn may_quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dirty {
            self.leave(After::Quit, window, cx);
            return false;
        }
        forget_aside();
        true
    }

    fn export(&mut self, _: &Export, window: &mut Window, cx: &mut Context<Self>) {
        if self.export.is_some() {
            return;
        }
        // Without a song, the pattern is what there is.
        let range = if self.project.clips.is_empty() { Range::Pattern(self.pattern) } else { Range::Song };
        let picked = cx.prompt_for_new_path(&music_dir(), Some(&format!("{}.wav", self.project.name)));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut path))) = picked.await else { return };
            if path.extension().is_none() {
                path.set_extension("wav");
            }
            let done = Arc::new(AtomicU32::new(0));
            let Ok((project, mut shelf)) = this.update(cx, |this, cx| {
                this.export = Some(done.clone());
                this.wake(cx);
                (this.project.clone(), this.studio.shelf.clone())
            }) else { return };
            let to = path.clone();
            let work = cx.background_executor().spawn(async move {
                let frames = render(&project, range, 48000, &mut shelf, |part| done.store((part * 100.) as u32, Relaxed));
                file::write_wav(&to, &frames, 48000)
            });
            let result = work.await;
            this.update(cx, |this, cx| {
                this.export = None;
                match result {
                    Ok(()) => this.say(format!("Exported {}", name_of(&path)), cx),
                    Err(e) => this.say(format!("Could not export: {e}"), cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Files that were dropped on the window: a project, or sounds.
    fn take_files(&mut self, files: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        for path in files.paths() {
            let end = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if end == "euterpe" {
                return self.leave(After::Open(Some(path.clone())), window, cx);
            }
            self.add_file(path, &end, cx);
        }
    }

    fn add_file(&mut self, path: &Path, end: &str, cx: &mut Context<Self>) {
        let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let sound = match end {
            "wav" | "mp3" | "flac" | "ogg" if self.studio.shelf.tape(path).is_some() => Sound::Sample(Sample { path: path.into(), ..Sample::default() }),
            "sf2" => match self.studio.shelf.programs(path).first() {
                Some((bank, program, _)) => Sound::Font(euterpe_engine::Font { path: path.into(), bank: *bank, program: *program, ..Default::default() }),
                None => return self.say(format!("Could not read {}", name_of(path)), cx),
            },
            _ => return self.say(format!("Could not read {}. Euterpe opens WAV, MP3, FLAC, OGG and SF2.", name_of(path)), cx),
        };
        if let Some(id) = self.library.target.filter(|_| self.library.open) {
            return self.edit(cx, |p| {
                if let Some(c) = p.channel_mut(id) {
                    (c.name, c.sound) = (name, sound);
                }
            });
        }
        let id = self.project.fresh_id();
        let color = (id % themes::DYES as u32) as u8;
        self.edit(cx, |p| p.channels.push(Channel { id, name, color, sound, strip: Strip::default(), pumps: false }));
        self.pick_channel(id, cx);
    }

    // Knobs

    fn knobs(&mut self, owner: Owner) -> Option<&mut dyn Knobs> {
        match owner {
            Owner::Sound(id) => self.project.channel_mut(id).map(|c| c.sound.inner_mut()),
            Owner::Strip(id) => self.project.channel_mut(id).map(|c| &mut c.strip as &mut dyn Knobs),
            Owner::Master => Some(&mut self.project.master),
        }
    }

    fn turn(&mut self, owner: Owner, knob: usize, place: f32, cx: &mut Context<Self>) {
        if let Some(all) = self.knobs(owner)
            && let Some(k) = all.knobs().get(knob)
        {
            let value = k.value(place);
            all.set(knob, value);
            self.changed(cx);
        }
    }

    /// A knob with its name. While it moves, its value takes the place of the name.
    fn knob(&self, owner: Owner, all: &dyn Knobs, at: usize, color: u32, usual: f32, cx: &mut Context<Self>) -> AnyElement {
        let knob = &all.knobs()[at];
        let (value, place) = (all.get(at), knob_place(knob, all.get(at)));
        let moving = matches!(&self.drag, Some(Drag::Knob { owner: o, knob: k, .. }) if (*o, *k) == (owner, at));
        let words: SharedString = if moving { knob.text(value).into() } else { knob.name.into() };
        let id = SharedString::from(format!("knob-{owner:?}-{at}"));
        div()
            .id(id)
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap(px(5.))
            .w(px(68.))
            .cursor(CursorStyle::ResizeUpDown)
            .child(dial(place, knob.unit, 42., color))
            .child(div().text_size(px(11.5)).whitespace_nowrap().text_color(rgb(if moving { ui().ink } else { ui().muted })).child(words))
            .when(!moving, |d| d.tooltip(tip(format!("{}: {}", knob.name, knob.text(value)))))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.focus.focus(window, cx);
                    this.remember();
                    if event.click_count == 2 {
                        if let Some(all) = this.knobs(owner) {
                            all.set(at, usual);
                        }
                        return this.changed(cx);
                    }
                    this.drag = Some(Drag::Knob { owner, knob: at, from: event.position.y, place });
                    cx.notify();
                }),
            )
            .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                let up: f32 = event.delta.pixel_delta(px(20.)).y.into();
                if up != 0. {
                    this.remember();
                    this.turn(owner, at, place + up.signum() * 0.02, cx);
                }
            }))
            .into_any_element()
    }

    // The mouse

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        if event.pressed_button.is_none() {
            // The button went up where nobody saw it.
            return self.let_go(cx);
        }
        let at = event.position;
        match &drag {
            Drag::Knob { owner, knob, from, place } => {
                let slow = if event.modifiers.shift { 900. } else { 170. };
                let moved: f32 = (*from - at.y).into();
                self.turn(*owner, *knob, place + moved / slow, cx);
            }
            Drag::Fader { owner, area } => {
                let (owner, place) = (*owner, 1. - (at.y - area.get().top()) / area.get().size.height);
                self.turn(owner, 0, place, cx);
            }
            Drag::Tempo { from, bpm } => {
                let moved: f32 = (*from - at.y).into();
                self.project.bpm = (bpm + (moved / 3.).round()).clamp(40., 240.);
                self.changed(cx);
            }
            Drag::Steps { channel, on, last } => {
                let (channel, on, now) = (*channel, *on, self.step_at(at));
                self.paint_steps(channel, on, *last, now, cx);
                self.drag = Some(Drag::Steps { channel, on, last: now });
            }
            Drag::Roll(pull) => {
                let pull = pull.clone();
                self.pull_roll(pull, event, cx);
            }
            Drag::Lanes(pull) => {
                let pull = *pull;
                self.pull_lanes(pull, event, cx);
            }
        }
        self.drag.get_or_insert(drag);
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if let Some(Drag::Roll(pull)) = &self.drag {
            let pull = pull.clone();
            self.end_roll(pull, cx);
        }
        self.drag = None;
        cx.notify();
    }

    // Names and menus

    fn rename(&mut self, what: Named, window: &mut Window, cx: &mut Context<Self>) {
        let old = match what {
            Named::Channel(id) => self.project.channel(id).map(|c| c.name.clone()),
            Named::Pattern(id) => self.project.pattern(id).map(|p| p.name.clone()),
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(old.unwrap_or_default()));
        let watch = cx.subscribe_in(&input, window, |this, input, event, window, cx| {
            if !matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                return;
            }
            let Some(naming) = this.naming.take() else { return };
            let name: String = input.read(cx).value().trim().chars().take(40).collect();
            if !name.is_empty() {
                this.edit(cx, |p| match naming.what {
                    Named::Channel(id) => p.channel_mut(id).into_iter().for_each(|c| c.name = name.clone()),
                    Named::Pattern(id) => p.pattern_mut(id).into_iter().for_each(|c| c.name = name.clone()),
                });
            }
            this.focus.focus(window, cx);
            cx.notify();
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
        });
        self.naming = Some(Naming { what, input, _watch: watch });
        cx.notify();
    }

    /// The name of something, or a field while it is renamed.
    fn name(&self, what: Named, name: &str) -> AnyElement {
        match &self.naming {
            Some(naming) if naming.what == what => div().flex_1().min_w_0().child(Input::new(&naming.input).h(px(28.))).into_any_element(),
            _ => div().flex_1().min_w_0().truncate().child(name.to_string()).into_any_element(),
        }
    }

    fn open_menu(&mut self, at: Point<Pixels>, entries: Vec<Entry>, cx: &mut Context<Self>) {
        self.menu = Some(Menu { at, entries });
        cx.notify();
    }

    fn act(&mut self, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.focus.focus(window, cx);
        match act {
            Act::New => self.leave(After::New, window, cx),
            Act::Open => self.leave(After::Open(None), window, cx),
            Act::OpenPath(path) => self.leave(After::Open(Some(path)), window, cx),
            Act::Demo => self.leave(After::Demo, window, cx),
            Act::Save => self.save(None, window, cx),
            Act::SaveAs => self.save_as(None, window, cx),
            Act::Export => self.export(&Export, window, cx),
            Act::RenameChannel(id) => self.rename(Named::Channel(id), window, cx),
            Act::SwapSound(id) => self.open_library(Some(id), window, cx),
            Act::CopyChannel(id) => {
                let new = self.project.fresh_id();
                self.edit(cx, |p| {
                    let Some(at) = p.channels.iter().position(|c| c.id == id) else { return };
                    let copy = Channel { id: new, ..p.channels[at].clone() };
                    p.channels.insert(at + 1, copy);
                    for pattern in &mut p.patterns {
                        if let Some(notes) = pattern.notes.get(&id).cloned() {
                            pattern.notes.insert(new, notes);
                        }
                    }
                });
                self.pick_channel(new, cx);
            }
            Act::MoveChannel(id, by) => self.edit(cx, |p| {
                if let Some(at) = p.channels.iter().position(|c| c.id == id) {
                    let to = (at as i32 + by).clamp(0, p.channels.len() as i32 - 1) as usize;
                    let channel = p.channels.remove(at);
                    p.channels.insert(to, channel);
                }
            }),
            Act::PaintChannel(id, color) => self.edit(cx, |p| p.channel_mut(id).into_iter().for_each(|c| c.color = color)),
            Act::Pumps(id) => self.edit(cx, |p| p.channel_mut(id).into_iter().for_each(|c| c.pumps = !c.pumps)),
            Act::ClearChannel(id) => {
                let pattern = self.pattern;
                self.edit(cx, |p| p.pattern_mut(pattern).into_iter().for_each(|p| drop(p.notes.remove(&id))));
            }
            Act::DropChannel(id) => self.edit(cx, |p| {
                p.channels.retain(|c| c.id != id);
                p.patterns.iter_mut().for_each(|p| drop(p.notes.remove(&id)));
            }),
            Act::RenamePattern(id) => self.rename(Named::Pattern(id), window, cx),
            Act::CopyPattern(id) => {
                let new = self.project.fresh_id();
                self.edit(cx, |p| {
                    let Some(at) = p.patterns.iter().position(|q| q.id == id) else { return };
                    let mut copy = Pattern { id: new, ..p.patterns[at].clone() };
                    copy.name = format!("{} copy", copy.name);
                    copy.color = (copy.color + 1) % themes::DYES;
                    p.patterns.insert(at + 1, copy);
                });
                self.pick_pattern(new, cx);
            }
            Act::PaintPattern(id, color) => self.edit(cx, |p| p.pattern_mut(id).into_iter().for_each(|c| c.color = color)),
            Act::DropPattern(id) if self.project.patterns.len() > 1 => {
                self.edit(cx, |p| {
                    p.patterns.retain(|c| c.id != id);
                    p.clips.retain(|c| c.pattern != id);
                });
            }
            Act::DropPattern(_) => self.say("A project needs at least one pattern.", cx),
            Act::PickPattern(id) => self.pick_pattern(id, cx),
            Act::NewPattern => self.new_pattern(cx),
            Act::Key(key) => self.edit(cx, |p| p.key = key),
            Act::Scale(scale) => self.edit(cx, |p| p.scale = scale),
            Act::Swing(swing) => self.edit(cx, |p| p.swing = swing),
            Act::Snap(snap) => self.roll.snap = snap,
            Act::Stamp(stamp) => self.roll.stamp = stamp,
            Act::Flip(name) => {
                self.settings.flip(name);
                self.tell_discord();
            }
            Act::Theme(name) => {
                self.settings.set_theme(name);
                self.apply_theme(window, cx);
            }
            Act::Program(id, b, n) => self.edit(cx, |p| {
                if let Some(Channel { sound: Sound::Font(font), .. }) = p.channel_mut(id) {
                    (font.bank, font.program) = (b, n);
                }
            }),
        }
        cx.notify();
    }

    fn new_pattern(&mut self, cx: &mut Context<Self>) {
        let id = self.project.fresh_id();
        let count = self.project.patterns.len();
        self.edit(cx, |p| p.patterns.push(Pattern { id, name: format!("Pattern {}", count + 1), color: (count * 5 % themes::DYES as usize) as u8, bars: 1, notes: Default::default() }));
        self.pick_pattern(id, cx);
    }

    /// Passes a change on to Discord, if the user wants that.
    fn tell_discord(&mut self) {
        let away = !self.studio.meters.playing() && self.awake.elapsed() > IDLE;
        let want = (self.settings.flag(ON_DISCORD) && !away).then(|| Activity {
            about: match self.view {
                View::Beat => "Making a beat",
                View::Notes => "Writing notes",
                View::Song => "Arranging a song",
                View::Mix => "Mixing a song",
            }
            .into(),
            song: self.settings.flag(SONG_ON_DISCORD).then(|| self.project.name.clone()),
            since: self.since,
        });
        if want != self.told {
            self.told = want.clone();
            self.discord.get_or_insert_with(discord::start).send(want).ok();
        }
    }

    fn file_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mut all = vec![
            Entry::Do("New project".into(), "Ctrl N", false, Act::New),
            Entry::Do("Open…".into(), "Ctrl O", false, Act::Open),
            Entry::Do("Save".into(), "Ctrl S", false, Act::Save),
            Entry::Do("Save as…".into(), "Ctrl Shift S", false, Act::SaveAs),
            Entry::Line,
            Entry::Do("Export as WAV…".into(), "Ctrl E", false, Act::Export),
            Entry::Line,
            Entry::Do("Open the demo song".into(), "", false, Act::Demo),
        ];
        let recent: Vec<_> = self.settings.recent().into_iter().filter(|p| p.is_file()).take(5).collect();
        if !recent.is_empty() {
            all.extend([Entry::Line, Entry::Title("Recent")]);
            all.extend(recent.into_iter().map(|p| Entry::Do(p.file_stem().unwrap_or_default().to_string_lossy().into_owned().into(), "", false, Act::OpenPath(p))));
        }
        let on = self.settings.flag(ON_DISCORD);
        all.extend([Entry::Line, Entry::Title("Discord"), Entry::Do("Show on my profile".into(), "", on, Act::Flip(ON_DISCORD))]);
        if on {
            all.push(Entry::Do("With the name of the song".into(), "", self.settings.flag(SONG_ON_DISCORD), Act::Flip(SONG_ON_DISCORD)));
        }
        self.open_menu(at, all, cx);
    }

    fn theme_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let now = self.settings.theme().map(str::to_string);
        let mut all = vec![Entry::Do("Same as Windows".into(), "", now.is_none(), Act::Theme(None)), Entry::Line];
        all.extend(themes::ALL.iter().map(|t| Entry::Look(t, now.as_deref() == Some(&t.name))));
        self.open_menu(at, all, cx);
    }

    fn colors(make: impl Fn(u8) -> Act) -> Entry {
        Entry::Colors((0..themes::DYES).map(|i| (i, make(i))).collect())
    }

    fn channel_menu(&mut self, id: u32, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.pick_channel(id, cx);
        let pumps = self.project.channel(id).is_some_and(|c| c.pumps);
        self.open_menu(at, vec![
            Entry::Do("Pick another sound…".into(), "", false, Act::SwapSound(id)),
            Entry::Do("Rename".into(), "", false, Act::RenameChannel(id)),
            Entry::Do("Duplicate".into(), "", false, Act::CopyChannel(id)),
            Entry::Do("Move up".into(), "", false, Act::MoveChannel(id, -1)),
            Entry::Do("Move down".into(), "", false, Act::MoveChannel(id, 1)),
            Entry::Line,
            Self::colors(|i| Act::PaintChannel(id, i)),
            Entry::Line,
            Entry::Do("Ducks other sounds".into(), "", pumps, Act::Pumps(id)),
            Entry::Do("Clear its notes here".into(), "", false, Act::ClearChannel(id)),
            Entry::Do("Remove".into(), "", false, Act::DropChannel(id)),
        ], cx);
    }

    fn pattern_menu(&mut self, id: u32, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.open_menu(at, vec![
            Entry::Do("Rename".into(), "", false, Act::RenamePattern(id)),
            Entry::Do("Duplicate".into(), "", false, Act::CopyPattern(id)),
            Entry::Line,
            Self::colors(|i| Act::PaintPattern(id, i)),
            Entry::Line,
            Entry::Do("Remove".into(), "", false, Act::DropPattern(id)),
        ], cx);
    }

    fn menu_layer(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let menu = self.menu.as_ref()?;
        let mut tall = 12f32;
        let rows: Vec<AnyElement> = menu.entries.iter().enumerate().map(|(i, entry)| match entry {
            Entry::Line => {
                tall += 9.;
                div().h(px(1.)).my(px(4.)).mx(px(8.)).bg(rgb(ui().field)).into_any_element()
            }
            Entry::Title(words) => {
                tall += 24.;
                div().h(px(24.)).px(px(10.)).pt(px(5.)).text_size(px(11.5)).text_color(rgb(ui().muted)).child(*words).into_any_element()
            }
            Entry::Colors(all) => {
                tall += 60.;
                div().flex().flex_wrap().gap(px(6.)).px(px(10.)).py(px(6.)).children(all.iter().map(|(color, act)| {
                    let act = act.clone();
                    div().id(("color", *color as usize)).size(px(20.)).rounded_full().cursor_pointer().bg(rgb(themes::dye(*color))).hover(|s| s.opacity(0.75))
                        .on_click(cx.listener(move |this, _, window, cx| this.act(act.clone(), window, cx)))
                })).into_any_element()
            }
            Entry::Look(theme, on) => {
                tall += 34.;
                let (c, name) = (theme.colors, theme.name.as_str());
                let dots = div().flex().flex_none().items_center().gap(px(3.)).p(px(4.)).rounded(px(6.)).bg(rgb(c.desk))
                    .children([c.paper, c.tint, c.accent].map(|color| div().size(px(10.)).rounded(px(3.)).bg(rgb(color))));
                row(i, *on).child(div().flex_1().child(name)).when(*on, |d| d.child(tick())).child(dots)
                    .on_click(cx.listener(move |this, _, window, cx| this.act(Act::Theme(Some(name)), window, cx))).into_any_element()
            }
            Entry::Do(words, keys, on, act) => {
                tall += 34.;
                let act = act.clone();
                row(i, *on)
                    .child(div().flex_1().min_w_0().truncate().child(words.clone()))
                    .child(div().text_size(px(11.5)).text_color(rgb(ui().muted)).child(*keys))
                    .when(*on, |d| d.child(tick()))
                    .on_click(cx.listener(move |this, _, window, cx| this.act(act.clone(), window, cx)))
                    .into_any_element()
            }
        }).collect();
        let view = window.viewport_size();
        let (x, y): (f32, f32) = (menu.at.x.into(), menu.at.y.into());
        let (wide, high): (f32, f32) = (view.width.into(), view.height.into());
        let tall = tall.min(480.);
        Some(
            div()
                .id("menu-back")
                .absolute()
                .inset_0()
                .occlude()
                .on_any_mouse_down(cx.listener(|this, _, _, cx| {
                    this.menu = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("menu")
                        .absolute()
                        .left(px(x.min(wide - 252.).max(8.)))
                        .top(px(y.min(high - tall - 10.).max(8.)))
                        .w(px(244.))
                        .max_h(px(480.))
                        .overflow_y_scroll()
                        .p(px(6.))
                        .rounded(px(12.))
                        .bg(rgb(ui().paper))
                        .border_1()
                        .border_color(rgb(ui().field))
                        .shadow_lg()
                        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                        .children(rows),
                ),
        )
    }

    // What every view shares

    /// The sounds on the left, each as high as a row of steps.
    fn head(&self, at: usize, channel: &Channel, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (id, picked, strip) = (channel.id, channel.id == self.channel && !self.on_master, &channel.strip);
        let color = themes::dye(channel.color);
        let level = self.levels.get(at).copied().unwrap_or(0.).min(1.);
        let quiet = strip.mute;
        let small = |name: &'static str, glyph: &'static str, on: bool, hint: &'static str| {
            button((name, id as usize), icon(glyph, 15., if on { ui().accent } else { ui().muted }), hint).size(px(26.)).when(!on, |d| d.invisible().group_hover("head", |s| s.visible()))
        };
        div()
            .id(("head", id as usize))
            .group("head")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .w(px(HEADS))
            .h(px(44.))
            .pl(px(10.))
            .pr(px(6.))
            .rounded(px(10.))
            .cursor_pointer()
            .map(|d| if picked { d.bg(rgb(ui().tint)) } else { d.hover(|s| s.bg(rgb(ui().slot))) })
            // The color fills up with the sound.
            .child(
                div().relative().flex_none().w(px(5.)).h(px(24.)).rounded_full().overflow_hidden().bg(dim(color, 0.35))
                    .child(div().absolute().bottom_0().w_full().h(relative(level.sqrt())).bg(rgb(color))),
            )
            .child(div().flex_1().min_w_0().when(quiet, |d| d.opacity(0.45)).font_weight(if picked { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }).child(self.name(Named::Channel(id), &channel.name)))
            .child(small("mute", if quiet { "mute" } else { "loud" }, quiet, "Mute").on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.edit(cx, |p| p.channel_mut(id).into_iter().for_each(|c| c.strip.mute = !c.strip.mute));
            })))
            .child(small("solo", "solo", strip.solo, "Hear only this").on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.edit(cx, |p| p.channel_mut(id).into_iter().for_each(|c| c.strip.solo = !c.strip.solo));
            })))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.pick_channel(id, cx);
                if event.click_count() == 2 {
                    this.rename(Named::Channel(id), window, cx);
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| this.channel_menu(id, event.position, cx)))
    }

    fn add_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("add-sound")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .w(px(HEADS))
            .h(px(40.))
            .px(px(10.))
            .rounded(px(10.))
            .cursor_pointer()
            .text_color(rgb(ui().muted))
            .hover(|s| s.bg(rgb(ui().slot)).text_color(rgb(ui().ink)))
            .child(icon("plus", 18., ui().accent))
            .child("Add a sound")
            .on_click(cx.listener(|this, _, window, cx| this.open_library(None, window, cx)))
    }

    /// Which pattern is shown, and how long it is.
    fn pattern_picker(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let pattern = self.pattern();
        let (id, bars) = (pattern.id, pattern.bars);
        let length = |id: &'static str, glyph, hint: &'static str, to: u32| {
            button(id, icon(glyph, 16., ui().muted), hint).size(px(26.)).on_click(cx.listener(move |this, _, _, cx| {
                let pattern = this.pattern;
                this.edit(cx, |p| p.pattern_mut(pattern).into_iter().for_each(|p| p.bars = to.clamp(1, 64)));
            }))
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                word("pattern", "")
                    .bg(rgb(ui().slot))
                    .child(div().size(px(9.)).rounded_full().bg(rgb(themes::dye(pattern.color))))
                    .child(div().max_w(px(150.)).truncate().font_weight(FontWeight::SEMIBOLD).child(pattern.name.clone()))
                    .child(icon("chevron-down", 13., ui().muted))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        let mut all: Vec<Entry> = this.project.patterns.iter().map(|p| Entry::Do(p.name.clone().into(), "", p.id == id, Act::PickPattern(p.id))).collect();
                        all.extend([
                            Entry::Line,
                            Entry::Do("New pattern".into(), "", false, Act::NewPattern),
                            Entry::Do("Duplicate this one".into(), "", false, Act::CopyPattern(id)),
                        ]);
                        this.open_menu(event.position() + point(px(-20.), px(18.)), all, cx);
                    })),
            )
            .child(length("shorter", "minus", "One bar less", bars - 1))
            .child(div().text_size(px(13.)).text_color(rgb(ui().muted)).child(if bars == 1 { "1 bar".to_string() } else { format!("{bars} bars") }))
            .child(length("longer", "plus", "One bar more", bars + 1))
    }

    fn control(id: &'static str, glyph: &'static str, area: WindowControlArea) -> impl IntoElement {
        div().id(id).flex().flex_none().items_center().justify_center().w(px(46.)).h_full().window_control_area(area).hover(|s| s.bg(rgb(ui().field))).child(icon(glyph, 15., ui().ink))
    }

    fn top(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let playing = self.studio.meters.playing();
        let place = self.studio.meters.place() as u32;
        let time = format!("{}.{}.{}", place / BAR + 1, place % BAR / PPQ + 1, place % PPQ / STEP + 1);
        let on = |yes: bool| if yes { ui().accent } else { ui().muted };
        let title = div()
            .id("project")
            .flex()
            .items_center()
            .min_w_0()
            .gap(px(12.))
            .h(px(36.))
            .px(px(10.))
            .rounded(px(9.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(ui().field)))
            .child(mark(26.))
            .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(self.project.name.clone()))
            .when(self.dirty, |d| d.child(div().flex_none().size(px(6.)).rounded_full().bg(rgb(ui().accent))))
            .child(icon("chevron-down", 13., ui().muted))
            .on_click(cx.listener(|this, _, _, cx| this.file_menu(point(px(12.), px(TOP - 4.)), cx)));
        let play = div()
            .id("play")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(38.))
            .rounded_full()
            .cursor_pointer()
            .bg(rgb(ui().accent))
            .hover(|s| s.opacity(0.88))
            .child(icon(if playing { "stop" } else { "play" }, 17., ui().paper))
            .tooltip(tip(if playing { "Stop (Space)" } else { "Play (Space)" }))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx)));
        let tempo = div()
            .id("tempo")
            .flex()
            .flex_none()
            .items_baseline()
            .gap(px(4.))
            .px(px(8.))
            .cursor(CursorStyle::ResizeUpDown)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(format!("{:.0}", self.project.bpm)))
            .child(div().text_size(px(12.)).text_color(rgb(ui().muted)).child("BPM"))
            .tooltip(tip("Tempo. Drag up or down, or scroll."))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.remember();
                this.drag = Some(Drag::Tempo { from: event.position.y, bpm: this.project.bpm });
                cx.notify();
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let up: f32 = event.delta.pixel_delta(px(20.)).y.into();
                let bpm = (this.project.bpm + up.signum()).clamp(40., 240.);
                if up != 0. && bpm != this.project.bpm {
                    this.edit(cx, |p| p.bpm = bpm);
                }
            }));
        let view = cx.entity();
        let transport = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .child(switch("whole", &["Pattern", "Song"], self.whole_song as usize, move |i, _, cx| view.update(cx, |this, cx| this.play_whole(i == 1, cx))))
            .child(div().w(px(6.)))
            .child(play)
            .child(
                button("record", icon("record", 17., if self.recording { ui().red } else { ui().muted }), "Record what you play on the keyboard").on_click(cx.listener(|this, _, _, cx| {
                    this.recording = !this.recording;
                    if this.recording {
                        this.play_whole(false, cx);
                        if !this.studio.meters.playing() {
                            this.toggle_play(cx);
                        }
                    }
                    cx.notify();
                })),
            )
            .child(button("click", icon("metronome", 18., on(self.click)), "Metronome").on_click(cx.listener(|this, _, _, cx| {
                this.click = !this.click;
                this.studio.send(Msg::Click(this.click));
                cx.notify();
            })))
            .child(div().w(px(64.)).text_center().text_color(rgb(ui().muted)).child(time))
            .child(tempo);
        let export = match &self.export {
            Some(done) => word("export", format!("Exporting {}%", done.load(Relaxed))).text_color(rgb(ui().muted)),
            None => word("export", "Export").child(icon("export", 15., ui().muted)).tooltip(tip("Write the song as a WAV file (Ctrl E)")).on_click(cx.listener(|this, _, window, cx| this.export(&Export, window, cx))),
        };
        let look = if self.settings.theme().is_none() { "system" } else if ui().dark { "moon" } else { "sun" };
        let drag = || div().flex_1().h_full().window_control_area(WindowControlArea::Drag);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(TOP))
            .child(
                div().flex().flex_1().min_w_0().h_full().items_center().pl(px(10.)).gap(px(2.)).child(title)
                    .child(button("undo", icon("undo", 17., if self.past.is_empty() { ui().faint } else { ui().muted }), "Undo (Ctrl Z)").on_click(cx.listener(|this, _, window, cx| this.step_back(&Undo, window, cx))))
                    .child(button("redo", icon("redo", 17., if self.future.is_empty() { ui().faint } else { ui().muted }), "Redo (Ctrl Y)").on_click(cx.listener(|this, _, window, cx| this.step_forward(&Redo, window, cx))))
                    .child(drag()),
            )
            .child(transport)
            .child(
                div().flex().flex_1().min_w_0().h_full().items_center().child(drag()).child(export)
                    .child(button("look", icon(look, 17., ui().muted), "Theme").mr(px(8.)).on_click(cx.listener(|this, event: &ClickEvent, _, cx| this.theme_menu(event.position() + point(px(-200.), px(22.)), cx))))
                    .child(Self::control("min", "win-min", WindowControlArea::Min))
                    .child(Self::control("max", "win-max", WindowControlArea::Max))
                    .child(Self::control("quit", "win-close", WindowControlArea::Close)),
            )
    }

    /// The four views, and what belongs to the one that is open.
    fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity();
        const VIEWS: [View; 4] = [View::Beat, View::Notes, View::Song, View::Mix];
        let at = VIEWS.iter().position(|v| *v == self.view).unwrap_or(0);
        let tools = match self.view {
            View::Beat => self.beat_tools(cx).into_any_element(),
            View::Notes => self.roll_tools(cx).into_any_element(),
            View::Song => self.lane_tools(cx).into_any_element(),
            View::Mix => div().into_any_element(),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(16.))
            .h(px(56.))
            .px(px(14.))
            .child(switch("view", &["Beat", "Notes", "Song", "Mix"], at, move |i, _, cx| view.update(cx, |this, cx| this.show(VIEWS[i], cx))))
            .child(tools)
            .child(div().flex_1())
            .when(self.view != View::Song, |d| {
                d.child(button("panel", icon("knobs", 18., if self.panel { ui().accent } else { ui().muted }), "Knobs (Ctrl B)").on_click(cx.listener(|this, _, _, cx| {
                    this.panel = !this.panel;
                    cx.notify();
                })))
            })
    }

    /// Reads the meters and asks for the next picture while something moves.
    fn listen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.studio.is_lost() {
            self.studio.reopen();
            self.studio.update(&self.project);
        }
        self.levels.resize(self.project.channels.len(), 0.);
        for (at, level) in self.levels.iter_mut().enumerate() {
            *level = self.studio.meters.channel(at).max(*level * 0.88);
        }
        let now = self.studio.meters.master();
        self.master = [0, 1].map(|c| now[c].max(self.master[c] * 0.88));
        if self.studio.meters.playing() || self.awake > Instant::now() || self.export.is_some() {
            window.request_animation_frame();
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
    }
}

fn tick() -> Svg {
    icon("check", 15., ui().accent)
}

fn row(id: usize, on: bool) -> Stateful<Div> {
    div()
        .id(("entry", id))
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(34.))
        .px(px(10.))
        .rounded(px(8.))
        .cursor_pointer()
        .text_size(px(13.5))
        .hover(|s| s.bg(rgb(ui().field)))
        .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
}

/// What happens once the work is safe.
enum After {
    Quit,
    New,
    Demo,
    Open(Option<PathBuf>),
}

/// Unsaved work is kept here until it is saved or given up.
fn aside() -> Option<PathBuf> {
    settings::dir().map(|d| d.join("unsaved.euterpe"))
}

fn forget_aside() {
    if let Some(path) = aside() {
        let _ = std::fs::remove_file(path);
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

fn music_dir() -> PathBuf {
    let home = PathBuf::from(std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).unwrap_or_default());
    let music = home.join("Music");
    if music.is_dir() { music } else { home }
}

impl Render for Euterpe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.listen(window, cx);
        let body = match self.view {
            View::Beat => self.beat(cx).into_any_element(),
            View::Notes => self.notes(cx).into_any_element(),
            View::Song => self.song(cx).into_any_element(),
            View::Mix => self.mix(cx).into_any_element(),
        };
        let panel = (self.panel && self.view != View::Song).then(|| self.sound_panel(cx).into_any_element());
        let trouble = self.studio.trouble.clone().map(|t| SharedString::from(format!("No sound: {t}")));
        let said = trouble.or_else(|| self.said.as_ref().filter(|s| s.1.elapsed() < Duration::from_millis(4900)).map(|s| s.0.clone()));
        div()
            .key_context("Euterpe")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &New, window, cx| this.act(Act::New, window, cx)))
            .on_action(cx.listener(|this, _: &Open, window, cx| this.act(Act::Open, window, cx)))
            .on_action(cx.listener(|this, _: &Save, window, cx| this.act(Act::Save, window, cx)))
            .on_action(cx.listener(|this, _: &SaveAs, window, cx| this.act(Act::SaveAs, window, cx)))
            .on_action(cx.listener(Self::export))
            .on_action(cx.listener(Self::step_back))
            .on_action(cx.listener(Self::step_forward))
            .on_action(cx.listener(|this, _: &ShowBeat, _, cx| this.show(View::Beat, cx)))
            .on_action(cx.listener(|this, _: &ShowNotes, _, cx| this.show(View::Notes, cx)))
            .on_action(cx.listener(|this, _: &ShowSong, _, cx| this.show(View::Song, cx)))
            .on_action(cx.listener(|this, _: &ShowMix, _, cx| this.show(View::Mix, cx)))
            .on_action(cx.listener(|this, _: &TogglePanel, _, cx| {
                this.panel = !this.panel;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleLibrary, window, cx| if this.library.open { this.close_library(window, cx) } else { this.open_library(None, window, cx) }))
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy_notes(false, cx)))
            .on_action(cx.listener(|this, _: &Cut, _, cx| this.copy_notes(true, cx)))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste_notes(cx)))
            .on_action(cx.listener(|this, _: &Duplicate, _, cx| this.double_notes(cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| this.pick_all_notes(cx)))
            .on_action(cx.listener(|this, _: &Delete, _, cx| this.delete_notes(cx)))
            .on_action(cx.listener(|this, _: &Sharp, _, cx| this.shift_notes(1, cx)))
            .on_action(cx.listener(|this, _: &Flat, _, cx| this.shift_notes(-1, cx)))
            .on_action(cx.listener(|this, _: &OctaveUp, _, cx| this.shift_notes(12, cx)))
            .on_action(cx.listener(|this, _: &OctaveDown, _, cx| this.shift_notes(-12, cx)))
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .capture_any_mouse_up(cx.listener(|this, _, _, cx| if this.drag.is_some() { this.let_go(cx) }))
            .on_drop::<ExternalPaths>(cx.listener(|this, files, window, cx| this.take_files(files, window, cx)))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(ui().desk))
            .font_family("Inter")
            .text_size(px(14.))
            .text_color(rgb(ui().ink))
            .child(self.top(cx))
            .child(
                div().flex().flex_col().flex_1().min_h_0().px(px(10.)).pb(px(10.)).gap(px(10.))
                    .child(div().flex().flex_col().flex_1().min_h_0().rounded(px(14.)).overflow_hidden().bg(rgb(ui().paper)).child(self.bar(cx)).child(body))
                    .children(panel),
            )
            .children(said.map(|words| {
                div().absolute().bottom(px(24.)).left_0().w_full().flex().justify_center().child(
                    div().px(px(16.)).py(px(9.)).rounded(px(10.)).bg(rgb(ui().ink)).text_color(rgb(ui().paper)).text_size(px(13.)).child(words),
                )
            }))
            .children(self.library_layer(window, cx))
            .children(self.menu_layer(window, cx))
    }
}
