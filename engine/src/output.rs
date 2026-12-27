//! Connects the window to the sound card.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender, channel, sync_channel};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig};

use crate::engine::{Engine, Meters, Msg, Range, Rig, Waste};
use crate::model::{Channel, Project, Sound};
use crate::voice::Shelf;

/// What a rig is built for. Another one is needed when this changes.
fn shape(sound: &Sound) -> String {
    match sound.file() {
        Some(path) => format!("{:?} {}", std::mem::discriminant(sound), path.display()),
        None => format!("{:?}", std::mem::discriminant(sound)),
    }
}

/// The side of the engine that the window holds.
pub struct Studio {
    pub meters: Arc<Meters>,
    pub shelf: Shelf,
    /// Why nothing can be heard.
    pub trouble: Option<String>,
    rate: f32,
    out: Sender<Msg>,
    waste: Receiver<Waste>,
    known: HashMap<u32, String>,
    stream: Option<Stream>,
}

impl Studio {
    /// Without `sound` everything runs, but nothing reaches the speakers.
    pub fn new(sound: bool) -> Self {
        let (mut studio, engine) = Self::parts(48000.);
        if sound {
            studio.open();
        } else {
            std::thread::spawn(move || silence(engine));
        }
        studio
    }

    fn parts(rate: f32) -> (Self, Engine) {
        let ((out, inbox), (bin, waste), meters) = (channel(), sync_channel(1024), Arc::new(Meters::default()));
        let engine = Engine::new(rate, meters.clone(), Some(inbox), Some(bin));
        (Self { meters, shelf: Shelf::default(), trouble: None, rate, out, waste, known: HashMap::new(), stream: None }, engine)
    }

    fn open(&mut self) {
        let result = (|| {
            let device = cpal::default_host().default_output_device().ok_or("No speakers or headphones were found.")?;
            let config = device.default_output_config().map_err(|e| e.to_string())?;
            let (mut next, engine) = Self::parts(config.sample_rate() as f32);
            let format = config.sample_format();
            let config: StreamConfig = config.into();
            let stream = match format {
                SampleFormat::F32 => start::<f32>(&device, config, engine),
                SampleFormat::I16 => start::<i16>(&device, config, engine),
                SampleFormat::I32 => start::<i32>(&device, config, engine),
                SampleFormat::U16 => start::<u16>(&device, config, engine),
                other => Err(format!("The sound card wants {other}, which Euterpe does not know.")),
            }?;
            next.stream = Some(stream);
            Ok::<_, String>(next)
        })();
        match result {
            Ok(next) => {
                let shelf = std::mem::take(&mut self.shelf);
                *self = next;
                self.shelf = shelf;
            }
            Err(e) => self.trouble = Some(e),
        }
    }

    /// The speakers changed or went away, and the sound has to be opened again.
    pub fn is_lost(&self) -> bool {
        self.meters.lost.load(Relaxed)
    }

    /// Opens the sound again. The project has to be sent once more after this.
    pub fn reopen(&mut self) {
        self.meters.lost.store(false, Relaxed);
        self.stream = None;
        self.open();
    }

    pub fn send(&mut self, msg: Msg) {
        // Whatever the engine is done with is freed here.
        while self.waste.try_recv().is_ok() {}
        let _ = self.out.send(msg);
    }

    /// Hands over the project, with new instruments where it has some.
    pub fn update(&mut self, project: &Project) {
        self.known.retain(|id, _| project.channel(*id).is_some());
        let mut fresh = Vec::new();
        for c in &project.channels {
            let now = shape(&c.sound);
            if self.known.get(&c.id) != Some(&now) {
                fresh.push(Box::new(Rig::new(c, self.rate, &mut self.shelf)));
                self.known.insert(c.id, now);
            }
        }
        self.send(Msg::Project(Arc::new(project.clone()), fresh));
    }

    /// Lets a sound be heard that is not in the project.
    pub fn try_out(&mut self, channel: Channel, key: u8) {
        let rig = Box::new(Rig::new(&channel, self.rate, &mut self.shelf));
        self.send(Msg::Try(rig, Arc::new(channel), key));
    }

    pub fn play(&mut self, range: Range) {
        self.send(Msg::Play(range));
    }
}

/// Keeps the time without a sound card, for tests of the window.
fn silence(mut engine: Engine) {
    let mut part = [[0f32; 2]; 480];
    loop {
        engine.process(&mut part);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn start<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: StreamConfig, mut engine: Engine) -> Result<Stream, String> {
    let (channels, meters) = (config.channels.max(1) as usize, engine.meters());
    let mut buf = vec![[0f32; 2]; 8192];
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                for part in data.chunks_mut(channels * 8192) {
                    let n = part.len() / channels;
                    buf[..n].fill([0.; 2]);
                    engine.process(&mut buf[..n]);
                    for (out, x) in part.chunks_mut(channels).zip(&buf) {
                        for (c, out) in out.iter_mut().enumerate() {
                            *out = T::from_sample(match (channels, c) {
                                (1, _) => (x[0] + x[1]) * 0.5,
                                (_, 0 | 1) => x[c],
                                _ => 0.,
                            });
                        }
                    }
                }
            },
            move |e: cpal::Error| {
                if !matches!(e.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied) {
                    meters.lost.store(true, Relaxed);
                }
            },
            None,
        )
        .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{preset, starter};

    #[test]
    fn only_new_instruments_are_built() {
        let (mut studio, mut engine) = Studio::parts(48000.);
        let mut p = starter();
        studio.update(&p);
        assert_eq!(studio.known.len(), p.channels.len());
        let drain = |studio: &mut Studio, engine: &mut Engine| {
            engine.process(&mut [[0.; 2]; 64]);
            studio.waste.try_iter().filter(|w| matches!(w, Waste::Rig(_))).count()
        };
        assert_eq!(drain(&mut studio, &mut engine), 0);
        p.channels[0].strip.volume = 0.1;
        studio.update(&p);
        assert_eq!(drain(&mut studio, &mut engine), 0);
        p.channels[0].sound = preset("Harp").sound.clone();
        p.channels.pop();
        studio.update(&p);
        assert_eq!(drain(&mut studio, &mut engine), 2);
    }

    /// Needs a sound card, so it only runs when asked for. It plays with the volume at zero.
    #[test]
    #[ignore]
    fn the_sound_card_pulls_the_song_along() {
        let mut studio = Studio::new(true);
        assert_eq!(studio.trouble, None);
        let mut p = crate::demo::project();
        p.master.volume = 0.;
        studio.update(&p);
        studio.play(Range::Song);
        let mut last = (std::time::Instant::now(), 0.);
        let speeds: Vec<f64> = (0..6)
            .map(|_| {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let now = (std::time::Instant::now(), studio.meters.place() as f64);
                let speed = (now.1 - last.1) / (now.0 - last.0).as_secs_f64();
                last = now;
                speed
            })
            .collect();
        // 112 beats a minute with 96 ticks each are 179 ticks in a second. The card may need a moment to start.
        assert!(speeds[2..].iter().all(|s| (160. ..200.).contains(s)), "{speeds:?} at {} Hz", studio.rate);
        assert!(!studio.is_lost());
    }
}
