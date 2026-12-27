//! What a project is made of. Everything here is plain data that is saved to the disk.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Ticks in a quarter note.
pub const PPQ: u32 = 96;
/// Ticks in a sixteenth, one step of the step sequencer.
pub const STEP: u32 = PPQ / 4;
/// Ticks in a bar.
pub const BAR: u32 = PPQ * 4;
/// The key at which drums and samples sound as they are.
pub const ROOT: u8 = 60;

/// How a knob moves through its range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Even,
    /// More room for the low end, for times and frequencies.
    Low,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unit {
    Percent,
    /// From left to right, or from less to more, with a middle.
    Around,
    Hertz,
    Seconds,
    Semitones,
    Decibels,
    Count,
}

#[derive(Clone, Copy, Debug)]
pub struct Knob {
    pub name: &'static str,
    pub group: &'static str,
    pub min: f32,
    pub max: f32,
    pub curve: Curve,
    pub unit: Unit,
}

impl Knob {
    /// Where the knob stands for a value, from 0 to 1.
    pub fn place(&self, value: f32) -> f32 {
        let part = ((value - self.min) / (self.max - self.min)).clamp(0., 1.);
        if self.curve == Curve::Low { part.cbrt() } else { part }
    }

    pub fn value(&self, place: f32) -> f32 {
        let place = place.clamp(0., 1.);
        let part = if self.curve == Curve::Low { place.powi(3) } else { place };
        let value = self.min + part * (self.max - self.min);
        if matches!(self.unit, Unit::Semitones | Unit::Count) { value.round() } else { value }
    }

    pub fn text(&self, value: f32) -> String {
        match self.unit {
            Unit::Percent => format!("{:.0}%", value * 100.),
            Unit::Around if value.abs() < 0.005 => "0".into(),
            Unit::Around => format!("{:+.0}", value * 100.),
            Unit::Hertz if value >= 1000. => format!("{:.1} kHz", value / 1000.),
            Unit::Hertz if value < 20. => format!("{value:.1} Hz"),
            Unit::Hertz => format!("{value:.0} Hz"),
            Unit::Seconds if value < 1. => format!("{:.0} ms", value * 1000.),
            Unit::Seconds => format!("{value:.2} s"),
            Unit::Semitones => format!("{value:+.0} st"),
            Unit::Decibels => format!("{value:+.1} dB"),
            Unit::Count => format!("{value:.0}"),
        }
    }
}

/// Something with knobs.
pub trait Knobs {
    fn knobs(&self) -> &'static [Knob];
    fn get(&self, knob: usize) -> f32;
    fn set(&mut self, knob: usize, value: f32);
}

macro_rules! knobs {
    ($(#[$meta:meta])* $name:ident { $($(#[$fmeta:meta])* $field:ident: $label:literal, $group:literal, $min:literal..$max:literal, $curve:ident, $unit:ident, $default:literal;)* }
     $({ $($extra:ident: $type:ty = $value:expr;)* })?) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default)]
        pub struct $name { $($(#[$fmeta])* pub $field: f32,)* $($(pub $extra: $type,)*)? }

        impl Default for $name {
            fn default() -> Self {
                Self { $($field: $default,)* $($($extra: $value,)*)? }
            }
        }

        impl Knobs for $name {
            fn knobs(&self) -> &'static [Knob] {
                &[$(Knob { name: $label, group: $group, min: $min, max: $max, curve: Curve::$curve, unit: Unit::$unit }),*]
            }
            fn get(&self, knob: usize) -> f32 {
                [$(self.$field),*].get(knob).copied().unwrap_or(0.)
            }
            fn set(&mut self, knob: usize, value: f32) {
                let Some(k) = self.knobs().get(knob) else { return };
                let value = value.clamp(k.min, k.max);
                if let Some(field) = [$(&mut self.$field),*].into_iter().nth(knob) {
                    *field = value;
                }
            }
        }

        impl $name {
            /// Brings values from a file back into the range of their knobs.
            fn tame(&mut self) {
                let whole = Self::default();
                for i in 0..self.knobs().len() {
                    let value = self.get(i);
                    self.set(i, if value.is_finite() { value } else { whole.get(i) });
                }
            }
        }
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wave {
    Sine,
    Triangle,
    #[default]
    Saw,
    Square,
    Organ,
}

impl Wave {
    pub const ALL: [Wave; 5] = [Wave::Sine, Wave::Triangle, Wave::Saw, Wave::Square, Wave::Organ];

    pub fn name(self) -> &'static str {
        ["Sine", "Triangle", "Saw", "Square", "Organ"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DrumKind {
    #[default]
    Kick,
    Snare,
    Clap,
    Hat,
    Rim,
    Tom,
    Cowbell,
    Shaker,
    Cymbal,
}

/// The material that a struck sound is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Body {
    #[default]
    Piano,
    Wood,
    Metal,
    Glass,
}

impl Body {
    pub const ALL: [Body; 4] = [Body::Piano, Body::Wood, Body::Metal, Body::Glass];

    pub fn name(self) -> &'static str {
        ["Piano", "Wood", "Metal", "Glass"][self as usize]
    }
}

knobs!(Synth {
    blend: "Blend", "Waves", 0.0..1.0, Even, Percent, 0.0;
    pitch: "Pitch 2", "Waves", -24.0..24.0, Even, Semitones, 0.0;
    voices: "Voices", "Waves", 1.0..7.0, Even, Count, 1.0;
    spread: "Spread", "Waves", 0.0..1.0, Even, Percent, 0.2;
    sub: "Sub", "Waves", 0.0..1.0, Even, Percent, 0.0;
    noise: "Noise", "Waves", 0.0..1.0, Even, Percent, 0.0;
    fm: "FM", "Waves", 0.0..1.0, Even, Percent, 0.0;
    cutoff: "Cutoff", "Filter", 40.0..18000.0, Low, Hertz, 18000.0;
    edge: "Resonance", "Filter", 0.0..1.0, Even, Percent, 0.1;
    sweep: "Sweep", "Filter", -1.0..1.0, Even, Around, 0.0;
    fall: "Sweep time", "Filter", 0.01..4.0, Low, Seconds, 0.3;
    attack: "Attack", "Shape", 0.001..4.0, Low, Seconds, 0.003;
    decay: "Decay", "Shape", 0.01..6.0, Low, Seconds, 0.4;
    sustain: "Sustain", "Shape", 0.0..1.0, Even, Percent, 0.7;
    release: "Release", "Shape", 0.005..6.0, Low, Seconds, 0.15;
    rate: "Speed", "Motion", 0.05..20.0, Low, Hertz, 5.0;
    vibrato: "Vibrato", "Motion", 0.0..1.0, Even, Percent, 0.0;
    wobble: "Wobble", "Motion", 0.0..1.0, Even, Percent, 0.0;
    glide: "Glide", "Motion", 0.0..0.5, Low, Seconds, 0.0;
} { one: Wave = Wave::Saw; two: Wave = Wave::Saw; mono: bool = false; });

knobs!(Drum {
    tune: "Tune", "Drum", -24.0..24.0, Even, Semitones, 0.0;
    decay: "Length", "Drum", 0.02..3.0, Low, Seconds, 0.3;
    tone: "Tone", "Drum", 0.0..1.0, Even, Percent, 0.5;
    snap: "Snap", "Drum", 0.0..1.0, Even, Percent, 0.5;
} { kind: DrumKind = DrumKind::Kick; });

knobs!(Pluck {
    tone: "Brightness", "String", 0.0..1.0, Even, Percent, 0.6;
    decay: "Ring", "String", 0.1..12.0, Low, Seconds, 3.0;
    place: "Pick place", "String", 0.02..0.5, Even, Percent, 0.2;
    damp: "Release", "String", 0.01..3.0, Low, Seconds, 0.15;
    body: "Body", "String", 0.0..1.0, Even, Percent, 0.3;
});

knobs!(Struck {
    tone: "Brightness", "Touch", 0.0..1.0, Even, Percent, 0.5;
    decay: "Ring", "Touch", 0.05..12.0, Low, Seconds, 4.0;
    hammer: "Hammer", "Touch", 0.0..1.0, Even, Percent, 0.3;
    release: "Release", "Touch", 0.01..4.0, Low, Seconds, 0.2;
    tremolo: "Tremolo", "Touch", 0.0..1.0, Even, Percent, 0.0;
} { body: Body = Body::Piano; });

knobs!(Sample {
    tune: "Tune", "Sample", -24.0..24.0, Even, Semitones, 0.0;
    start: "Start", "Sample", 0.0..1.0, Even, Percent, 0.0;
    end: "End", "Sample", 0.0..1.0, Even, Percent, 1.0;
    attack: "Attack", "Sample", 0.001..2.0, Low, Seconds, 0.001;
    release: "Release", "Sample", 0.005..4.0, Low, Seconds, 0.05;
} { path: PathBuf = PathBuf::new(); whole: bool = true; reverse: bool = false; });

knobs!(Font {
    tune: "Tune", "Instrument", -24.0..24.0, Even, Semitones, 0.0;
    level: "Level", "Instrument", 0.0..2.0, Even, Percent, 1.0;
} { path: PathBuf = PathBuf::new(); bank: i32 = 0; program: i32 = 0; });

knobs!(
/// One strip of the mixer. Every sound has its own.
Strip {
    volume: "Volume", "Level", 0.0..1.5, Even, Percent, 0.8;
    pan: "Pan", "Level", -1.0..1.0, Even, Around, 0.0;
    low: "Low", "EQ", -18.0..18.0, Even, Decibels, 0.0;
    mid: "Mid", "EQ", -18.0..18.0, Even, Decibels, 0.0;
    high: "High", "EQ", -18.0..18.0, Even, Decibels, 0.0;
    filter: "Filter", "EQ", -1.0..1.0, Even, Around, 0.0;
    drive: "Drive", "Color", 0.0..1.0, Even, Percent, 0.0;
    squash: "Compress", "Color", 0.0..1.0, Even, Percent, 0.0;
    chorus: "Chorus", "Color", 0.0..1.0, Even, Percent, 0.0;
    delay: "Delay", "Space", 0.0..1.0, Even, Percent, 0.0;
    reverb: "Reverb", "Space", 0.0..1.0, Even, Percent, 0.0;
    duck: "Duck", "Space", 0.0..1.0, Even, Percent, 0.0;
} { mute: bool = false; solo: bool = false; });

knobs!(
/// What happens to the whole song.
Master {
    volume: "Volume", "Master", 0.0..1.5, Even, Percent, 0.9;
    glue: "Glue", "Master", 0.0..1.0, Even, Percent, 0.2;
    room: "Room size", "Reverb", 0.0..1.0, Even, Percent, 0.6;
    echo: "Echo time", "Delay", 1.0..8.0, Even, Count, 3.0;
    repeat: "Repeats", "Delay", 0.0..0.9, Even, Percent, 0.4;
});

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Sound {
    Synth(Synth),
    Drum(Drum),
    Pluck(Pluck),
    Struck(Struck),
    Sample(Sample),
    Font(Font),
}

impl Sound {
    fn tame(&mut self) {
        match self {
            Sound::Synth(s) => s.tame(),
            Sound::Drum(s) => s.tame(),
            Sound::Pluck(s) => s.tame(),
            Sound::Struck(s) => s.tame(),
            Sound::Sample(s) => s.tame(),
            Sound::Font(s) => s.tame(),
        }
    }

    pub fn inner(&self) -> &dyn Knobs {
        match self {
            Sound::Synth(s) => s,
            Sound::Drum(s) => s,
            Sound::Pluck(s) => s,
            Sound::Struck(s) => s,
            Sound::Sample(s) => s,
            Sound::Font(s) => s,
        }
    }

    pub fn inner_mut(&mut self) -> &mut dyn Knobs {
        match self {
            Sound::Synth(s) => s,
            Sound::Drum(s) => s,
            Sound::Pluck(s) => s,
            Sound::Struck(s) => s,
            Sound::Sample(s) => s,
            Sound::Font(s) => s,
        }
    }

    /// Played in steps rather than in keys.
    pub fn is_drum(&self) -> bool {
        matches!(self, Sound::Drum(_)) || matches!(self, Sound::Sample(s) if s.whole)
    }

    /// The file that the sound needs.
    pub fn file(&self) -> Option<&PathBuf> {
        match self {
            Sound::Sample(Sample { path, .. }) | Sound::Font(Font { path, .. }) => Some(path),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub at: u32,
    pub len: u32,
    pub key: u8,
    pub vel: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Channel {
    pub id: u32,
    pub name: String,
    pub color: u8,
    pub sound: Sound,
    #[serde(default)]
    pub strip: Strip,
    /// Its notes push down the strips that have Duck turned up.
    #[serde(default)]
    pub pumps: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pattern {
    pub id: u32,
    pub name: String,
    pub color: u8,
    pub bars: u32,
    /// The notes of every channel, by its id.
    pub notes: BTreeMap<u32, Vec<Note>>,
}

impl Pattern {
    pub fn len(&self) -> u32 {
        self.bars.max(1) * BAR
    }

    pub fn is_empty(&self) -> bool {
        self.notes.values().all(Vec::is_empty)
    }

    pub fn of(&self, channel: u32) -> &[Note] {
        self.notes.get(&channel).map_or(&[], Vec::as_slice)
    }
}

/// A pattern placed in the song. It repeats until its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    pub pattern: u32,
    pub bar: u32,
    pub bars: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub bpm: f32,
    pub swing: f32,
    /// The key and the scale that the piano roll shows.
    pub key: u8,
    pub scale: usize,
    pub channels: Vec<Channel>,
    pub patterns: Vec<Pattern>,
    pub clips: Vec<Clip>,
    #[serde(default)]
    pub master: Master,
}

pub const SCALES: [(&str, &[u8]); 8] = [
    ("All keys", &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
    ("Major", &[0, 2, 4, 5, 7, 9, 11]),
    ("Minor", &[0, 2, 3, 5, 7, 8, 10]),
    ("Harmonic minor", &[0, 2, 3, 5, 7, 8, 11]),
    ("Dorian", &[0, 2, 3, 5, 7, 9, 10]),
    ("Phrygian", &[0, 1, 3, 5, 7, 8, 10]),
    ("Pentatonic", &[0, 3, 5, 7, 10]),
    ("Blues", &[0, 3, 5, 6, 7, 10]),
];

pub const KEYS: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

pub fn key_name(key: u8) -> String {
    format!("{}{}", KEYS[key as usize % 12], key as i32 / 12 - 1)
}

impl Default for Project {
    fn default() -> Self {
        Self {
            version: 1,
            name: "Untitled".into(),
            bpm: 120.,
            swing: 0.,
            key: 0,
            scale: 0,
            channels: Vec::new(),
            patterns: vec![Pattern { id: 1, name: "Pattern 1".into(), color: 0, bars: 1, notes: BTreeMap::new() }],
            clips: Vec::new(),
            master: Master::default(),
        }
    }
}

impl Project {
    pub fn channel(&self, id: u32) -> Option<&Channel> {
        self.channels.iter().find(|c| c.id == id)
    }

    pub fn channel_mut(&mut self, id: u32) -> Option<&mut Channel> {
        self.channels.iter_mut().find(|c| c.id == id)
    }

    pub fn pattern(&self, id: u32) -> Option<&Pattern> {
        self.patterns.iter().find(|p| p.id == id)
    }

    pub fn pattern_mut(&mut self, id: u32) -> Option<&mut Pattern> {
        self.patterns.iter_mut().find(|p| p.id == id)
    }

    /// An id that nothing in the project uses.
    pub fn fresh_id(&self) -> u32 {
        self.channels.iter().map(|c| c.id).chain(self.patterns.iter().map(|p| p.id)).max().unwrap_or(0) + 1
    }

    /// The length of the song in bars.
    pub fn bars(&self) -> u32 {
        self.clips.iter().map(|c| c.bar + c.bars).max().unwrap_or(0)
    }

    pub fn in_scale(&self, key: u8) -> bool {
        SCALES[self.scale.min(SCALES.len() - 1)].1.contains(&((key + 12 - self.key % 12) % 12))
    }

    /// Puts a pattern on bars of the song, over what it already has there.
    pub fn place(&mut self, pattern: u32, bar: u32, bars: u32) {
        self.clear(pattern, bar, bars);
        self.clips.push(Clip { pattern, bar, bars: bars.max(1) });
    }

    /// Frees bars of a pattern. A clip that is only partly there keeps the rest.
    pub fn clear(&mut self, pattern: u32, bar: u32, bars: u32) {
        let end = bar + bars.max(1);
        let mut kept = Vec::with_capacity(self.clips.len() + 1);
        for clip in self.clips.drain(..) {
            let last = clip.bar + clip.bars;
            if clip.pattern != pattern || last <= bar || clip.bar >= end {
                kept.push(clip);
                continue;
            }
            if clip.bar < bar {
                kept.push(Clip { bars: bar - clip.bar, ..clip });
            }
            if last > end {
                kept.push(Clip { bar: end, bars: last - end, ..clip });
            }
        }
        self.clips = kept;
    }

    /// Reads a project and repairs what a damaged file could get wrong.
    pub fn read(text: &str) -> Result<Self, String> {
        let mut project: Project = serde_json::from_str(text).map_err(|e| format!("This is not a Euterpe project: {e}"))?;
        if project.version > 1 {
            return Err("This project was made with a newer version of Euterpe.".into());
        }
        project.bpm = if project.bpm.is_finite() { project.bpm.clamp(40., 240.) } else { 120. };
        project.swing = if project.swing.is_finite() { project.swing.clamp(0., 1.) } else { 0. };
        project.key %= 12;
        project.scale = project.scale.min(SCALES.len() - 1);
        project.master.tame();
        for channel in &mut project.channels {
            channel.sound.tame();
            channel.strip.tame();
        }
        for pattern in &mut project.patterns {
            pattern.bars = pattern.bars.clamp(1, 64);
            let len = pattern.len();
            for notes in pattern.notes.values_mut() {
                notes.retain(|n| n.at < len && n.key < 128 && n.vel.is_finite());
                notes.iter_mut().for_each(|n| (n.len, n.vel) = (n.len.clamp(1, len), n.vel.clamp(0., 1.)));
            }
        }
        if project.patterns.is_empty() {
            project.patterns = Project::default().patterns;
        }
        let known: Vec<u32> = project.patterns.iter().map(|p| p.id).collect();
        project.clips.retain(|c| known.contains(&c.pattern) && c.bars > 0 && c.bar < 10_000 && c.bars < 10_000);
        Ok(project)
    }

    pub fn write(&self) -> String {
        serde_json::to_string_pretty(self).expect("a project is plain data")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knobs_go_there_and_back() {
        for (knobs, value) in [(Synth::default().knobs(), 0.37), (Strip::default().knobs(), 0.8)] {
            for knob in knobs.iter().filter(|k| !matches!(k.unit, Unit::Semitones | Unit::Count)) {
                assert!((knob.place(knob.value(value)) - value).abs() < 1e-3, "{}", knob.name);
            }
        }
    }

    #[test]
    fn clearing_the_middle_of_a_clip_leaves_both_ends() {
        let mut p = Project::default();
        p.place(1, 0, 8);
        p.clear(1, 3, 2);
        assert_eq!(p.clips, [Clip { pattern: 1, bar: 0, bars: 3 }, Clip { pattern: 1, bar: 5, bars: 3 }]);
        p.place(1, 2, 4);
        assert_eq!(p.clips.iter().map(|c| c.bars).sum::<u32>(), 8);
    }

    #[test]
    fn a_damaged_project_is_repaired_or_refused() {
        let mut p = Project::default();
        p.bpm = 9000.;
        p.clips.push(Clip { pattern: 77, bar: 0, bars: 1 });
        p.patterns[0].notes.insert(5, vec![Note { at: 99_999, len: 1, key: 60, vel: 1. }]);
        let read = Project::read(&p.write()).unwrap();
        assert_eq!((read.bpm, read.clips.len(), read.patterns[0].of(5).len()), (240., 0, 0));
        assert!(Project::read("{}").is_err());
    }
}
