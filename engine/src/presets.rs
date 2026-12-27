//! The sounds that Euterpe brings along. All of them are computed, none is a recording.

use std::sync::LazyLock;

use crate::model::*;

pub const GROUPS: [&str; 9] = ["Drums", "Bass", "Keys", "Guitars", "Bells", "Leads", "Pads", "Strings and brass", "Effects"];

#[derive(Clone, Debug)]
pub struct Preset {
    pub name: &'static str,
    pub group: &'static str,
    pub color: u8,
    pub sound: Sound,
    pub strip: Strip,
    pub pumps: bool,
    /// A key that shows the sound well.
    pub key: u8,
}

impl Preset {
    pub fn channel(&self, id: u32) -> Channel {
        Channel { id, name: self.name.into(), color: self.color, sound: self.sound.clone(), strip: self.strip.clone(), pumps: self.pumps }
    }
}

static ALL: LazyLock<Vec<Preset>> = LazyLock::new(build);

pub fn presets() -> &'static [Preset] {
    &ALL
}

/// A preset by its name. The first one when there is none.
pub fn preset(name: &str) -> &'static Preset {
    ALL.iter().find(|p| p.name == name).unwrap_or(&ALL[0])
}

/// The channels of a new project.
pub fn starter() -> Project {
    let mut p = Project::default();
    p.channels = ["Kick", "Clap", "Closed hat", "Finger bass", "Electric piano"].iter().zip(2..).map(|(name, id)| preset(name).channel(id)).collect();
    p
}

fn build() -> Vec<Preset> {
    let mut all = Vec::new();
    let mut add = |group: &'static str, name: &'static str, color: u8, key: u8, sound: Sound, strip: Strip| {
        let pumps = matches!(&sound, Sound::Drum(d) if d.kind == DrumKind::Kick);
        all.push(Preset { name, group, color, sound, strip, pumps, key });
    };
    let level = |volume: f32| Strip { volume, ..Strip::default() };
    let wide = |volume: f32, chorus: f32, delay: f32, reverb: f32| Strip { volume, chorus, delay, reverb, ..Strip::default() };

    let drum = |kind, tune, decay, tone, snap| Sound::Drum(Drum { kind, tune, decay, tone, snap });
    use DrumKind::*;
    add("Drums", "Kick", 0, 60, drum(Kick, 0., 0.75, 0.35, 0.5), level(0.85));
    add("Drums", "Deep kick", 0, 60, drum(Kick, -4., 1.4, 0.2, 0.35), level(0.85));
    add("Drums", "Hard kick", 0, 60, drum(Kick, 2., 0.6, 0.95, 0.9), level(0.8));
    add("Drums", "Snare", 1, 60, drum(Snare, 0., 0.45, 0.5, 0.6), level(0.75));
    add("Drums", "Tight snare", 1, 60, drum(Snare, 4., 0.22, 0.75, 0.85), level(0.72));
    add("Drums", "Dusty snare", 1, 60, Sound::Drum(Drum { kind: Snare, tune: -3., decay: 0.38, tone: 0.15, snap: 0.35 }), Strip { filter: -0.18, drive: 0.25, ..level(0.75) });
    add("Drums", "Clap", 1, 60, drum(Clap, 0., 0.5, 0.5, 0.5), Strip { reverb: 0.12, ..level(0.75) });
    add("Drums", "Rim", 1, 60, drum(Rim, 0., 0.12, 0.5, 0.6), level(0.7));
    add("Drums", "Closed hat", 2, 60, drum(Hat, 0., 0.13, 0.5, 0.6), level(0.62));
    add("Drums", "Open hat", 2, 60, drum(Hat, 0., 0.9, 0.45, 0.4), level(0.58));
    add("Drums", "Shaker", 2, 60, drum(Shaker, 0., 0.22, 0.5, 0.3), level(0.7));
    add("Drums", "Crash", 2, 60, drum(Cymbal, 0., 3., 0.3, 0.5), Strip { reverb: 0.15, ..level(0.6) });
    add("Drums", "Tom", 3, 60, drum(Tom, 0., 0.8, 0.5, 0.4), level(0.8));
    add("Drums", "Conga", 3, 60, drum(Tom, 12., 0.4, 0.9, 0.7), level(0.75));
    add("Drums", "Cowbell", 3, 60, drum(Cowbell, 0., 0.5, 0.5, 0.6), level(0.7));

    let synth = Synth::default();
    let s = |s: Synth| Sound::Synth(s);
    use Wave::*;
    add("Bass", "Finger bass", 4, 40, s(Synth { one: Triangle, two: Saw, blend: 0.3, sub: 0.35, cutoff: 500., sweep: 0.35, fall: 0.25, decay: 1.4, sustain: 0.45, release: 0.09, ..synth.clone() }), level(0.88));
    add("Bass", "808", 4, 36, s(Synth { one: Sine, two: Sine, sub: 0.15, fm: 0.12, pitch: 12., fall: 0.09, sweep: 1., attack: 0.002, decay: 3., sustain: 0.2, release: 0.3, glide: 0.06, mono: true, ..synth.clone() }), Strip { drive: 0.35, ..level(0.9) });
    add("Bass", "Acid bass", 4, 40, s(Synth { one: Saw, cutoff: 260., edge: 0.82, sweep: 0.65, fall: 0.28, decay: 0.6, sustain: 0.6, release: 0.06, glide: 0.07, mono: true, ..synth.clone() }), Strip { drive: 0.3, ..level(0.8) });
    add("Bass", "Reese", 4, 38, s(Synth { one: Saw, two: Saw, blend: 0.5, voices: 3., spread: 0.55, sub: 0.4, cutoff: 700., sustain: 1., release: 0.12, ..synth.clone() }), level(0.85));
    add("Bass", "Wobble bass", 4, 38, s(Synth { one: Square, two: Saw, blend: 0.5, sub: 0.4, cutoff: 500., edge: 0.5, wobble: 0.8, rate: 4., sustain: 1., release: 0.1, mono: true, ..synth.clone() }), Strip { drive: 0.4, ..level(0.8) });
    add("Bass", "Pluck bass", 4, 40, Sound::Pluck(Pluck { tone: 0.4, decay: 3.5, place: 0.25, damp: 0.08, body: 0.9 }), level(0.95));

    let hit = |body, tone, decay, hammer, release, tremolo| Sound::Struck(Struck { body, tone, decay, hammer, release, tremolo });
    add("Keys", "Grand piano", 5, 60, hit(Body::Piano, 0.5, 6., 0.3, 0.2, 0.), wide(0.85, 0., 0., 0.12));
    add("Keys", "Felt piano", 5, 60, hit(Body::Piano, 0.12, 4., 0.7, 0.3, 0.), wide(1., 0.1, 0., 0.25));
    add("Keys", "Electric piano", 5, 60, s(Synth { one: Sine, two: Sine, pitch: 0., fm: 0.32, sweep: 0.2, fall: 0.9, decay: 2.8, sustain: 0.08, release: 0.25, ..synth.clone() }), wide(0.88, 0.45, 0., 0.12));
    add("Keys", "Glass keys", 5, 60, s(Synth { one: Sine, two: Sine, pitch: 24., fm: 0.28, sweep: 0.1, fall: 0.35, decay: 2.2, sustain: 0.1, release: 0.4, ..synth.clone() }), wide(0.85, 0.3, 0., 0.2));
    add("Keys", "Organ", 5, 60, s(Synth { one: Organ, vibrato: 0.12, rate: 6., sustain: 1., attack: 0.006, release: 0.06, ..synth.clone() }), wide(0.75, 0.35, 0., 0.12));
    add("Keys", "House keys", 5, 60, s(Synth { one: Square, two: Organ, blend: 0.4, cutoff: 1800., sweep: 0.3, fall: 0.2, decay: 0.5, sustain: 0.25, release: 0.12, ..synth.clone() }), wide(0.75, 0.15, 0., 0.15));

    let string = |tone, decay, place, damp, body| Sound::Pluck(Pluck { tone, decay, place, damp, body });
    add("Guitars", "Nylon guitar", 6, 60, string(0.45, 3., 0.28, 0.2, 0.5), wide(0.9, 0., 0., 0.12));
    add("Guitars", "Steel guitar", 6, 60, string(0.85, 5., 0.15, 0.2, 0.3), wide(0.85, 0.1, 0., 0.12));
    add("Guitars", "Muted guitar", 6, 60, string(0.5, 0.45, 0.12, 0.05, 0.4), wide(1., 0., 0.12, 0.08));
    add("Guitars", "Drive guitar", 6, 52, string(0.8, 9., 0.12, 0.08, 0.2), Strip { drive: 0.9, filter: -0.22, reverb: 0.1, ..level(0.7) });
    add("Guitars", "Harp", 6, 67, string(0.6, 7., 0.45, 1.2, 0.2), wide(0.9, 0., 0., 0.3));

    add("Bells", "Marimba", 7, 64, hit(Body::Wood, 0.6, 1.1, 0.4, 0.5, 0.), wide(0.9, 0., 0., 0.12));
    add("Bells", "Kalimba", 7, 72, hit(Body::Metal, 0.35, 1.6, 0.6, 0.6, 0.), wide(0.9, 0., 0.1, 0.2));
    add("Bells", "Vibraphone", 7, 65, hit(Body::Metal, 0.3, 6., 0.1, 0.5, 0.6), wide(0.85, 0., 0., 0.2));
    add("Bells", "Music box", 7, 79, hit(Body::Metal, 0.9, 2.5, 0.2, 1.5, 0.), wide(0.85, 0., 0., 0.3));
    add("Bells", "Glass bells", 7, 72, hit(Body::Glass, 0.7, 5., 0.05, 2., 0.), wide(0.85, 0., 0.15, 0.4));

    add("Leads", "Soft lead", 8, 67, s(Synth { one: Triangle, vibrato: 0.2, attack: 0.015, sustain: 0.85, release: 0.15, glide: 0.04, ..synth.clone() }), wide(0.8, 0.1, 0.25, 0.15));
    add("Leads", "Super saw", 8, 64, s(Synth { voices: 7., spread: 0.65, cutoff: 9000., attack: 0.005, sustain: 0.85, release: 0.25, ..synth.clone() }), wide(0.75, 0., 0.15, 0.2));
    add("Leads", "Square lead", 8, 67, s(Synth { one: Square, two: Square, blend: 0.3, pitch: 12., cutoff: 5000., vibrato: 0.18, sustain: 0.8, ..synth.clone() }), wide(0.7, 0., 0.25, 0.1));
    add("Leads", "Chip", 8, 72, s(Synth { one: Square, decay: 0.25, sustain: 0.35, release: 0.03, ..synth.clone() }), level(0.7));
    add("Leads", "Trance pluck", 8, 67, s(Synth { voices: 5., spread: 0.5, cutoff: 900., sweep: 0.6, fall: 0.18, decay: 0.45, sustain: 0.05, release: 0.25, ..synth.clone() }), wide(0.85, 0., 0.35, 0.25));
    add("Leads", "Flute", 8, 72, s(Synth { one: Sine, two: Triangle, blend: 0.4, noise: 0.12, cutoff: 3000., attack: 0.06, sustain: 0.9, release: 0.12, vibrato: 0.2, ..synth.clone() }), wide(0.85, 0., 0.1, 0.3));

    add("Pads", "Warm pad", 9, 60, s(Synth { voices: 5., spread: 0.5, cutoff: 1100., attack: 0.5, sustain: 0.9, release: 1.2, ..synth.clone() }), wide(0.8, 0.3, 0., 0.4));
    add("Pads", "Air pad", 9, 64, s(Synth { one: Triangle, two: Sine, blend: 0.4, pitch: 12., voices: 5., spread: 0.6, noise: 0.15, attack: 0.8, sustain: 0.9, release: 1.8, ..synth.clone() }), wide(0.85, 0.4, 0.1, 0.55));
    add("Pads", "Moving pad", 9, 57, s(Synth { voices: 5., spread: 0.6, cutoff: 900., edge: 0.35, wobble: 0.45, rate: 0.2, attack: 0.6, sustain: 0.9, release: 1.4, ..synth.clone() }), wide(0.8, 0.2, 0.1, 0.4));
    add("Pads", "Choir", 9, 60, s(Synth { one: Triangle, two: Organ, blend: 0.25, voices: 7., spread: 0.45, cutoff: 1500., edge: 0.3, vibrato: 0.25, rate: 4.6, attack: 0.3, sustain: 0.95, release: 0.7, ..synth.clone() }), wide(0.8, 0.4, 0., 0.5));

    add("Strings and brass", "Strings", 10, 60, s(Synth { voices: 6., spread: 0.42, cutoff: 3200., attack: 0.18, sustain: 0.9, release: 0.45, vibrato: 0.12, rate: 5.4, ..synth.clone() }), wide(0.75, 0.2, 0., 0.35));
    add("Strings and brass", "Short strings", 10, 60, s(Synth { voices: 6., spread: 0.42, cutoff: 3600., attack: 0.02, decay: 0.25, sustain: 0.1, release: 0.2, ..synth.clone() }), wide(0.85, 0.1, 0., 0.35));
    add("Strings and brass", "Brass", 10, 57, s(Synth { voices: 3., spread: 0.25, cutoff: 900., sweep: 0.4, fall: 0.5, attack: 0.05, decay: 0.8, sustain: 0.75, release: 0.15, ..synth.clone() }), wide(0.8, 0., 0., 0.22));
    add("Strings and brass", "Cello", 10, 48, s(Synth { one: Saw, two: Square, blend: 0.2, voices: 2., spread: 0.15, cutoff: 1300., attack: 0.12, sustain: 0.95, release: 0.25, vibrato: 0.22, rate: 5.2, ..synth.clone() }), wide(0.88, 0., 0., 0.3));

    add("Effects", "Riser", 11, 60, s(Synth { one: Saw, voices: 5., spread: 0.7, noise: 0.7, cutoff: 700., wobble: 0.3, rate: 7., attack: 2.5, sustain: 1., release: 0.3, ..synth.clone() }), wide(0.8, 0., 0.2, 0.4));
    add("Effects", "Drop", 11, 48, drum(Kick, -8., 3., 0.6, 0.2), Strip { reverb: 0.35, ..level(0.85) });
    add("Effects", "Laser", 11, 72, s(Synth { one: Square, two: Sine, pitch: 7., fm: 0.8, cutoff: 1200., edge: 0.6, sweep: 0.8, fall: 0.15, decay: 0.3, sustain: 0., release: 0.1, ..synth.clone() }), wide(0.8, 0., 0.3, 0.15));
    add("Effects", "Wind", 11, 60, s(Synth { one: Sine, blend: 1., two: Sine, noise: 1., cutoff: 900., edge: 0.55, wobble: 0.35, rate: 0.3, attack: 1.2, sustain: 1., release: 1.5, ..synth }), wide(0.8, 0., 0., 0.4));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_groups_exist() {
        for (i, p) in ALL.iter().enumerate() {
            assert!(GROUPS.contains(&p.group));
            assert!(ALL[..i].iter().all(|o| o.name != p.name), "{}", p.name);
        }
        assert!(GROUPS.iter().all(|g| ALL.iter().any(|p| p.group == *g)));
    }
}
