//! Small building blocks for sound.

use std::f32::consts::{PI, TAU};

/// Two channels of sound, left and right.
pub type Frame = [f32; 2];

#[derive(Clone)]
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9) | 1)
    }

    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    /// From -1 to 1.
    pub fn noise(&mut self) -> f32 {
        self.next() as i32 as f32 / i32::MAX as f32
    }

    pub fn unit(&mut self) -> f32 {
        self.next() as f32 / u32::MAX as f32
    }
}

pub fn hertz(key: f32) -> f32 {
    440. * ((key - 69.) / 12.).exp2()
}

/// How much is left after each sample when `seconds` bring it down by 60 dB.
pub fn fade(seconds: f32, rate: f32) -> f32 {
    (-6.9 / (seconds.max(0.0005) * rate)).exp()
}

/// Rounds the corner of a jump in a wave, which would sound harsh otherwise.
pub fn corner(phase: f32, step: f32) -> f32 {
    if phase < step {
        let t = phase / step;
        t + t - t * t - 1.
    } else if phase > 1. - step {
        let t = (phase - 1.) / step;
        t * t + t + t + 1.
    } else {
        0.
    }
}

/// A state variable filter that stays stable while it moves.
#[derive(Clone, Copy, Default)]
pub struct Svf {
    a: [f32; 3],
    k: f32,
    s: [f32; 2],
}

pub struct Bands {
    pub low: f32,
    pub band: f32,
    pub high: f32,
}

impl Svf {
    /// `edge` from 0 to 1 is how much the filter rings.
    pub fn tune(&mut self, hertz: f32, edge: f32, rate: f32) {
        let g = (PI * (hertz / rate).clamp(0.0001, 0.45)).tan();
        self.k = 1.414 - edge.clamp(0., 1.) * 1.32;
        let a = 1. / (1. + g * (g + self.k));
        self.a = [a, g * a, g * g * a];
    }

    pub fn run(&mut self, x: f32) -> Bands {
        let v3 = x - self.s[1];
        let v1 = self.a[0] * self.s[0] + self.a[1] * v3;
        let v2 = self.s[1] + self.a[1] * self.s[0] + self.a[2] * v3;
        self.s = [2. * v1 - self.s[0], 2. * v2 - self.s[1]];
        Bands { low: v2, band: v1, high: x - self.k * v1 - v2 }
    }

    pub fn clear(&mut self) {
        self.s = [0.; 2];
    }
}

/// One band of an equalizer.
#[derive(Clone, Copy)]
pub struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    s: [Frame; 2],
}

impl Default for Biquad {
    fn default() -> Self {
        Self { b: [1., 0., 0.], a: [0.; 2], s: [[0.; 2]; 2] }
    }
}

pub enum Band {
    Low,
    Mid,
    High,
}

impl Biquad {
    pub fn tune(&mut self, band: Band, hertz: f32, db: f32, rate: f32) {
        let a = 10f32.powf(db / 40.);
        let w = TAU * hertz / rate;
        let (sin, cos) = w.sin_cos();
        let (b, d) = match band {
            Band::Mid => {
                let alpha = sin / (2. * 0.7);
                ([1. + alpha * a, -2. * cos, 1. - alpha * a], [1. + alpha / a, -2. * cos, 1. - alpha / a])
            }
            Band::Low | Band::High => {
                let side = if matches!(band, Band::Low) { 1. } else { -1. };
                let cos = cos * side;
                let q = 2. * a.sqrt() * sin / 2. * std::f32::consts::SQRT_2;
                (
                    [a * ((a + 1.) - (a - 1.) * cos + q), 2. * a * ((a - 1.) - (a + 1.) * cos) * side, a * ((a + 1.) - (a - 1.) * cos - q)],
                    [(a + 1.) + (a - 1.) * cos + q, -2. * ((a - 1.) + (a + 1.) * cos) * side, (a + 1.) + (a - 1.) * cos - q],
                )
            }
        };
        self.b = b.map(|v| v / d[0]);
        self.a = [d[1] / d[0], d[2] / d[0]];
    }

    pub fn run(&mut self, x: Frame) -> Frame {
        let mut out = [0.; 2];
        for c in 0..2 {
            let y = self.b[0] * x[c] + self.s[0][c];
            self.s[0][c] = self.b[1] * x[c] - self.a[0] * y + self.s[1][c];
            self.s[1][c] = self.b[2] * x[c] - self.a[1] * y;
            out[c] = y;
        }
        out
    }
}

/// Attack, decay, sustain, release.
#[derive(Clone, Copy, Default)]
pub struct Shape {
    pub level: f32,
    falling: bool,
    released: bool,
}

#[derive(Clone, Copy, Default)]
pub struct Steps {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}

impl Steps {
    pub fn new(attack: f32, decay: f32, sustain: f32, release: f32, rate: f32) -> Self {
        Self { attack: 1. / (attack.max(0.0005) * rate), decay: fade(decay, rate), sustain, release: fade(release, rate) }
    }
}

impl Shape {
    /// Starts from a level, so a voice that is still heard does not click.
    pub fn from(level: f32) -> Self {
        Self { level, falling: false, released: false }
    }

    pub fn release(&mut self) {
        self.released = true;
    }

    pub fn run(&mut self, s: &Steps) -> f32 {
        if self.released {
            self.level *= s.release;
        } else if self.falling {
            self.level = s.sustain + (self.level - s.sustain) * s.decay;
        } else {
            self.level += s.attack;
            if self.level >= 1. {
                (self.level, self.falling) = (1., true);
            }
        }
        self.level
    }

    /// Nothing can be heard anymore.
    pub fn is_over(&self, s: &Steps) -> bool {
        self.level < 0.0002 && (self.released || (self.falling && s.sustain < 0.0002))
    }
}

/// A reverb of eight delay lines that feed each other.
pub struct Reverb {
    lines: [Vec<f32>; 8],
    at: [usize; 8],
    dull: [f32; 8],
    pre: Vec<f32>,
    pre_at: usize,
    rate: f32,
}

impl Reverb {
    pub fn new(rate: f32) -> Self {
        let line = |ms: f32| vec![0.; (ms * rate / 1000.) as usize + 1];
        Self {
            lines: [31.7, 37.9, 41.3, 47.1, 53.9, 59.3, 67.7, 73.1].map(line),
            at: [0; 8],
            dull: [0.; 8],
            pre: line(14.),
            pre_at: 0,
            rate,
        }
    }

    pub fn run(&mut self, x: Frame, room: f32) -> Frame {
        let seconds = 0.5 + room * room * 7.;
        let dull = 0.25 + 0.3 * (1. - room);
        // A whisper of a constant keeps the numbers out of the slow range near zero.
        let mono = std::mem::replace(&mut self.pre[self.pre_at], (x[0] + x[1]) * 0.5 + 1e-15);
        self.pre_at = (self.pre_at + 1) % self.pre.len();
        let mut out = [0f32; 8];
        for i in 0..8 {
            out[i] = self.lines[i][self.at[i]];
            self.dull[i] += (out[i] - self.dull[i]) * (1. - dull);
        }
        let mut mix = self.dull;
        for half in [1, 2, 4] {
            for i in (0..8).filter(|i| i & half == 0) {
                (mix[i], mix[i + half]) = (mix[i] + mix[i + half], mix[i] - mix[i + half]);
            }
        }
        for i in 0..8 {
            let len = self.lines[i].len();
            // Close to exp for the short range that is needed here.
            let keep = 1. / (1. + 6.9 * len as f32 / (seconds * self.rate));
            let input = if i % 2 == 0 { mono + x[0] * 0.3 } else { mono + x[1] * 0.3 };
            self.lines[i][self.at[i]] = input + mix[i] * 0.353_55 * keep;
            self.at[i] = (self.at[i] + 1) % len;
        }
        [(out[0] - out[2] + out[4] - out[6]) * 0.35, (out[1] - out[3] + out[5] - out[7]) * 0.35]
    }
}

/// An echo that jumps from side to side.
pub struct Echo {
    line: Vec<Frame>,
    at: usize,
    dull: Frame,
    time: f32,
}

impl Echo {
    pub fn new(rate: f32) -> Self {
        Self { line: vec![[0.; 2]; (rate * 3.1) as usize], at: 0, dull: [0.; 2], time: 0. }
    }

    pub fn run(&mut self, x: Frame, samples: f32, repeat: f32) -> Frame {
        let samples = samples.clamp(1., self.line.len() as f32 - 2.);
        self.time = if self.time == 0. { samples } else { self.time + (samples - self.time) * 0.0004 };
        let out = tap(&self.line, self.at, self.time);
        for c in 0..2 {
            self.dull[c] += (out[c] - self.dull[c]) * 0.45;
        }
        self.line[self.at] = [(x[0] + x[1]) * 0.5 + self.dull[1] * repeat, self.dull[0]];
        self.at = (self.at + 1) % self.line.len();
        out
    }
}

/// Reads between two samples of a line, `back` samples before `at`.
pub fn tap(line: &[Frame], at: usize, back: f32) -> Frame {
    let whole = back as usize;
    let part = back - whole as f32;
    let a = line[(at + line.len() - whole) % line.len()];
    let b = line[(at + line.len() - whole - 1) % line.len()];
    [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loudness(mut f: impl FnMut(f32) -> f32, hz: f32) -> f32 {
        let mut sum = 0.;
        for i in 0..9600 {
            let y = f((TAU * hz * i as f32 / 48000.).sin());
            if i > 4800 {
                sum += y * y;
            }
        }
        (sum / 2400.).sqrt()
    }

    #[test]
    fn the_equalizer_changes_its_own_band() {
        for (band, at, inside, outside) in [(Band::Low, 120., 40., 8000.), (Band::Mid, 1000., 1000., 40.), (Band::High, 6000., 15000., 100.)] {
            let mut eq = Biquad::default();
            eq.tune(band, at, 12., 48000.);
            let mut other = eq;
            let (up, same) = (loudness(|x| eq.run([x; 2])[0], inside), loudness(|x| other.run([x; 2])[1], outside));
            assert!((3.3..4.3).contains(&up), "{up}");
            assert!((0.9..1.1).contains(&same), "{same}");
        }
    }

    #[test]
    fn the_filter_keeps_lows_and_drops_highs() {
        let mut f = Svf::default();
        f.tune(500., 0., 48000.);
        let mut g = f;
        assert!(loudness(|x| f.run(x).low, 60.) > 0.9);
        assert!(loudness(|x| g.run(x).low, 8000.) < 0.02);
    }

    #[test]
    fn a_reverb_fades_away() {
        let mut r = Reverb::new(48000.);
        r.run([1.; 2], 1.);
        let tail: Vec<f32> = (0..48000 * 12).map(|_| r.run([0.; 2], 1.)[0].abs()).collect();
        let peak = |part: &[f32]| part.iter().fold(0f32, |a, b| a.max(*b));
        assert!(peak(&tail[..48000]) > 0.01);
        assert!(peak(&tail[48000 * 11..]) < 0.001);
    }
}
