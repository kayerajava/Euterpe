//! Plays a project. This part runs on the sound thread: it never waits, and
//! what it no longer needs goes back to the window to be freed there.

use std::f32::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, SyncSender};

use crate::dsp::*;
use crate::model::*;
use crate::voice::{Player, Press, Shelf};

/// Places in time are ticks with this many bits behind the point.
const FINE: u32 = 32;
const BLOCK: usize = 64;
pub const METERS: usize = 128;

/// What the window may read while the sound plays.
pub struct Meters {
    /// In thousandths of a tick.
    place: AtomicI64,
    playing: AtomicBool,
    pub(crate) lost: AtomicBool,
    channels: [AtomicU32; METERS],
    master: [AtomicU32; 2],
}

impl Default for Meters {
    fn default() -> Self {
        Self {
            place: AtomicI64::new(0),
            playing: AtomicBool::new(false),
            lost: AtomicBool::new(false),
            channels: std::array::from_fn(|_| AtomicU32::new(0)),
            master: Default::default(),
        }
    }
}

impl Meters {
    /// Where the music is, in ticks.
    pub fn place(&self) -> f32 {
        self.place.load(Relaxed) as f32 / 1000.
    }

    pub fn playing(&self) -> bool {
        self.playing.load(Relaxed)
    }

    /// The loudest moment of a channel since the last time this was asked.
    pub fn channel(&self, at: usize) -> f32 {
        self.channels.get(at).map_or(0., |m| f32::from_bits(m.swap(0, Relaxed)))
    }

    pub fn master(&self) -> Frame {
        [0, 1].map(|c| f32::from_bits(self.master[c].swap(0, Relaxed)))
    }
}

fn raise(meter: &AtomicU32, peak: f32) {
    // Positive numbers keep their order as bits.
    meter.fetch_max(peak.abs().to_bits(), Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    Pattern(u32),
    Song,
}

pub enum Msg {
    /// The new state, and the instruments that it needs for the first time.
    Project(Arc<Project>, Vec<Box<Rig>>),
    Play(Range),
    /// Changes what plays without stopping it.
    Range(Range),
    Stop,
    Seek(u32),
    /// Bars of the song that repeat.
    Loop(Option<(u32, u32)>),
    Press { channel: u32, key: u8, vel: f32 },
    Lift { channel: u32, key: u8 },
    /// Plays a sound that is not in the project.
    Try(Box<Rig>, Arc<Channel>, u8),
    Click(bool),
}

/// Freed by the window, since that can take a while.
pub enum Waste {
    Project(#[allow(dead_code)] Arc<Project>),
    Rig(#[allow(dead_code)] Box<Rig>),
    Channel(#[allow(dead_code)] Arc<Channel>),
    Rigs(#[allow(dead_code)] Vec<Box<Rig>>),
}

/// The instrument and the effects of one channel.
pub struct Rig {
    id: u32,
    player: Player,
    eq: [Biquad; 3],
    filter: [Svf; 2],
    tuned: Option<Strip>,
    chorus: Vec<Frame>,
    chorus_at: usize,
    turn: f32,
    squeeze: f32,
    level: Frame,
    kept: bool,
}

impl Rig {
    pub fn new(channel: &Channel, rate: f32, shelf: &mut Shelf) -> Self {
        Self {
            id: channel.id,
            player: Player::new(&channel.sound, rate, shelf),
            eq: Default::default(),
            filter: Default::default(),
            tuned: None,
            chorus: vec![[0.; 2]; (rate * 0.05) as usize],
            chorus_at: 0,
            turn: 0.,
            squeeze: 0.,
            level: [0.; 2],
            kept: true,
        }
    }

    /// Runs the strip over the sound of the instrument.
    fn strip(&mut self, s: &Strip, heard: bool, duck: &[f32], rate: f32, buf: &mut [Frame]) {
        if self.tuned.as_ref() != Some(s) {
            self.eq[0].tune(Band::Low, 180., s.low, rate);
            self.eq[1].tune(Band::Mid, 1100., s.mid, rate);
            self.eq[2].tune(Band::High, 5000., s.high, rate);
            let amount = s.filter.abs();
            // To the left it takes the highs away, to the right the lows.
            let hertz = if s.filter < 0. { 18000. * (120f32 / 18000.).powf(amount) } else { 20. * (6000f32 / 20.).powf(amount) };
            self.filter.iter_mut().for_each(|f| f.tune(hertz, 0.25, rate));
            self.tuned = Some(s.clone());
        }
        let angle = (s.pan + 1.) * TAU / 8.;
        let volume = if heard { s.volume * s.volume * 1.25 } else { 0. };
        let goal = [volume * angle.cos() * 1.414, volume * angle.sin() * 1.414];
        let (rise, fall) = (1. - (-1. / (0.004 * rate)).exp(), 1. - (-1. / (0.12 * rate)).exp());
        for (frame, duck) in buf.iter_mut().zip(duck) {
            let mut x = *frame;
            if s.drive > 0. {
                let push = 1. + s.drive * s.drive * 24.;
                let back = 1. / push.powf(0.6);
                x = x.map(|x| x + ((x * push).tanh() * back.max(0.2) * 1.4 - x) * (s.drive * 3.).min(1.));
            }
            for (eq, db) in self.eq.iter_mut().zip([s.low, s.mid, s.high]) {
                if db != 0. {
                    x = eq.run(x);
                }
            }
            if s.filter.abs() > 0.01 {
                for c in 0..2 {
                    let bands = self.filter[c].run(x[c]);
                    x[c] = if s.filter < 0. { bands.low } else { bands.high };
                }
            }
            if s.squash > 0. {
                let peak = x[0].abs().max(x[1].abs());
                self.squeeze += (peak - self.squeeze) * if peak > self.squeeze { rise } else { fall };
                let line = 0.5 - s.squash * 0.42;
                let over = (self.squeeze / line).max(1.);
                let make = 1. + s.squash * 1.6;
                x = x.map(|x| x * over.powf(-0.75) * make);
            }
            if s.chorus > 0. {
                self.turn = (self.turn + 0.7 / rate).fract();
                self.chorus[self.chorus_at] = x;
                let back = |t: f32| (0.012 + 0.005 * (t * TAU).sin()) * rate;
                let (a, b) = (tap(&self.chorus, self.chorus_at, back(self.turn)), tap(&self.chorus, self.chorus_at, back(self.turn + 0.25)));
                self.chorus_at = (self.chorus_at + 1) % self.chorus.len();
                x = [x[0] + a[0] * s.chorus * 0.7, x[1] + b[1] * s.chorus * 0.7];
            }
            for c in 0..2 {
                self.level[c] += (goal[c] - self.level[c]) * 0.004;
                frame[c] = x[c] * self.level[c] * (1. - s.duck * duck);
            }
        }
    }
}

/// The last step: evens out the loudness and never lets it clip.
struct Finish {
    squeeze: f32,
    volume: f32,
    line: [Frame; BLOCK],
    need: [f32; BLOCK],
    low: [f32; BLOCK],
    at: usize,
}

impl Finish {
    fn run(&mut self, mut x: Frame, m: &Master, rate: f32) -> Frame {
        self.volume += (m.volume * m.volume * 1.23 - self.volume) * 0.002;
        let peak = x[0].abs().max(x[1].abs());
        let speed = if peak > self.squeeze { 0.015 } else { 0.18 };
        self.squeeze += (peak - self.squeeze) * (1. / (speed * rate));
        let over = (self.squeeze / 0.35).max(1.);
        let glue = over.powf(-0.6 * m.glue) * (1. + m.glue * 0.5) * self.volume;
        x = x.map(|x| x * glue);
        // The limiter looks a block ahead, so it can turn down in time.
        self.need[self.at] = (0.97 / x[0].abs().max(x[1].abs()).max(1e-6)).min(1.);
        self.low[self.at] = self.need.iter().fold(1., |a: f32, b| a.min(*b));
        let level = self.low.iter().sum::<f32>() / BLOCK as f32;
        let out = std::mem::replace(&mut self.line[self.at], x);
        self.at = (self.at + 1) % BLOCK;
        out.map(|x| (x * level).clamp(-1., 1.))
    }
}

pub struct Engine {
    rate: f32,
    project: Arc<Project>,
    rigs: Vec<Box<Rig>>,
    guest: Option<(Box<Rig>, Arc<Channel>)>,
    range: Range,
    repeat: Option<(u32, u32)>,
    playing: bool,
    /// Stops at the end rather than starting again.
    once: bool,
    place: i64,
    pump: f32,
    pump_goal: f32,
    reverb: Reverb,
    echo: Echo,
    finish: Finish,
    click: bool,
    tick: (f32, f32, f32),
    meters: Arc<Meters>,
    inbox: Option<Receiver<Msg>>,
    waste: Option<SyncSender<Waste>>,
}

impl Engine {
    pub fn new(rate: f32, meters: Arc<Meters>, inbox: Option<Receiver<Msg>>, waste: Option<SyncSender<Waste>>) -> Self {
        Self {
            rate,
            project: Arc::new(Project::default()),
            rigs: Vec::with_capacity(256),
            guest: None,
            range: Range::Song,
            repeat: None,
            playing: false,
            once: false,
            place: 0,
            pump: 0.,
            pump_goal: 0.,
            reverb: Reverb::new(rate),
            echo: Echo::new(rate),
            finish: Finish { squeeze: 0., volume: 0., line: [[0.; 2]; BLOCK], need: [1.; BLOCK], low: [1.; BLOCK], at: 0 },
            click: false,
            tick: (0., 0., 0.),
            meters,
            inbox,
            waste,
        }
    }

    pub fn meters(&self) -> Arc<Meters> {
        self.meters.clone()
    }

    fn toss(&self, waste: Waste) {
        if let Some(bin) = &self.waste {
            let _ = bin.try_send(waste);
        }
    }

    pub fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Project(project, mut fresh) => {
                for rig in fresh.drain(..) {
                    match self.rigs.iter().position(|r| r.id == rig.id) {
                        Some(at) => {
                            let old = std::mem::replace(&mut self.rigs[at], rig);
                            self.toss(Waste::Rig(old));
                        }
                        None => self.rigs.push(rig),
                    }
                }
                self.toss(Waste::Rigs(fresh));
                self.rigs.iter_mut().for_each(|r| r.kept = project.channel(r.id).is_some());
                while let Some(at) = self.rigs.iter().position(|r| !r.kept) {
                    let old = self.rigs.swap_remove(at);
                    self.toss(Waste::Rig(old));
                }
                let old = std::mem::replace(&mut self.project, project);
                self.toss(Waste::Project(old));
            }
            Msg::Play(range) => {
                (self.range, self.playing) = (range, true);
                self.stay_inside();
            }
            Msg::Range(range) => {
                if self.range != range {
                    self.range = range;
                    self.rest();
                    self.stay_inside();
                }
            }
            Msg::Stop => {
                self.playing = false;
                self.rest();
            }
            Msg::Seek(tick) => {
                self.place = (tick as i64) << FINE;
                self.rest();
            }
            Msg::Loop(bars) => {
                self.repeat = bars;
                self.stay_inside();
            }
            Msg::Press { channel, key, vel } => {
                let Some(c) = self.project.channel(channel) else { return };
                if let Some(rig) = self.rigs.iter_mut().find(|r| r.id == channel) {
                    rig.player.on(&c.sound, Press { key, vel, wait: 0, len: None });
                }
            }
            Msg::Lift { channel, key } => {
                if let Some(rig) = self.rigs.iter_mut().find(|r| r.id == channel) {
                    rig.player.off(key);
                }
            }
            Msg::Try(mut rig, channel, key) => {
                let slow = if let Sound::Synth(s) = &channel.sound { s.attack * 1.5 } else { 0. };
                let len = Some((self.rate * slow.max(0.45)) as usize);
                rig.player.on(&channel.sound, Press { key, vel: 0.85, wait: 0, len });
                if let Some((rig, channel)) = self.guest.replace((rig, channel)) {
                    self.toss(Waste::Rig(rig));
                    self.toss(Waste::Channel(channel));
                }
            }
            Msg::Click(on) => self.click = on,
        }
        self.meters.playing.store(self.playing, Relaxed);
        self.tell_place();
    }

    fn rest(&mut self) {
        self.rigs.iter_mut().for_each(|r| r.player.rest());
    }

    fn tell_place(&self) {
        self.meters.place.store(((self.place >> (FINE - 10)) * 1000) >> 10, Relaxed);
    }

    /// The first and the last tick that play.
    fn ends(&self) -> (i64, i64) {
        let bar = |n: u32| (n as i64 * BAR as i64) << FINE;
        match self.range {
            Range::Pattern(id) => (0, (self.project.pattern(id).map_or(BAR, Pattern::len) as i64) << FINE),
            Range::Song => match self.repeat {
                Some((from, to)) if to > from && !self.once => (bar(from), bar(to)),
                _ => (0, bar(self.project.bars().max(1))),
            },
        }
    }

    fn stay_inside(&mut self) {
        let (from, to) = self.ends();
        if self.place < from || self.place >= to {
            self.place = from;
        }
    }

    /// Starts the notes between two places. `step` is how far a sample goes.
    fn sequence(&mut self, from: i64, to: i64, step: i64) {
        let project = self.project.clone();
        let swing = |note: &Note| {
            let late = if (note.at / STEP) % 2 == 1 { project.swing * STEP as f32 * 0.66 } else { 0. };
            ((note.at as i64) << FINE) + ((late * 1024.) as i64) * (1 << (FINE - 10))
        };
        // More bars than anyone plays, and few enough to count finely.
        let whole = Clip { pattern: 0, bar: 0, bars: 1_000_000 };
        let single = match self.range {
            Range::Pattern(id) => Some(Clip { pattern: id, ..whole }),
            Range::Song => None,
        };
        let clips = single.iter().chain(project.clips.iter().filter(|_| single.is_none()));
        for clip in clips {
            let start = (clip.bar as i64 * BAR as i64) << FINE;
            let end = start + ((clip.bars as i64 * BAR as i64) << FINE);
            if to <= start || from >= end {
                continue;
            }
            let Some(pattern) = project.pattern(clip.pattern) else { continue };
            let size = (pattern.len() as i64) << FINE;
            for (channel, notes) in &pattern.notes {
                let Some(c) = project.channel(*channel) else { continue };
                let Some(rig) = self.rigs.iter_mut().find(|r| r.id == *channel) else { continue };
                for note in notes.iter().filter(|n| n.at < pattern.len()) {
                    let until = (swing(note) - (from - start)).rem_euclid(size);
                    if from + until >= to || from + until >= end || from + until < start {
                        continue;
                    }
                    let len = ((note.len as i64) << FINE) / step;
                    rig.player.on(&c.sound, Press { key: note.key, vel: note.vel, wait: (until / step) as usize, len: Some(len.max(1) as usize) });
                    if c.pumps {
                        self.pump_goal = 1.;
                    }
                }
            }
        }
        // The beats of the metronome.
        let beat = (PPQ as i64) << FINE;
        let until = (-from).rem_euclid(beat);
        if self.click && from + until < to {
            let first = (from + until) % ((BAR as i64) << FINE) == 0;
            self.tick = (if first { 1760. } else { 1175. }, 0., 0.35);
        }
    }

    pub fn process(&mut self, out: &mut [Frame]) {
        while let Some(msg) = self.inbox.as_ref().and_then(|i| i.try_recv().ok()) {
            self.handle(msg);
        }
        let mut done = 0;
        while done < out.len() {
            let mut n = (out.len() - done).min(BLOCK);
            if self.playing {
                let step = (self.project.bpm as f64 * PPQ as f64 / 60. / self.rate as f64 * (1u64 << FINE) as f64) as i64;
                let (from, end) = self.ends();
                if self.place >= end {
                    // It got shorter while it played.
                    self.place = from;
                }
                let left = ((end - self.place) + step - 1) / step;
                n = n.min(left.max(1) as usize);
                let to = (self.place + step * n as i64).min(end);
                self.sequence(self.place, to, step);
                self.place = to;
                if to == end {
                    self.place = from;
                    if self.once {
                        self.playing = false;
                        self.meters.playing.store(false, Relaxed);
                    }
                }
            }
            self.mix(&mut out[done..done + n]);
            done += n;
        }
        self.tell_place();
    }

    fn mix(&mut self, out: &mut [Frame]) {
        let n = out.len();
        let project = self.project.clone();
        let solo = project.channels.iter().any(|c| c.strip.solo);
        let mut duck = [0f32; BLOCK];
        let (rise, fall) = (1. - (-1. / (0.002 * self.rate)).exp(), (-1. / (0.11 * self.rate)).exp());
        for d in &mut duck[..n] {
            self.pump += (self.pump_goal - self.pump) * rise;
            self.pump_goal *= fall;
            *d = self.pump;
        }
        let (mut sum, mut hall, mut echo) = ([[0f32; 2]; BLOCK], [[0f32; 2]; BLOCK], [[0f32; 2]; BLOCK]);
        let mut add = |rig: &mut Rig, c: &Channel, heard: bool, meter: Option<&AtomicU32>| {
            let mut buf = [[0f32; 2]; BLOCK];
            rig.player.run(&c.sound, &mut buf[..n]);
            rig.strip(&c.strip, heard, &duck, self.rate, &mut buf[..n]);
            let mut peak = 0f32;
            for (i, x) in buf[..n].iter().enumerate() {
                for s in 0..2 {
                    sum[i][s] += x[s];
                    hall[i][s] += x[s] * c.strip.reverb;
                    echo[i][s] += x[s] * c.strip.delay;
                    peak = peak.max(x[s].abs());
                }
            }
            if let Some(meter) = meter {
                raise(meter, peak);
            }
        };
        for (at, c) in project.channels.iter().enumerate() {
            if let Some(rig) = self.rigs.iter_mut().find(|r| r.id == c.id) {
                add(rig, c, !c.strip.mute && (!solo || c.strip.solo), self.meters.channels.get(at));
            }
        }
        if let Some((rig, c)) = &mut self.guest {
            add(rig, c, true, None);
        }
        let m = &project.master;
        let back = m.echo * STEP as f32 / PPQ as f32 * 60. / project.bpm * self.rate;
        let mut peak = [0f32; 2];
        for i in 0..n {
            let e = self.echo.run(echo[i], back, m.repeat);
            let r = self.reverb.run([hall[i][0] + e[0] * 0.15, hall[i][1] + e[1] * 0.15], m.room);
            let x = [0, 1].map(|c| sum[i][c] + e[c] * 0.7 + r[c]);
            out[i] = self.finish.run(x, m, self.rate);
            if self.tick.2 > 0.001 {
                self.tick.1 = (self.tick.1 + self.tick.0 / self.rate).fract();
                self.tick.2 *= fade(0.09, self.rate);
                let x = (self.tick.1 * TAU).sin() * self.tick.2;
                out[i] = out[i].map(|o| (o + x).clamp(-1., 1.));
            }
            peak = [peak[0].max(out[i][0].abs()), peak[1].max(out[i][1].abs())];
        }
        (0..2).for_each(|c| raise(&self.meters.master[c], peak[c]));
    }
}

/// Plays a range once, as fast as the computer can, with what rings on after it.
pub fn render(project: &Project, range: Range, rate: u32, shelf: &mut Shelf, mut tell: impl FnMut(f32)) -> Vec<Frame> {
    let meters = Arc::new(Meters::default());
    let mut engine = Engine::new(rate as f32, meters, None, None);
    engine.once = true;
    engine.finish.volume = project.master.volume * project.master.volume * 1.23;
    let rigs = project.channels.iter().map(|c| Box::new(Rig::new(c, rate as f32, shelf))).collect();
    engine.handle(Msg::Project(Arc::new(project.clone()), rigs));
    engine.handle(Msg::Play(range));
    let end = engine.ends().1 as f32;
    let mut all = Vec::new();
    let mut part = [[0f32; 2]; 4096];
    let (mut tail, longest) = (0, rate as usize * 8);
    // The limiter holds everything back by one block.
    engine.process(&mut part[..BLOCK]);
    while engine.playing || tail < longest {
        engine.process(&mut part);
        all.extend_from_slice(&part);
        if !engine.playing {
            tail += part.len();
            if part.iter().flatten().all(|x| x.abs() < 0.0005) {
                break;
            }
        }
        tell(if engine.playing { engine.place as f32 / end } else { 1. });
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{preset, presets};

    const RATE: u32 = 48000;

    fn with(name: &str, notes: &[Note]) -> Project {
        let mut p = Project::default();
        let mut c = preset(name).channel(5);
        c.strip = Strip::default();
        p.channels.push(c);
        p.patterns[0].notes.insert(5, notes.to_vec());
        p
    }

    fn note(at: u32, len: u32, key: u8) -> Note {
        Note { at, len, key, vel: 0.9 }
    }

    fn peak(part: &[Frame]) -> f32 {
        part.iter().flatten().fold(0., |a, b| a.max(b.abs()))
    }

    #[test]
    fn a_note_starts_where_it_stands() {
        // The third beat at 120 bpm is after one second.
        let out = render(&with("Kick", &[note(PPQ * 2, STEP, 60)]), Range::Pattern(1), RATE, &mut Shelf::default(), |_| {});
        let first = out.iter().position(|x| x[0].abs() > 0.001).unwrap();
        assert!((48000..48100).contains(&first), "{first}");
    }

    #[test]
    fn a_pattern_in_the_song_repeats_until_its_clip_ends() {
        let mut p = with("Closed hat", &[note(0, STEP, 60)]);
        p.place(1, 1, 3);
        let out = render(&p, Range::Song, RATE, &mut Shelf::default(), |_| {});
        let bar = RATE as usize * 2;
        let starts: Vec<bool> = (0..4).map(|b| peak(&out[b * bar..b * bar + 2000]) > 0.01).collect();
        assert_eq!(starts, [false, true, true, true]);
        assert!(out.len() < bar * 6);
    }

    /// The pitch in hertz, from how well the sound matches itself a bit later.
    fn pitch(out: &[Frame], near: f32) -> f32 {
        let part: Vec<f32> = out.iter().map(|x| x[0] + x[1]).collect();
        let match_at = |lag: usize| -> f32 { (0..8000).map(|i| part[i] * part[i + lag]).sum() };
        let middle = RATE as f32 / near;
        let best = ((middle * 0.9) as usize..(middle * 1.1) as usize + 1).max_by(|a, b| match_at(*a).total_cmp(&match_at(*b))).unwrap();
        let (a, b, c) = (match_at(best - 1), match_at(best), match_at(best + 1));
        RATE as f32 / (best as f32 + 0.5 * (a - c) / (a - 2. * b + c))
    }

    #[test]
    fn instruments_are_in_tune() {
        for name in ["Soft lead", "Nylon guitar", "Grand piano", "Marimba", "Organ", "Finger bass", "Electric piano"] {
            for key in [45u8, 57, 69] {
                let mut p = with(name, &[note(0, BAR, key)]);
                if let Sound::Synth(s) = &mut p.channels[0].sound {
                    (s.vibrato, s.glide) = (0., 0.);
                }
                let out = render(&p, Range::Pattern(1), RATE, &mut Shelf::default(), |_| {});
                let want = hertz(key as f32);
                let cents = 1200. * (pitch(&out[6000..], want) / want).log2();
                assert!(cents.abs() < 12., "{name} at {key} is off by {cents:.1} cents");
            }
        }
    }

    #[test]
    fn every_preset_can_be_heard_and_ends() {
        for preset in presets() {
            let mut p = with(preset.name, &[note(0, BAR, preset.key), note(PPQ, PPQ, preset.key + 7)]);
            p.master.glue = 0.;
            let out = render(&p, Range::Pattern(1), RATE, &mut Shelf::default(), |_| {});
            assert!(out.iter().flatten().all(|x| x.is_finite()), "{}", preset.name);
            let loud = peak(&out);
            assert!((0.12..=1.).contains(&loud), "{} peaks at {loud}", preset.name);
            assert!(peak(&out[out.len() - 100..]) < 0.02, "{} does not end", preset.name);
        }
    }

    #[test]
    fn mute_solo_and_duck_do_what_they_say() {
        let mut p = with("Soft lead", &[note(0, BAR, 60)]);
        let mut kick = preset("Kick").channel(9);
        kick.strip.volume = 0.;
        p.channels.push(kick);
        p.patterns[0].notes.insert(9, vec![note(PPQ * 2, STEP, 60)]);
        let hear = |p: &Project| render(p, Range::Pattern(1), RATE, &mut Shelf::default(), |_| {});
        let plain = hear(&p);
        p.channels[0].strip.duck = 1.;
        let ducked = hear(&p);
        let after = |out: &[Frame]| peak(&out[48000 + 600..48000 + 1600]);
        assert!(after(&ducked) < after(&plain) * 0.4);
        p.channels[1].strip.solo = true;
        assert!(peak(&hear(&p)) < 0.001);
        p.channels[1].strip.solo = false;
        p.channels[0].strip.mute = true;
        assert!(peak(&hear(&p)) < 0.001);
    }

    #[test]
    fn the_loudest_song_does_not_clip() {
        let mut p = Project::default();
        for i in 0..12 {
            let mut c = preset("Super saw").channel(10 + i);
            (c.strip.volume, c.strip.drive, c.strip.squash) = (1.5, 1., 1.);
            p.channels.push(c);
            p.patterns[0].notes.insert(10 + i, vec![note(0, BAR, 48 + i as u8)]);
        }
        let out = render(&p, Range::Pattern(1), RATE, &mut Shelf::default(), |_| {});
        let loud = peak(&out);
        assert!((0.5..0.985).contains(&loud), "{loud}");
    }

    #[test]
    fn changing_the_project_while_it_plays_is_safe() {
        let mut p = crate::demo::project();
        let mut shelf = Shelf::default();
        let mut engine = Engine::new(48000., Arc::default(), None, None);
        let rigs = |p: &Project, shelf: &mut Shelf| p.channels.iter().map(|c| Box::new(Rig::new(c, 48000., shelf))).collect();
        engine.handle(Msg::Project(Arc::new(p.clone()), rigs(&p, &mut shelf)));
        engine.handle(Msg::Play(Range::Song));
        engine.handle(Msg::Seek(BAR * 9));
        let mut out = [[0f32; 2]; 480];
        for i in 0..60 {
            engine.process(&mut out);
            assert!(out.iter().flatten().all(|x| x.is_finite()));
            match i {
                10 => { p.channels.remove(0); }
                20 => p.clips.truncate(1),
                30 => p.channels[0].sound = preset("Kick").sound.clone(),
                40 => p.patterns.truncate(1),
                50 => p.bpm = 240.,
                _ => continue,
            }
            // The instruments stay old on purpose.
            engine.handle(Msg::Project(Arc::new(p.clone()), Vec::new()));
        }
    }

    #[test]
    fn the_demo_renders_much_faster_than_it_plays() {
        let start = std::time::Instant::now();
        let out = render(&crate::demo::project(), Range::Song, RATE, &mut Shelf::default(), |_| {});
        let (took, long) = (start.elapsed().as_secs_f32(), out.len() as f32 / RATE as f32);
        println!("{long:.0} s of music in {took:.2} s, peak {}", peak(&out));
        assert!(took < long / 3.);
        if let Ok(path) = std::env::var("EUTERPE_DEMO_WAV") {
            crate::file::write_wav(path.as_ref(), &out, RATE).unwrap();
            assert_eq!(crate::file::read_tape(path.as_ref()).unwrap().frames.len(), out.len());
        }
    }
}
