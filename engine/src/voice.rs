//! The instruments. A `Player` turns the notes of one channel into sound.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};

use crate::dsp::*;
use crate::model::*;

const VOICES: usize = 16;
/// Modulation is worked out once for this many samples.
const SLICE: usize = 16;

/// A recording in memory.
pub struct Tape {
    pub frames: Vec<Frame>,
    pub rate: f32,
}

/// The files that sounds are made of, each read once.
#[derive(Default, Clone)]
pub struct Shelf {
    tapes: HashMap<PathBuf, Option<Arc<Tape>>>,
    fonts: HashMap<PathBuf, Option<Arc<SoundFont>>>,
}

impl Shelf {
    pub fn tape(&mut self, path: &Path) -> Option<Arc<Tape>> {
        self.tapes.entry(path.into()).or_insert_with(|| crate::file::read_tape(path).ok().map(Arc::new)).clone()
    }

    pub fn font(&mut self, path: &Path) -> Option<Arc<SoundFont>> {
        let read = || SoundFont::new(&mut std::fs::File::open(path).ok()?).ok().map(Arc::new);
        self.fonts.entry(path.into()).or_insert_with(read).clone()
    }

    pub fn is_missing(&self, path: &Path) -> bool {
        matches!(self.tapes.get(path), Some(None)) || matches!(self.fonts.get(path), Some(None))
    }

    /// Bank, program and name of every instrument in a SoundFont.
    pub fn programs(&mut self, path: &Path) -> Vec<(i32, i32, String)> {
        let Some(font) = self.font(path) else { return Vec::new() };
        let mut all: Vec<_> =
            font.get_presets().iter().map(|p| (p.get_bank_number(), p.get_patch_number(), p.get_name().trim_end_matches('\0').to_string())).collect();
        all.sort();
        all
    }
}

/// What every voice needs, whatever it sounds like.
#[derive(Clone, Default)]
struct Life {
    on: bool,
    key: u8,
    vel: f32,
    /// Samples until it starts, inside of the block.
    wait: usize,
    /// Samples until it is let go. Keys that are held have no end yet.
    left: Option<usize>,
    age: u64,
    shape: Shape,
}

trait Voice {
    type Sound;
    fn life(&mut self) -> &mut Life;
    fn start(&mut self, sound: &Self::Sound, rate: f32, before: Option<f32>);
    /// Adds sound to `out`. True when it went silent.
    fn run(&mut self, sound: &Self::Sound, rate: f32, out: &mut [Frame]) -> bool;
}

struct Choir<V> {
    voices: Vec<V>,
    count: u64,
    last: Option<f32>,
}

impl<V: Voice> Choir<V> {
    fn new(make: impl Fn(u32) -> V) -> Self {
        Self { voices: (0..VOICES as u32).map(make).collect(), count: 0, last: None }
    }

    fn on(&mut self, sound: &V::Sound, note: Press, rate: f32, one: bool) {
        self.count += 1;
        if one {
            self.voices.iter_mut().skip(1).for_each(|v| v.life().on = false);
        }
        let pick = if one { 0 } else {
            // A free voice, or else the oldest one.
            (0..VOICES).min_by_key(|i| { let l = self.voices[*i].life(); (l.on, l.age) }).unwrap_or(0)
        };
        let voice = &mut self.voices[pick];
        let level = if voice.life().on { voice.life().shape.level } else { 0. };
        *voice.life() = Life { on: true, key: note.key, vel: note.vel, wait: note.wait, left: note.len, age: self.count, shape: Shape::from(level) };
        voice.start(sound, rate, self.last);
        self.last = Some(note.key as f32);
    }

    fn off(&mut self, key: u8) {
        for voice in &mut self.voices {
            let life = voice.life();
            if life.on && life.key == key && life.left.is_none() {
                life.left = Some(0);
            }
        }
    }

    fn rest(&mut self) {
        self.voices.iter_mut().for_each(|v| if v.life().on { v.life().left = Some(0) });
    }

    fn run(&mut self, sound: &V::Sound, rate: f32, out: &mut [Frame]) {
        for voice in self.voices.iter_mut() {
            if !voice.life().on {
                continue;
            }
            let mut from = std::mem::take(&mut voice.life().wait);
            if from >= out.len() {
                voice.life().wait = from - out.len();
                continue;
            }
            while from < out.len() {
                let life = voice.life();
                let mut to = out.len().min(from + SLICE);
                match &mut life.left {
                    Some(0) => { life.shape.release(); }
                    Some(left) => {
                        to = to.min(from + *left);
                        *left -= to - from;
                    }
                    None => {}
                }
                if voice.run(sound, rate, &mut out[from..to]) {
                    voice.life().on = false;
                    break;
                }
                from = to;
            }
        }
    }
}

/// A key that goes down.
#[derive(Clone, Copy, Debug)]
pub struct Press {
    pub key: u8,
    pub vel: f32,
    pub wait: usize,
    pub len: Option<usize>,
}

// Synth

struct SynthVoice {
    life: Life,
    phase: [[f32; 7]; 2],
    sub: f32,
    lfo: f32,
    sweep: f32,
    pitch: f32,
    filter: [Svf; 2],
    rng: Rng,
}

impl SynthVoice {
    fn new(seed: u32) -> Self {
        Self {
            life: Life::default(),
            phase: [[0.; 7]; 2],
            sub: 0.,
            lfo: 0.,
            sweep: 0.,
            pitch: 60.,
            filter: [Svf::default(); 2],
            rng: Rng::new(seed + 11),
        }
    }
}

fn wave(wave: Wave, phase: f32, step: f32) -> f32 {
    match wave {
        Wave::Sine => (phase * TAU).sin(),
        Wave::Triangle => 1. - 4. * (phase - 0.5).abs(),
        Wave::Saw => 2. * phase - 1. - corner(phase, step),
        Wave::Square => {
            let half = if phase < 0.5 { phase + 0.5 } else { phase - 0.5 };
            (if phase < 0.5 { 1. } else { -1. }) + corner(phase, step) - corner(half, step)
        }
        Wave::Organ => {
            let p = phase * TAU;
            (p.sin() + (2. * p).sin() * 0.7 + (3. * p).sin() * 0.45 + (4. * p).sin() * 0.35 + (8. * p).sin() * 0.2) * 0.45
        }
    }
}

impl Voice for SynthVoice {
    type Sound = Synth;

    fn life(&mut self) -> &mut Life {
        &mut self.life
    }

    fn start(&mut self, s: &Synth, _: f32, before: Option<f32>) {
        let slides = s.glide > 0.001;
        self.pitch = before.filter(|_| slides).unwrap_or(self.life.key as f32);
        if self.life.shape.level == 0. {
            for i in 0..7 {
                let from = if s.voices > 1. { self.rng.unit() } else { 0. };
                self.phase[0][i] = from;
                self.phase[1][i] = if s.voices > 1. { self.rng.unit() } else { 0. };
            }
            (self.sub, self.lfo) = (0., 0.);
            self.filter.iter_mut().for_each(Svf::clear);
        }
        self.sweep = 1.;
    }

    fn run(&mut self, s: &Synth, rate: f32, out: &mut [Frame]) -> bool {
        let steps = Steps::new(s.attack, s.decay, s.sustain, s.release, rate);
        let n = out.len() as f32;
        let glide = if s.glide > 0.001 { fade(s.glide, rate).powf(n) } else { 0. };
        self.pitch = self.life.key as f32 + (self.pitch - self.life.key as f32) * glide;
        self.lfo = (self.lfo + s.rate * n / rate).fract();
        let lfo = (self.lfo * TAU).sin();
        self.sweep *= fade(s.fall, rate).powf(n);

        let base = hertz(self.pitch + lfo * s.vibrato * 0.6) / rate;
        let second = (s.pitch / 12.).exp2();
        let count = s.voices.round().clamp(1., 7.) as usize;
        let loud = 0.42 / (count as f32).sqrt();
        let mut step = [0f32; 7];
        let mut pan = [[0.707f32; 2]; 7];
        for i in 0..count {
            let side = if count == 1 { 0. } else { i as f32 / (count - 1) as f32 * 2. - 1. };
            step[i] = (base * (side * s.spread * 0.35 / 12.).exp2()).min(0.45);
            let angle = (side * s.spread.sqrt() * 0.8 + 1.) * TAU / 8.;
            pan[i] = [angle.cos(), angle.sin()];
        }
        let open = s.cutoff * (s.sweep * self.sweep * 6. + s.wobble * lfo * 2.5 + (self.life.vel - 0.8) * 0.8).exp2();
        let filtered = open < 17500. || s.edge > 0.15;
        self.filter.iter_mut().for_each(|f| f.tune(open.clamp(30., 19000.), s.edge, rate));

        for frame in out.iter_mut() {
            let mut sum = [0f32; 2];
            for i in 0..count {
                let two_step = (step[i] * second).min(0.45);
                let two = &mut self.phase[1][i];
                *two = (*two + two_step).fract();
                let b = if s.blend > 0. || s.fm > 0. { wave(s.two, *two, two_step) } else { 0. };
                let one = &mut self.phase[0][i];
                *one = (*one + step[i]).fract();
                let bent = if s.fm > 0. { (*one + b * s.fm * (0.25 + self.sweep * 0.75) * 0.8).rem_euclid(1.) } else { *one };
                let a = wave(s.one, bent, step[i]);
                let x = a + (b - a) * s.blend;
                sum[0] += x * pan[i][0];
                sum[1] += x * pan[i][1];
            }
            self.sub = (self.sub + base * 0.5).fract();
            let low = (self.sub * TAU).sin() * s.sub * 0.6 + self.rng.noise() * s.noise * 0.35;
            let level = self.life.shape.run(&steps) * self.life.vel;
            for c in 0..2 {
                let x = sum[c] * loud + low;
                frame[c] += if filtered { self.filter[c].run(x).low } else { x } * level;
            }
        }
        self.life.shape.is_over(&steps)
    }
}

// Drums

struct DrumVoice {
    life: Life,
    phase: [f32; 6],
    time: f32,
    filter: [Svf; 2],
    rng: Rng,
}

impl Voice for DrumVoice {
    type Sound = Drum;

    fn life(&mut self) -> &mut Life {
        &mut self.life
    }

    fn start(&mut self, _: &Drum, _: f32, _: Option<f32>) {
        self.phase = [0.; 6];
        self.time = 0.;
        self.filter.iter_mut().for_each(Svf::clear);
    }

    fn run(&mut self, s: &Drum, rate: f32, out: &mut [Frame]) -> bool {
        use DrumKind::*;
        let shift = ((self.life.key as f32 - ROOT as f32 + s.tune) / 12.).exp2();
        let t = self.time;
        let down = |seconds: f32| (-t / seconds).exp();
        // The envelopes are straight lines inside of a slice.
        let next = |seconds: f32| (-1. / (seconds * rate)).exp();
        let body = s.decay / 5.;
        let mut e = [down(body), down(0.012), down(0.045)];
        let keep = [next(body), next(0.012), next(0.045)];
        let v = self.life.vel;
        const METAL: [f32; 6] = [2., 3., 4.16, 5.43, 6.79, 8.21];
        match s.kind {
            Snare => {
                self.filter[0].tune(1200. + s.tone * 3500., 0.15, rate);
            }
            Clap => self.filter[0].tune(900. * shift * (0.7 + s.tone), 0.55, rate),
            Hat | Cymbal => {
                self.filter[0].tune((5000. + s.tone * 5000.) * shift.sqrt(), 0.2, rate);
                self.filter[1].tune(400. * shift, 0., rate);
            }
            Shaker => self.filter[0].tune((3500. + s.tone * 5000.) * shift, 0.45, rate),
            Cowbell => self.filter[0].tune(1600. * shift * (0.6 + s.tone), 0.4, rate),
            _ => {}
        }
        for frame in out.iter_mut() {
            let noise = self.rng.noise();
            let mut sine = |i: usize, hz: f32| {
                self.phase[i] = (self.phase[i] + hz / rate).fract();
                (self.phase[i] * TAU).sin()
            };
            let x = match s.kind {
                Kick => {
                    let hz = shift * (47. + 190. * s.snap * e[1] * 1.6 + 75. * e[2]);
                    let x = sine(0, hz) * e[0];
                    let driven = (x * (1.2 + s.tone * 3.)).tanh();
                    driven * 0.95 + noise * e[1] * e[1] * s.snap * 0.25
                }
                Snare => {
                    let tone = sine(0, shift * (185. + 90. * e[1])) * 0.6 + sine(1, shift * 331.) * 0.3;
                    let f = self.filter[0].run(noise);
                    let rattle = (f.high * 0.6 + f.band * 0.5) * e[0];
                    tone * e[2] * (0.5 + s.snap * 0.5) + rattle * 0.8 + noise * e[1] * s.snap * 0.3
                }
                Clap => {
                    // Several hands, never quite together.
                    let hands = [0., 0.011, 0.023, 0.034].iter().filter(|h| self.time >= **h).map(|h| (-(self.time - h) / 0.004).exp()).fold(0f32, f32::max);
                    let tail = if self.time > 0.034 { (-(self.time - 0.034) / body).exp() } else { 0. };
                    self.filter[0].run(noise).band * (hands * (0.6 + s.snap) + tail * 0.8) * 1.5
                }
                Hat | Cymbal => {
                    let mut metal = 0.;
                    for (i, ratio) in METAL.iter().enumerate() {
                        self.phase[i] = (self.phase[i] + 205.3 * ratio * shift / rate).fract();
                        metal += if self.phase[i] < 0.5 { 1. } else { -1. };
                    }
                    let mix = if s.kind == Hat { metal * 0.14 + noise * 0.4 } else { metal * 0.08 + noise * 0.6 };
                    let high = self.filter[0].run(mix).high;
                    high * (e[0] * 0.8 + e[1] * s.snap * 0.7)
                }
                Rim => {
                    let x = sine(0, shift * 1700.) * 0.5 + sine(1, shift * 820. * (0.7 + s.tone * 0.6)) * 0.7;
                    x * e[0] + noise * e[1] * e[1] * s.snap * 0.5
                }
                Tom => {
                    let x = sine(0, shift * (105. + 70. * e[2])) + sine(1, shift * 168.) * 0.25 * s.tone;
                    x * e[0] * 0.8 + noise * e[1] * s.snap * 0.25
                }
                Cowbell => {
                    let mut x = 0.;
                    for (i, hz) in [540., 800.].iter().enumerate() {
                        self.phase[i] = (self.phase[i] + hz * shift / rate).fract();
                        x += if self.phase[i] < 0.5 { 0.5 } else { -0.5 };
                    }
                    let f = self.filter[0].run(x);
                    (f.band + f.low * 0.2) * (e[0] * 0.7 + e[1] * s.snap * 0.6)
                }
                Shaker => {
                    // It starts softly, the grains need a moment.
                    let rise = (self.time / (0.002 + (1. - s.snap) * 0.03)).min(1.);
                    self.filter[0].run(noise).band * e[0] * rise * 1.1
                }
            };
            self.time += 1. / rate;
            for i in 0..3 {
                e[i] *= keep[i];
            }
            // The first millisecond fades in, or it would click.
            let x = x * v * (self.time * 2000.).min(1.);
            frame[0] += x;
            frame[1] += x;
        }
        self.time > s.decay * 1.8 + 0.1
    }
}

// Strings

struct PluckVoice {
    life: Life,
    line: Vec<f32>,
    at: usize,
    last: f32,
    low: f32,
    rng: Rng,
    quiet: usize,
}

impl Voice for PluckVoice {
    type Sound = Pluck;

    fn life(&mut self) -> &mut Life {
        &mut self.life
    }

    fn start(&mut self, s: &Pluck, rate: f32, _: Option<f32>) {
        let len = ((rate / hertz(self.life.key as f32)) as usize).clamp(4, self.line.len() - 2);
        let dull = 0.05 + s.tone * 0.9 * (0.5 + self.life.vel * 0.5);
        let pick = ((len as f32 * s.place) as usize).max(1);
        self.line.fill(0.);
        let mut low = 0.;
        for i in 0..len + 2 {
            low += (self.rng.noise() - low) * dull;
            self.line[i] = low;
        }
        // Where the string is picked, some overtones go missing.
        for i in (pick..len + 2).rev() {
            self.line[i] -= self.line[i - pick] * 0.8;
        }
        let peak = self.line.iter().fold(0.01f32, |a, b| a.max(b.abs()));
        self.line.iter_mut().for_each(|x| *x /= peak);
        (self.at, self.last, self.low, self.quiet) = (len + 2, 0., 0., 0);
    }

    fn run(&mut self, s: &Pluck, rate: f32, out: &mut [Frame]) -> bool {
        let steps = Steps::new(0.0005, 1., 1., s.damp, rate);
        let hz = hertz(self.life.key as f32);
        let blend = 0.5 * (1. - s.tone) + 0.02;
        // The smoothing below delays by about `blend` samples too.
        let back = (rate / hz - blend).clamp(2., self.line.len() as f32 - 3.);
        let keep = fade(s.decay * (1.5 - (self.life.key as f32 / 127.)).max(0.3), rate).powf(rate / hz);
        let (whole, part) = (back as usize, back.fract());
        let size = self.line.len();
        for frame in out.iter_mut() {
            let a = self.line[(self.at + size - whole) % size];
            let b = self.line[(self.at + size - whole - 1) % size];
            let x = a + (b - a) * part;
            let y = (x * (1. - blend) + self.last * blend) * keep;
            self.last = x;
            self.line[self.at] = y;
            self.at = (self.at + 1) % size;
            self.low += (y - self.low) * 0.03;
            self.quiet = if y.abs() < 0.0003 { self.quiet + 1 } else { 0 };
            let x = (y * 0.7 + self.low * s.body * 1.6) * self.life.shape.run(&steps) * self.life.vel;
            frame[0] += x;
            frame[1] += x;
        }
        self.quiet > 4000 || self.life.shape.is_over(&steps)
    }
}

// Struck bars, bells and strings, each overtone with its own life

const TONES: usize = 12;

struct StruckVoice {
    life: Life,
    /// A turning arrow for each overtone, which is cheaper than a sine.
    spin: [[f32; 2]; TONES],
    turn: [[f32; 2]; TONES],
    keep: [f32; TONES],
    knock: f32,
    filter: Svf,
    lfo: f32,
    rng: Rng,
}

fn tones(body: Body) -> [(f32, f32, f32); TONES] {
    // How high, how loud, and how fast it fades.
    let list: &[(f32, f32, f32)] = match body {
        Body::Piano => &[],
        Body::Wood => &[(1., 1., 1.), (3.93, 0.35, 4.), (9.2, 0.12, 9.), (16.7, 0.05, 14.)],
        Body::Metal => &[(1., 1., 1.), (4., 0.3, 1.8), (10.1, 0.12, 3.5), (2.003, 0.08, 1.2), (17.6, 0.04, 6.)],
        Body::Glass => &[(1., 1., 1.), (2.76, 0.5, 1.6), (5.4, 0.3, 2.4), (8.93, 0.2, 3.5), (1.004, 0.4, 0.9), (13.3, 0.08, 5.)],
    };
    std::array::from_fn(|i| match body {
        Body::Piano => {
            let n = (i + 1) as f32;
            // A stiff string is a little sharp in its overtones.
            (n * (1. + 0.0004 * n * n).sqrt(), 1. / n.powf(1.15) * if i == 6 { 0.3 } else { 1. }, 1. + (n - 1.) * 0.38)
        }
        _ => list.get(i).copied().unwrap_or((0., 0., 1.)),
    })
}

impl Voice for StruckVoice {
    type Sound = Struck;

    fn life(&mut self) -> &mut Life {
        &mut self.life
    }

    fn start(&mut self, s: &Struck, rate: f32, _: Option<f32>) {
        let hz = hertz(self.life.key as f32);
        let ring = s.decay * ((60. - self.life.key as f32) / 30.).exp2().clamp(0.25, 2.5);
        let bright = (s.tone * 0.9 + 0.1) * (0.4 + self.life.vel * 0.7);
        let mut total = 0.;
        for (i, (ratio, loud, fall)) in tones(s.body).into_iter().enumerate() {
            let step = hz * ratio / rate;
            let loud = if step > 0.45 || loud == 0. { 0. } else { loud * bright.powf((ratio.log2() * 0.55).max(0.)) };
            total += loud;
            self.spin[i] = [0., loud];
            let (sin, cos) = (step * TAU).sin_cos();
            self.turn[i] = [cos, sin];
            self.keep[i] = fade(ring / fall, rate);
        }
        let scale = 0.75 / total.max(0.1).sqrt();
        self.spin.iter_mut().for_each(|a| a[1] *= scale);
        self.knock = 1.;
        self.filter.clear();
        self.filter.tune((hz * 5.).clamp(600., 7000.), 0.3, rate);
        self.lfo = 0.;
    }

    fn run(&mut self, s: &Struck, rate: f32, out: &mut [Frame]) -> bool {
        let steps = Steps::new(0.0008, 1., 1., s.release, rate);
        let knock = fade(0.03, rate);
        self.lfo = (self.lfo + 5.2 * out.len() as f32 / rate).fract();
        let sway = (self.lfo * TAU).sin() * s.tremolo * 0.5;
        let place = (self.life.key as f32 - 64.) / 127. * 0.5;
        let sides = [1. + sway - place, 1. - sway + place];
        for frame in out.iter_mut() {
            let mut x = 0.;
            for i in 0..TONES {
                let [a, b] = self.spin[i];
                let [cos, sin] = self.turn[i];
                self.spin[i] = [(a * cos + b * sin) * self.keep[i], (b * cos - a * sin) * self.keep[i]];
                x += self.spin[i][0];
            }
            self.knock *= knock;
            x += self.filter.run(self.rng.noise()).band * self.knock * s.hammer * 0.35;
            let x = x * self.life.shape.run(&steps) * self.life.vel;
            frame[0] += x * sides[0];
            frame[1] += x * sides[1];
        }
        let left: f32 = self.spin.iter().map(|a| a[0].abs() + a[1].abs()).sum();
        left < 0.0004 || self.life.shape.is_over(&steps)
    }
}

// Recordings

struct SampleVoice {
    life: Life,
    at: f64,
    tape: Option<Arc<Tape>>,
}

impl Voice for SampleVoice {
    type Sound = Sample;

    fn life(&mut self) -> &mut Life {
        &mut self.life
    }

    fn start(&mut self, s: &Sample, _: f32, _: Option<f32>) {
        if s.whole {
            self.life.left = None;
        }
        self.at = 0.;
    }

    fn run(&mut self, s: &Sample, rate: f32, out: &mut [Frame]) -> bool {
        let Some(tape) = &self.tape else { return true };
        let steps = Steps::new(s.attack, 1., 1., s.release, rate);
        let speed = ((self.life.key as f32 - ROOT as f32 + s.tune) / 12.).exp2() * tape.rate / rate;
        let size = tape.frames.len();
        let from = (s.start.min(s.end) * size as f32) as usize;
        let to = ((s.start.max(s.end) * size as f32) as usize).min(size);
        for frame in out.iter_mut() {
            let i = self.at as usize;
            if from + i + 1 >= to {
                return true;
            }
            let part = self.at.fract() as f32;
            let (a, b) = if s.reverse { (tape.frames[to - 1 - i], tape.frames[to - 2 - i]) } else { (tape.frames[from + i], tape.frames[from + i + 1]) };
            let level = self.life.shape.run(&steps) * self.life.vel;
            for c in 0..2 {
                frame[c] += (a[c] + (b[c] - a[c]) * part) * level;
            }
            self.at += speed as f64;
        }
        self.life.shape.is_over(&steps)
    }
}

/// An instrument of a SoundFont, with the notes that it has to start and stop.
struct FontPlayer {
    synth: Option<Synthesizer>,
    program: (i32, i32),
    /// Samples until something happens, the key, and how hard. Zero lets it go.
    plans: Vec<(usize, u8, i32)>,
    sides: [Vec<f32>; 2],
}

impl FontPlayer {
    fn run(&mut self, s: &Font, out: &mut [Frame]) {
        let Some(synth) = &mut self.synth else { return };
        if self.program != (s.bank, s.program) {
            self.program = (s.bank, s.program);
            synth.process_midi_message(0, 0xB0, 0, s.bank);
            synth.process_midi_message(0, 0xC0, s.program, 0);
        }
        let mut from = 0;
        while from < out.len() {
            for (_, key, vel) in self.plans.iter().filter(|p| p.0 <= from) {
                let key = (*key as i32 + s.tune as i32).clamp(0, 127);
                if *vel > 0 { synth.note_on(0, key, *vel) } else { synth.note_off(0, key) }
            }
            self.plans.retain(|p| p.0 > from);
            let to = self.plans.iter().map(|p| p.0).min().unwrap_or(usize::MAX).min(out.len()).min(from + self.sides[0].len());
            let n = to - from;
            let [left, right] = &mut self.sides;
            synth.render(&mut left[..n], &mut right[..n]);
            for i in 0..n {
                out[from + i][0] += left[i] * s.level * 1.6;
                out[from + i][1] += right[i] * s.level * 1.6;
            }
            from = to;
        }
        self.plans.iter_mut().for_each(|p| p.0 -= out.len());
    }
}

enum Kind {
    Synth(Choir<SynthVoice>),
    Drum(Choir<DrumVoice>),
    Pluck(Choir<PluckVoice>),
    Struck(Choir<StruckVoice>),
    Sample(Choir<SampleVoice>),
    Font(Box<FontPlayer>),
}

pub struct Player {
    kind: Kind,
    rate: f32,
}

impl Player {
    pub fn new(sound: &Sound, rate: f32, shelf: &mut Shelf) -> Self {
        let kind = match sound {
            Sound::Synth(_) => Kind::Synth(Choir::new(SynthVoice::new)),
            Sound::Drum(_) => Kind::Drum(Choir::new(|i| DrumVoice { life: Life::default(), phase: [0.; 6], time: 0., filter: [Svf::default(); 2], rng: Rng::new(i + 3) })),
            Sound::Pluck(_) => Kind::Pluck(Choir::new(|i| PluckVoice {
                life: Life::default(), line: vec![0.; (rate / 8.) as usize], at: 0, last: 0., low: 0., rng: Rng::new(i + 5), quiet: 0,
            })),
            Sound::Struck(_) => Kind::Struck(Choir::new(|i| StruckVoice {
                life: Life::default(), spin: [[0.; 2]; TONES], turn: [[0.; 2]; TONES], keep: [0.; TONES], knock: 0., filter: Svf::default(), lfo: 0., rng: Rng::new(i + 7),
            })),
            Sound::Sample(s) => {
                let tape = shelf.tape(&s.path);
                Kind::Sample(Choir::new(|_| SampleVoice { life: Life::default(), at: 0., tape: tape.clone() }))
            }
            Sound::Font(s) => {
                let mut settings = SynthesizerSettings::new(rate as i32);
                settings.enable_reverb_and_chorus = false;
                let synth = shelf.font(&s.path).and_then(|font| Synthesizer::new(&font, &settings).ok());
                Kind::Font(Box::new(FontPlayer { synth, program: (-1, -1), plans: Vec::with_capacity(1024), sides: [vec![0.; 64], vec![0.; 64]] }))
            }
        };
        Self { kind, rate }
    }

    pub fn on(&mut self, sound: &Sound, note: Press) {
        match (&mut self.kind, sound) {
            (Kind::Synth(c), Sound::Synth(s)) => c.on(s, note, self.rate, s.mono),
            (Kind::Drum(c), Sound::Drum(s)) => c.on(s, note, self.rate, false),
            (Kind::Pluck(c), Sound::Pluck(s)) => c.on(s, note, self.rate, false),
            (Kind::Struck(c), Sound::Struck(s)) => c.on(s, note, self.rate, false),
            (Kind::Sample(c), Sound::Sample(s)) => c.on(s, note, self.rate, false),
            (Kind::Font(f), _) if f.plans.len() + 2 <= f.plans.capacity() => {
                f.plans.push((note.wait, note.key, (note.vel * 127.).clamp(1., 127.) as i32));
                if let Some(len) = note.len {
                    f.plans.push((note.wait + len.max(1), note.key, 0));
                }
            }
            _ => {}
        }
    }

    pub fn off(&mut self, key: u8) {
        match &mut self.kind {
            Kind::Synth(c) => c.off(key),
            Kind::Drum(_) => {}
            Kind::Pluck(c) => c.off(key),
            Kind::Struck(c) => c.off(key),
            Kind::Sample(c) => c.off(key),
            Kind::Font(f) => f.plans.push((0, key, 0)),
        }
    }

    /// Lets go of every key.
    pub fn rest(&mut self) {
        match &mut self.kind {
            Kind::Synth(c) => c.rest(),
            Kind::Drum(_) => {}
            Kind::Pluck(c) => c.rest(),
            Kind::Struck(c) => c.rest(),
            Kind::Sample(c) => c.rest(),
            Kind::Font(f) => {
                f.plans.clear();
                if let Some(synth) = &mut f.synth {
                    synth.note_off_all(false);
                }
            }
        }
    }

    pub fn run(&mut self, sound: &Sound, out: &mut [Frame]) {
        match (&mut self.kind, sound) {
            (Kind::Synth(c), Sound::Synth(s)) => c.run(s, self.rate, out),
            (Kind::Drum(c), Sound::Drum(s)) => c.run(s, self.rate, out),
            (Kind::Pluck(c), Sound::Pluck(s)) => c.run(s, self.rate, out),
            (Kind::Struck(c), Sound::Struck(s)) => c.run(s, self.rate, out),
            (Kind::Sample(c), Sound::Sample(s)) => c.run(s, self.rate, out),
            (Kind::Font(f), Sound::Font(s)) => f.run(s, out),
            _ => {}
        }
    }
}
