//! The piano roll.

use std::collections::BTreeSet;

use super::*;

const RULER: f32 = 26.;
const PIANO: f32 = 58.;
const LOUD: f32 = 74.;
const HIGH: f32 = 18.;
/// How close to its end a note can be stretched.
const GRIP: f32 = 7.;

const SNAPS: [(&str, u32); 7] = [("1/4", PPQ), ("1/8", PPQ / 2), ("1/16", PPQ / 4), ("1/32", PPQ / 8), ("1/8 triplet", PPQ / 3), ("1/16 triplet", PPQ / 6), ("Free", 1)];
const STAMPS: [(&str, &[usize]); 5] = [("Single notes", &[0]), ("Triads", &[0, 2, 4]), ("Seventh chords", &[0, 2, 4, 6]), ("Fifths", &[0, 4]), ("Octaves", &[0, 7])];

pub struct Roll {
    pub picked: BTreeSet<usize>,
    /// Moves to the notes as soon as the size is known.
    pub center: bool,
    pub snap: u32,
    pub stamp: usize,
    /// The octave that the lower row of the computer keyboard plays.
    pub octave: u8,
    area: Place,
    /// The highest key that is seen, and the first tick.
    top: f32,
    from: f32,
    zoom: f32,
    /// How long new notes are, and how loud.
    len: u32,
    vel: f32,
    frame: Option<(Point<Pixels>, Point<Pixels>)>,
    board: Vec<Note>,
}

impl Default for Roll {
    fn default() -> Self {
        Self {
            picked: BTreeSet::new(), center: true, snap: STEP, stamp: 0, octave: 5, area: Place::default(), top: 84., from: 0., zoom: 1., len: PPQ / 2, vel: 0.8, frame: None, board: Vec::new(),
        }
    }
}

/// What a drag in the piano roll does.
#[derive(Clone)]
pub enum Pull {
    Draw { new: Vec<usize>, from: u32 },
    Move { tick: f32, key: i32, old: Vec<(usize, Note)> },
    Size { tick: f32, old: Vec<(usize, Note)> },
    Frame { kept: BTreeSet<usize> },
    Erase,
    Loud,
    Seek,
    Piano { key: u8 },
}

/// How ticks and keys lie on the screen.
#[derive(Clone, Copy)]
struct Grid {
    left: f32,
    top: f32,
    wide: f32,
    high: f32,
    from: f32,
    high_key: f32,
    /// Pixels for a tick.
    scale: f32,
}

impl Grid {
    fn x(&self, tick: f32) -> f32 {
        self.left + (tick - self.from) * self.scale
    }

    fn y(&self, key: f32) -> f32 {
        self.top + (self.high_key - key) * HIGH
    }

    fn tick(&self, x: Pixels) -> f32 {
        (f32::from(x) - self.left) / self.scale + self.from
    }

    fn key(&self, y: Pixels) -> i32 {
        (self.high_key - (f32::from(y) - self.top) / HIGH).ceil() as i32
    }
}

/// The keys of a chord that starts at `key` and stays in the scale.
fn chord(project: &Project, key: u8, stamp: usize) -> Vec<u8> {
    let steps = STAMPS[stamp.min(STAMPS.len() - 1)].1;
    if steps == [0, 7] {
        return [key, key + 12].into_iter().filter(|k| *k < 128).collect();
    }
    // Without a scale it is a major one that starts right here.
    let fits = |k: u8| if project.scale == 0 { SCALES[1].1.contains(&((k - key) % 12)) } else { project.in_scale(k) || k == key };
    let ladder: Vec<u8> = (key..=127).filter(|k| fits(*k)).collect();
    steps.iter().filter_map(|s| ladder.get(*s).copied()).collect()
}

impl Euterpe {
    fn grid(&self) -> Grid {
        let area = self.roll.area.get();
        let (x, y, w, h): (f32, f32, f32, f32) = (area.origin.x.into(), area.origin.y.into(), area.size.width.into(), area.size.height.into());
        let wide = (w - PIANO).max(1.);
        Grid {
            left: x + PIANO, top: y + RULER, wide, high: (h - RULER - LOUD).max(1.), from: self.roll.from, high_key: self.roll.top, scale: wide / self.pattern().len() as f32 * self.roll.zoom,
        }
    }

    /// Keeps the view on the keys and the bars that exist.
    fn fit_roll(&mut self) {
        let grid = self.grid();
        if self.roll.center && grid.high > 50. {
            let keys: Vec<f32> = self.pattern().of(self.channel).iter().map(|n| n.key as f32).collect();
            let middle = if keys.is_empty() { self.project.channel(self.channel).map_or(64., |c| preset(&c.name).key as f32) } else { (keys.iter().fold(127f32, |a, b| a.min(*b)) + keys.iter().fold(0f32, |a, b| a.max(*b))) / 2. };
            self.roll.top = (middle + grid.high / HIGH / 2.).round();
            (self.roll.center, self.roll.from) = (false, 0.);
        }
        let seen = grid.high / HIGH;
        self.roll.top = self.roll.top.clamp(seen.min(127.), 127.);
        let len = self.pattern().len() as f32;
        self.roll.from = self.roll.from.clamp(0., (len - len / self.roll.zoom).max(0.));
    }

    pub(super) fn roll_tools(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let snap = SNAPS.iter().find(|s| s.1 == self.roll.snap).map_or("Free", |s| s.0);
        let scale = if self.project.scale == 0 { "All keys".to_string() } else { format!("{} {}", KEYS[self.project.key as usize % 12], SCALES[self.project.scale].0.to_lowercase()) };
        let pick = |id: &'static str, words: String, hint: &'static str| word(id, words).text_color(rgb(ui().muted)).tooltip(tip(hint)).child(icon("chevron-down", 13., ui().muted));
        let below = |event: &ClickEvent| event.position() + point(px(-20.), px(18.));
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(self.pattern_picker(cx))
            .child(div().w(px(8.)))
            .child(pick("snap", snap.into(), "The grid that notes stick to. Hold Alt to move freely.").on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                let all = SNAPS.iter().map(|(name, snap)| Entry::Do((*name).into(), "", *snap == this.roll.snap, Act::Snap(*snap))).collect();
                this.open_menu(below(event), all, cx);
            })))
            .child(pick("stamp", STAMPS[self.roll.stamp].0.into(), "What one click writes").on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                let all = STAMPS.iter().enumerate().map(|(i, s)| Entry::Do(s.0.into(), "", i == this.roll.stamp, Act::Stamp(i))).collect();
                this.open_menu(below(event), all, cx);
            })))
            .child(pick("scale", scale, "Keys outside of the scale are shaded").on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                let mut all: Vec<Entry> = SCALES.iter().enumerate().map(|(i, s)| Entry::Do(s.0.into(), "", i == this.project.scale, Act::Scale(i))).collect();
                if this.project.scale > 0 {
                    all.extend([Entry::Line, Entry::Title("Starts on")]);
                    all.extend(KEYS.iter().enumerate().map(|(i, k)| Entry::Do((*k).into(), "", i == this.project.key as usize, Act::Key(i as u8))));
                }
                this.open_menu(below(event), all, cx);
            })))
    }

    pub(super) fn notes(&mut self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.fit_roll();
        let heads: Vec<AnyElement> = self.project.channels.iter().enumerate().map(|(i, c)| self.head(i, c, cx).into_any_element()).collect();
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .px(px(14.))
            .pb(px(12.))
            .gap(px(12.))
            .child(div().id("heads").flex().flex_col().flex_none().gap(px(4.)).overflow_y_scroll().children(heads).child(self.add_button(cx)))
            .child(
                div()
                    .id("roll")
                    .flex_1()
                    .min_w_0()
                    .rounded(px(10.))
                    .overflow_hidden()
                    .bg(rgb(ui().slot))
                    .child(self.sheet())
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::roll_down))
                    .on_mouse_down(MouseButton::Right, cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        this.focus.focus(window, cx);
                        this.remember();
                        this.erase_at(event.position, cx);
                        this.drag = Some(Drag::Roll(Pull::Erase));
                    }))
                    .on_scroll(cx.listener(Self::roll_wheel)),
            )
    }

    /// Draws everything at once, thousands of elements would be slow.
    fn sheet(&self) -> impl IntoElement + use<> {
        let area = self.roll.area.clone();
        let (grid, pattern, project) = (self.grid(), self.pattern().clone(), self.project.clone());
        let (channel, picked, frame, snap) = (self.channel, self.roll.picked.clone(), self.roll.frame, self.roll.snap);
        let color = project.channel(channel).map_or(ui().accent, |c| themes::dye(c.color));
        let here = (self.studio.meters.playing() && !self.whole_song).then(|| self.studio.meters.place());
        let down: Vec<u8> = self.held.iter().filter(|h| h.2 == channel).map(|h| h.1).chain(match &self.drag {
            Some(Drag::Roll(Pull::Piano { key })) => Some(*key),
            _ => None,
        }).collect();
        canvas(
            move |bounds, _, _| area.set(bounds),
            move |bounds, (), window, cx| {
                let c = ui();
                let g = grid;
                let bottom = g.top + g.high;
                let (left, right) = (g.left, g.left + g.wide);
                let inside = |x: f32, y: f32, w: f32, h: f32| Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
                // Rows
                window.with_content_mask(Some(clip(inside(f32::from(bounds.left()), g.top, g.wide + PIANO, g.high))), |window| {
                    let seen = (g.high / HIGH) as i32 + 2;
                    for i in 0..seen {
                        let key = g.high_key as i32 - i;
                        if !(0..128).contains(&key) {
                            continue;
                        }
                        let (y, name) = (g.y(key as f32), key as u8);
                        let black = [1, 3, 6, 8, 10].contains(&(key % 12));
                        // With a scale the shading shows the scale, without one the black keys.
                        let fits = if project.scale == 0 { !black } else { project.in_scale(name) };
                        window.paint_quad(block(left, y, g.wide, HIGH - 1., rgb(if fits { c.paper } else { c.slot }), 0.));
                        let root = key % 12 == if project.scale == 0 { 0 } else { project.key as i32 };
                        let face = if down.contains(&name) { color } else if black { if c.dark { c.desk } else { c.ink } } else if c.dark { c.muted } else { c.paper };
                        let wide = if black { PIANO * 0.66 } else { PIANO - 4. };
                        window.paint_quad(block(left - PIANO, y, wide, HIGH - 1., rgb(face), 3.));
                        if root {
                            let on = if down.contains(&name) { c.paper } else if c.dark && !black { c.desk } else if black { if c.dark { c.ink } else { c.paper } } else { c.muted };
                            text(window, cx, key_name(name), point(px(left - PIANO + if black { 6. } else { 28. }), px(y + 1.5)), 10.5, rgb(on), true);
                        }
                    }
                });
                window.with_content_mask(Some(clip(inside(left, g.top - RULER, g.wide, g.high + RULER + LOUD))), |window| {
                    // Lines, only as fine as they can still be told apart.
                    let mut step = snap.max(STEP / 2);
                    while step as f32 * g.scale < 9. {
                        step *= 2;
                    }
                    let mut tick = (g.from as u32 / step) * step;
                    while g.x(tick as f32) < right && tick <= pattern.len() {
                        let (x, bar, beat) = (g.x(tick as f32), tick % BAR == 0, tick % PPQ == 0);
                        let shade = if bar { rgb(c.faint) } else if beat { dim(c.faint, 0.55) } else { dim(c.faint, 0.22) };
                        window.paint_quad(block(x, g.top, 1., g.high + LOUD, shade, 0.));
                        if bar || (beat && PPQ as f32 * g.scale > 46.) {
                            let words = if bar { format!("{}", tick / BAR + 1) } else { format!("{}.{}", tick / BAR + 1, tick % BAR / PPQ + 1) };
                            text(window, cx, words, point(px(x + 5.), px(g.top - RULER + 6.)), 11., rgb(if bar { c.ink } else { c.muted }), bar);
                        }
                        tick += step;
                    }
                });
                window.with_content_mask(Some(clip(inside(left, g.top, g.wide, g.high))), |window| {
                    // What the other instruments play, to write around it.
                    for (id, notes) in pattern.notes.iter().filter(|(id, _)| **id != channel) {
                        let Some(other) = project.channel(*id).filter(|c| !c.sound.is_drum()) else { continue };
                        for n in notes {
                            window.paint_quad(block(g.x(n.at as f32), g.y(n.key as f32) + 4., n.len as f32 * g.scale - 1., HIGH - 9., dim(themes::dye(other.color), 0.25), 3.));
                        }
                    }
                    for (i, n) in pattern.of(channel).iter().enumerate() {
                        let (x, y, wide) = (g.x(n.at as f32), g.y(n.key as f32), (n.len as f32 * g.scale - 1.).max(4.));
                        let sounds = here.is_some_and(|t| t >= n.at as f32 && t < (n.at + n.len) as f32);
                        let face = between(c.paper, color, 0.45 + n.vel * 0.55);
                        let face = if sounds { between(face, if c.dark { 0xFFFFFF } else { 0 }, 0.22) } else { face };
                        if picked.contains(&i) {
                            window.paint_quad(block(x - 2., y - 2., wide + 4., HIGH + 3., rgb(c.ink), 6.));
                        }
                        window.paint_quad(block(x, y, wide, HIGH - 1., rgb(face), 4.));
                        if wide > 34. {
                            text(window, cx, key_name(n.key), point(px(x + 6.), px(y + 1.5)), 10.5, rgb(c.paper), true);
                        }
                    }
                    if let Some((a, b)) = frame {
                        let area = Bounds::from_corners(point(a.x.min(b.x), a.y.min(b.y)), point(a.x.max(b.x), a.y.max(b.y)));
                        window.paint_quad(quad(area, px(4.), dim(c.accent, 0.14), px(1.), rgb(c.accent), BorderStyle::Solid));
                    }
                });
                // How loud each note is
                window.paint_quad(block(left - PIANO, bottom, g.wide + PIANO, LOUD, rgb(c.slot), 0.));
                window.paint_quad(block(left - PIANO, bottom, g.wide + PIANO, 1., rgb(c.field), 0.));
                text(window, cx, "Volume", point(px(left - PIANO + 8.), px(bottom + 8.)), 11., rgb(c.muted), false);
                window.with_content_mask(Some(clip(inside(left, bottom, g.wide, LOUD))), |window| {
                    for (i, n) in pattern.of(channel).iter().enumerate() {
                        let (x, high) = (g.x(n.at as f32), n.vel * (LOUD - 16.));
                        let face = if picked.contains(&i) { c.ink } else { color };
                        window.paint_quad(block(x, bottom + LOUD - 6. - high, 3., high, rgb(face), 1.5));
                        window.paint_quad(block(x - 2., bottom + LOUD - 9. - high, 7., 7., rgb(face), 3.5));
                    }
                });
                if let Some(t) = here {
                    let x = g.x(t);
                    if x >= left && x <= right {
                        window.paint_quad(block(x, g.top - RULER, 2., g.high + RULER + LOUD, rgb(c.accent), 0.));
                    }
                }
            },
        )
        .size_full()
    }

    /// The note under the mouse, and whether it is held at its end. The last one is on top.
    fn note_at(&self, at: Point<Pixels>) -> Option<(usize, bool)> {
        let g = self.grid();
        let (tick, key) = (g.tick(at.x), g.key(at.y));
        let notes = self.pattern().of(self.channel);
        let i = notes.iter().rposition(|n| n.key as i32 == key && tick >= n.at as f32 && tick < n.at as f32 + (n.len as f32).max(4. / g.scale))?;
        let end = g.x((notes[i].at + notes[i].len) as f32);
        let grip = GRIP.min(notes[i].len as f32 * g.scale / 3.);
        Some((i, end - f32::from(at.x) < grip))
    }

    /// Lets a key be heard for a moment.
    fn peek(&mut self, key: u8, cx: &mut Context<Self>) {
        if self.studio.meters.playing() {
            return;
        }
        let channel = self.channel;
        self.press(channel, key, self.roll.vel, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(220)).await;
            this.update(cx, |this, _| this.studio.send(Msg::Lift { channel, key })).ok();
        })
        .detach();
    }

    fn roll_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        if self.project.channel(self.channel).is_none() {
            return;
        }
        let (g, at) = (self.grid(), event.position);
        let (x, y): (f32, f32) = (at.x.into(), at.y.into());
        let tick = g.tick(at.x).max(0.);
        cx.notify();
        if y < g.top {
            self.play_whole(false, cx);
            self.seek(self.stick(tick, event.modifiers.alt), cx);
            self.drag = Some(Drag::Roll(Pull::Seek));
            return;
        }
        if y > g.top + g.high {
            self.remember();
            self.drag = Some(Drag::Roll(Pull::Loud));
            return self.set_loud(at, cx);
        }
        let Ok(key) = u8::try_from(g.key(at.y)) else { return };
        if key > 127 {
            return;
        }
        if x < g.left {
            self.press(self.channel, key, 0.8, cx);
            self.drag = Some(Drag::Roll(Pull::Piano { key }));
            return;
        }
        if event.modifiers.control {
            let kept = if event.modifiers.shift { self.roll.picked.clone() } else { BTreeSet::new() };
            self.roll.frame = Some((at, at));
            self.roll.picked = kept.clone();
            self.drag = Some(Drag::Roll(Pull::Frame { kept }));
            return;
        }
        self.remember();
        if let Some((i, end)) = self.note_at(at) {
            if !self.roll.picked.contains(&i) {
                if !event.modifiers.shift {
                    self.roll.picked.clear();
                }
                self.roll.picked.insert(i);
            }
            let notes = self.pattern().of(self.channel).to_vec();
            (self.roll.len, self.roll.vel) = (notes[i].len, notes[i].vel);
            let old = self.roll.picked.iter().filter_map(|i| Some((*i, *notes.get(*i)?))).collect();
            self.drag = Some(Drag::Roll(if end { Pull::Size { tick, old } } else { Pull::Move { tick, key: key as i32, old } }));
            return self.peek(key, cx);
        }
        let len = self.pattern().len();
        let snap = if event.modifiers.alt { 1 } else { self.roll.snap };
        let from = tick as u32 / snap * snap;
        if from >= len {
            return;
        }
        let keys = chord(&self.project, key, self.roll.stamp);
        let (long, vel) = (self.roll.len.min(len - from), self.roll.vel);
        let Some(notes) = self.notes_mut() else { return };
        notes.retain(|n| n.at != from || !keys.contains(&n.key));
        let first = notes.len();
        notes.extend(keys.iter().map(|key| Note { at: from, len: long, key: *key, vel }));
        let new: Vec<usize> = (first..notes.len()).collect();
        self.roll.picked.clear();
        self.changed(cx);
        keys.into_iter().for_each(|key| self.peek(key, cx));
        self.drag = Some(Drag::Roll(Pull::Draw { new, from }));
    }

    /// A tick on the grid.
    fn stick(&self, tick: f32, free: bool) -> u32 {
        let snap = if free { 1. } else { self.roll.snap as f32 };
        ((tick / snap).round() * snap).clamp(0., self.pattern().len() as f32 - 1.) as u32
    }

    pub(super) fn pull_roll(&mut self, pull: Pull, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let (g, at, len) = (self.grid(), event.position, self.pattern().len());
        let (tick, key) = (g.tick(at.x), g.key(at.y));
        let snap = if event.modifiers.alt { 1 } else { self.roll.snap };
        let steps = |ticks: f32| (ticks / snap as f32).round() as i64 * snap as i64;
        match pull {
            Pull::Draw { new, from } => {
                let to = ((tick / snap as f32).ceil() as u32 * snap).clamp(from + snap.min(len - from), len);
                // The usual length stays until the mouse really goes somewhere.
                if tick < (from + self.roll.len) as f32 && (tick as u32) < from + snap && self.roll.frame.is_none() {
                    return;
                }
                self.roll.len = to - from;
                if let Some(notes) = self.notes_mut() {
                    new.iter().for_each(|i| notes[*i].len = to - from);
                }
                self.changed(cx);
            }
            Pull::Move { tick: start, key: first, old } => {
                let low = old.iter().map(|o| o.1.at as i64).min().unwrap_or(0);
                let high = old.iter().map(|o| o.1.at as i64).max().unwrap_or(0);
                let by = steps(tick - start).clamp(-low, (len as i64 - 1 - high).max(0));
                let up = (key - first).clamp(-old.iter().map(|o| o.1.key as i32).min().unwrap_or(0), 127 - old.iter().map(|o| o.1.key as i32).max().unwrap_or(127));
                let mut heard = None;
                if let Some(notes) = self.notes_mut() {
                    for (i, old) in &old {
                        let new = Note { at: (old.at as i64 + by) as u32, key: (old.key as i32 + up) as u8, ..*old };
                        if notes[*i].key != new.key {
                            heard = Some(new.key);
                        }
                        notes[*i] = new;
                    }
                }
                if let Some(key) = heard {
                    self.peek(key, cx);
                }
                self.changed(cx);
            }
            Pull::Size { tick: start, old } => {
                let by = steps(tick - start);
                let mut last = self.roll.len;
                if let Some(notes) = self.notes_mut() {
                    for (i, old) in &old {
                        last = (old.len as i64 + by).clamp(snap.min(old.len) as i64, (len - old.at) as i64) as u32;
                        notes[*i].len = last;
                    }
                }
                self.roll.len = last;
                self.changed(cx);
            }
            Pull::Frame { kept } => {
                let Some((from, _)) = self.roll.frame else { return };
                self.roll.frame = Some((from, at));
                let (a, b) = (g.tick(from.x.min(at.x)), g.tick(from.x.max(at.x)));
                let (low, high) = (g.key(from.y.max(at.y)), g.key(from.y.min(at.y)));
                let hit = |n: &Note| (n.at as f32) < b && (n.at + n.len) as f32 > a && (low..=high).contains(&(n.key as i32));
                let new: BTreeSet<usize> = self.pattern().of(self.channel).iter().enumerate().filter(|(_, n)| hit(n)).map(|(i, _)| i).collect();
                self.roll.picked = &kept | &new;
                cx.notify();
            }
            Pull::Erase => self.erase_at(at, cx),
            Pull::Loud => self.set_loud(at, cx),
            Pull::Seek => self.seek(self.stick(tick, event.modifiers.alt), cx),
            Pull::Piano { key: old } => {
                if let Ok(key) = u8::try_from(key)
                    && key != old
                    && key < 128
                {
                    let channel = self.channel;
                    self.studio.send(Msg::Lift { channel, key: old });
                    self.press(channel, key, 0.8, cx);
                    self.drag = Some(Drag::Roll(Pull::Piano { key }));
                }
            }
        }
    }

    pub(super) fn end_roll(&mut self, pull: Pull, _: &mut Context<Self>) {
        self.roll.frame = None;
        if let Pull::Piano { key } = pull {
            let channel = self.channel;
            self.studio.send(Msg::Lift { channel, key });
        }
    }

    fn erase_at(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some((i, _)) = self.note_at(at)
            && let Some(notes) = self.notes_mut()
        {
            notes.remove(i);
            self.roll.picked.clear();
            self.changed(cx);
        }
    }

    fn set_loud(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let g = self.grid();
        let vel = ((g.top + g.high + LOUD - 6. - f32::from(at.y)) / (LOUD - 16.)).clamp(0.05, 1.);
        let (x, picked) = (f32::from(at.x), self.roll.picked.clone());
        let near = |n: &Note| (g.x(n.at as f32) + 1.5 - x).abs() < 7.;
        let Some(notes) = self.notes_mut() else { return };
        // Among notes that start together, the picked ones go first.
        let some = notes.iter().enumerate().any(|(i, n)| near(n) && picked.contains(&i));
        for (i, note) in notes.iter_mut().enumerate() {
            if near(note) && (!some || picked.contains(&i)) {
                note.vel = vel;
            }
        }
        self.changed(cx);
    }

    fn roll_wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let by = event.delta.pixel_delta(px(HIGH * 1.5));
        let (x, y): (f32, f32) = (by.x.into(), by.y.into());
        let g = self.grid();
        if event.modifiers.control {
            let tick = g.tick(event.position.x);
            let zoom = (self.roll.zoom * (y / 120.).exp()).clamp(1., 32.);
            self.roll.from = tick - (tick - self.roll.from) * self.roll.zoom / zoom;
            self.roll.zoom = zoom;
        } else if event.modifiers.shift {
            self.roll.from -= (x + y) * 1.5 / g.scale;
        } else {
            self.roll.top += y / HIGH;
            self.roll.from -= x / g.scale;
        }
        self.fit_roll();
        cx.notify();
    }

    // What the keyboard does with picked notes

    fn has_picked(&self) -> bool {
        self.view == View::Notes && !self.roll.picked.is_empty()
    }

    pub(super) fn copy_notes(&mut self, cut: bool, cx: &mut Context<Self>) {
        if self.has_picked() {
            let notes = self.pattern().of(self.channel);
            self.roll.board = self.roll.picked.iter().filter_map(|i| notes.get(*i).copied()).collect();
            if cut {
                self.delete_notes(cx);
            }
        }
    }

    /// Adds notes and picks them. Those that would start after the end are left out.
    fn add_notes(&mut self, new: Vec<Note>, cx: &mut Context<Self>) {
        let len = self.pattern().len();
        self.remember();
        let Some(notes) = self.notes_mut() else { return };
        let first = notes.len();
        notes.extend(new.into_iter().filter(|n| n.at < len).map(|n| Note { len: n.len.min(len - n.at), ..n }));
        self.roll.picked = (first..notes.len()).collect();
        self.changed(cx);
    }

    pub(super) fn paste_notes(&mut self, cx: &mut Context<Self>) {
        if self.view != View::Notes || self.roll.board.is_empty() {
            return;
        }
        // At the bar that is seen first, or at the playhead.
        let from = self.roll.board.iter().map(|n| n.at).min().unwrap_or(0) / BAR * BAR;
        let place = if self.studio.meters.playing() { self.roll.from } else { self.studio.meters.place().max(self.roll.from) };
        let to = (place / BAR as f32).round() as u32 * BAR;
        let new = self.roll.board.iter().map(|n| Note { at: n.at - from + to, ..*n }).collect();
        self.add_notes(new, cx);
    }

    /// Repeats the picked notes right after themselves.
    pub(super) fn double_notes(&mut self, cx: &mut Context<Self>) {
        if !self.has_picked() {
            return;
        }
        let notes = self.pattern().of(self.channel);
        let picked: Vec<Note> = self.roll.picked.iter().filter_map(|i| notes.get(*i).copied()).collect();
        let (from, to) = (picked.iter().map(|n| n.at).min().unwrap_or(0), picked.iter().map(|n| n.at + n.len).max().unwrap_or(0));
        let by = (to - from).div_ceil(PPQ) * PPQ;
        self.add_notes(picked.into_iter().map(|n| Note { at: n.at + by, ..n }).collect(), cx);
    }

    pub(super) fn pick_all_notes(&mut self, cx: &mut Context<Self>) {
        if self.view == View::Notes {
            self.roll.picked = (0..self.pattern().of(self.channel).len()).collect();
            cx.notify();
        }
    }

    pub(super) fn delete_notes(&mut self, cx: &mut Context<Self>) {
        if !self.has_picked() {
            return;
        }
        self.remember();
        let picked = std::mem::take(&mut self.roll.picked);
        if let Some(notes) = self.notes_mut() {
            let mut i = 0;
            notes.retain(|_| (!picked.contains(&i), i += 1).0);
        }
        self.changed(cx);
    }

    pub(super) fn shift_notes(&mut self, by: i32, cx: &mut Context<Self>) {
        if !self.has_picked() {
            return;
        }
        let picked = self.roll.picked.clone();
        let notes = self.pattern().of(self.channel);
        if picked.iter().any(|i| !(0..128).contains(&(notes[*i].key as i32 + by))) {
            return;
        }
        self.remember();
        if let Some(notes) = self.notes_mut() {
            picked.iter().for_each(|i| notes[*i].key = (notes[*i].key as i32 + by) as u8);
        }
        self.changed(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{Project, chord};

    #[test]
    fn chords_stay_in_the_scale() {
        let mut p = Project::default();
        assert_eq!(chord(&p, 62, 1), [62, 66, 69]);
        (p.key, p.scale) = (9, 2);
        // In A minor there is a minor chord on D and a major one on F.
        assert_eq!(chord(&p, 62, 1), [62, 65, 69]);
        assert_eq!(chord(&p, 65, 2), [65, 69, 72, 76]);
        assert_eq!(chord(&p, 125, 4), [125]);
    }
}
