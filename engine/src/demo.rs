//! The song that opens with Euterpe for the first time.

use std::collections::BTreeMap;

use crate::model::*;
use crate::presets::preset;

const KICK: u32 = 1;
const CLAP: u32 = 2;
const HAT: u32 = 3;
const OPEN: u32 = 4;
const SHAKER: u32 = 5;
const BASS: u32 = 6;
const KEYS: u32 = 7;
const PAD: u32 = 8;
const GUITAR: u32 = 9;
const BELLS: u32 = 10;

fn steps(line: &str, vel: f32) -> Vec<Note> {
    line.chars()
        .filter(|c| *c != ' ')
        .zip(0..)
        .filter(|(c, _)| *c != '.')
        .map(|(c, i)| Note { at: i * STEP, len: STEP, key: ROOT, vel: if c == 'x' { vel } else { vel * 0.55 } })
        .collect()
}

/// Notes from their start and length in steps, and their key.
fn tune(notes: &[(u32, u32, u8)], vel: f32) -> Vec<Note> {
    notes.iter().map(|(at, len, key)| Note { at: at * STEP, len: len * STEP - 2, key: *key, vel: vel * if at % 4 == 0 { 1. } else { 0.86 } }).collect()
}

pub fn project() -> Project {
    let channels: Vec<Channel> = [
        (KICK, "Kick", 0.86, 0., 0.), (CLAP, "Clap", 0.7, 0., 0.), (HAT, "Closed hat", 0.52, 0.15, 0.), (OPEN, "Open hat", 0.46, 0.15, 0.), (SHAKER, "Shaker", 0.52, -0.3, 0.),
        (BASS, "Finger bass", 0.86, 0., 0.45), (KEYS, "Electric piano", 0.78, 0., 0.35), (PAD, "Warm pad", 0.58, 0., 0.65), (GUITAR, "Muted guitar", 0.72, 0.35, 0.2), (BELLS, "Kalimba", 0.72, -0.15, 0.1),
    ]
    .into_iter()
    .map(|(id, name, volume, pan, duck)| {
        let mut c = preset(name).channel(id);
        (c.strip.volume, c.strip.pan, c.strip.duck) = (volume, pan, duck);
        c
    })
    .collect();

    // F, G, E minor and A minor, each for a bar.
    let chords: [&[u8]; 4] = [&[53, 57, 60, 64], &[55, 59, 62, 64], &[52, 55, 59, 62], &[57, 60, 64, 67]];
    let mut keys = Vec::new();
    let mut pad = Vec::new();
    let mut guitar = Vec::new();
    for (bar, chord) in (0..).zip(chords) {
        for key in chord {
            for (at, len) in [(0, 5), (6, 3), (11, 4)] {
                keys.push((bar * 16 + at, len, *key + 12 * (*key < 55) as u8));
            }
            pad.push((bar * 16, 16, *key));
        }
        for (i, at) in [2, 5, 8, 10, 13].into_iter().enumerate() {
            guitar.push((bar * 16 + at, 1, chord[(i * 2 + 1) % 4] + 12));
        }
    }
    let mut bass = Vec::new();
    for (bar, root) in (0..).zip([41u8, 43, 40, 45]) {
        for (at, len, up) in [(0, 3, 0), (3, 2, 0), (6, 3, 12), (10, 2, 0), (13, 1, 7), (14, 2, 12)] {
            bass.push((bar * 16 + at, len, root + up));
        }
    }
    let melody = [
        (0, 3, 76), (3, 3, 79), (6, 4, 81), (12, 2, 79), (14, 2, 76), (16, 3, 74), (19, 3, 76), (22, 6, 79), (32, 3, 71), (35, 3, 74), (38, 4, 76), (44, 2, 74), (46, 2, 71),
        (48, 6, 72), (54, 2, 74), (56, 4, 76), (60, 4, 69),
    ];

    let pattern = |id: u32, name: &str, color: u8, bars: u32, notes: Vec<(u32, Vec<Note>)>| Pattern { id, name: name.into(), color, bars, notes: BTreeMap::from_iter(notes) };
    let patterns = vec![
        pattern(21, "Beat", 0, 1, vec![
            (KICK, steps("x... x... x... x...", 0.95)), (CLAP, steps(".... x... .... x...", 0.85)),
            (HAT, steps("..x. ..x. ..x. ..xo", 0.8)), (SHAKER, steps("oxoo oxoo oxoo oxoo", 0.6)),
        ]),
        pattern(22, "Fill", 2, 1, vec![(OPEN, steps("..x. ..x. ..x. ..x.", 0.7)), (CLAP, steps(".... .... .... ..ox", 0.8))]),
        pattern(23, "Bass line", 4, 4, vec![(BASS, tune(&bass, 0.9))]),
        pattern(24, "Chords", 5, 4, vec![(KEYS, tune(&keys, 0.68))]),
        pattern(25, "Pad", 9, 4, vec![(PAD, tune(&pad, 0.7))]),
        pattern(26, "Guitar", 6, 4, vec![(GUITAR, tune(&guitar, 0.8))]),
        pattern(27, "Melody", 7, 4, vec![(BELLS, tune(&melody, 0.85))]),
    ];
    let clip = |pattern, bar, bars| Clip { pattern, bar, bars };
    Project {
        name: "First light".into(),
        bpm: 112.,
        swing: 0.18,
        key: 9,
        scale: 2,
        channels,
        patterns,
        clips: vec![
            clip(24, 0, 24), clip(25, 0, 8), clip(25, 12, 16), clip(26, 4, 8), clip(26, 16, 8), clip(21, 4, 8), clip(21, 13, 11), clip(23, 4, 8), clip(23, 12, 12),
            clip(22, 7, 1), clip(22, 11, 1), clip(22, 16, 8), clip(27, 8, 4), clip(27, 16, 12),
        ],
        ..Project::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_is_in_its_own_key_and_survives_saving() {
        let p = project();
        let tuned = p.patterns.iter().flat_map(|q| &q.notes).filter(|(id, _)| !p.channel(**id).unwrap().sound.is_drum());
        assert!(tuned.flat_map(|(_, n)| n).all(|n| p.in_scale(n.key)));
        assert_eq!(Project::read(&p.write()).unwrap(), p);
    }
}
