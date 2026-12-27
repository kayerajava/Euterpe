//! Reading recordings and writing songs.

use std::path::Path;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::TrackType;
use symphonia::core::formats::probe::Hint;
use symphonia::core::io::MediaSourceStream;

use crate::dsp::Frame;
use crate::voice::Tape;

/// Longer recordings are cut, they would fill the memory.
const LONGEST: usize = 48_000 * 60 * 10;

pub fn read_tape(path: &Path) -> Result<Tape, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(end) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(end);
    }
    let bad = |e: Error| e.to_string();
    let mut format = symphonia::default::get_probe().probe(&hint, stream, Default::default(), Default::default()).map_err(bad)?;
    let track = format.default_track(TrackType::Audio).ok_or("There is no sound in this file.")?;
    let id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("There is no sound in this file.")?;
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(params, &AudioDecoderOptions::default()).map_err(bad)?;
    let (mut frames, mut rate, mut part) = (Vec::new(), 0., Vec::<f32>::new());
    // A file that breaks off keeps what was read until then.
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(sound) => {
                rate = sound.spec().rate() as f32;
                let channels = sound.spec().channels().count().max(1);
                part.resize(sound.samples_interleaved(), 0.);
                sound.copy_to_slice_interleaved(&mut part);
                frames.extend(part.chunks_exact(channels).map(|c| -> Frame { [c[0], c[1.min(channels - 1)]] }));
            }
            Err(Error::DecodeError(_)) => {}
            Err(_) => break,
        }
        if frames.len() > LONGEST {
            break;
        }
    }
    if frames.len() < 2 || rate <= 0. { Err("There is no sound in this file.".into()) } else { Ok(Tape { frames, rate }) }
}

/// Writes a WAV file with 24 bits.
pub fn write_wav(path: &Path, frames: &[Frame], rate: u32) -> Result<(), String> {
    let spec = hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 24, sample_format: hound::SampleFormat::Int };
    let mut file = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for x in frames.iter().flatten() {
        file.write_sample((x.clamp(-1., 1.) * 8_388_607.) as i32).map_err(|e| e.to_string())?;
    }
    file.finalize().map_err(|e| e.to_string())
}
