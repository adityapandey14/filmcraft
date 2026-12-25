//! Built-in background music: short original pieces synthesised from code for each mood, so an
//! auto edit can add music with no library and no licence question. Every note comes from this
//! file's own oscillators, noise and envelopes; nothing is sampled or copied.
//!
//! A piece is a loop of a few bars (chords, bass, arpeggio and drums by mood) that is written out
//! as long as the cue needs, with a fade in and out. The same mood, length and seed always give
//! the same file. It is simple music; the user's own music folder gives better results.

use std::f32::consts::TAU;
use std::io::Write;

/// Sample rate of the generated music.
pub const SAMPLE_RATE: u32 = 48_000;
/// Longest piece generated, seconds.
pub const MAX_SECONDS: f64 = 20.0 * 60.0;

struct Mood {
    bpm: f32,
    minor: bool,
    /// Scale degrees (0 = root) of the chord roots, one chord per bar.
    progression: [i32; 4],
    /// Root note, MIDI.
    root: i32,
    drums: Drums,
    arp: Arp,
    pad: f32,
    sevenths: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Drums {
    None,
    /// Kick on every beat, snare on 2 and 4, eighth hats.
    FourFloor,
    /// Laid-back: kick on 1 and the and of 3, soft snare on 2 and 4.
    LoFi,
    /// Kick and toms on the beats, no hats.
    Big,
    /// Kick on every beat, snare on 2 and 4, sixteenth hats.
    Driving,
    /// Sparse kick, no snare.
    Pulse,
}

#[derive(Clone, Copy, PartialEq)]
enum Arp {
    Eighths,
    Sixteenths,
    /// Plucked broken chords, slow.
    Gentle,
    /// Short staccato notes on the offbeats.
    Bouncy,
}

fn mood(name: &str) -> Mood {
    match name {
        "upbeat" => {
            Mood { bpm: 118.0, minor: false, progression: [0, 4, 5, 3], root: 48, drums: Drums::FourFloor, arp: Arp::Eighths, pad: 0.35, sevenths: false }
        }
        "epic" => Mood { bpm: 90.0, minor: true, progression: [0, 5, 2, 6], root: 45, drums: Drums::Big, arp: Arp::Sixteenths, pad: 0.55, sevenths: false },
        "romantic" => Mood { bpm: 72.0, minor: false, progression: [0, 5, 3, 4], root: 50, drums: Drums::None, arp: Arp::Gentle, pad: 0.4, sevenths: true },
        "energetic" => {
            Mood { bpm: 140.0, minor: true, progression: [0, 6, 5, 6], root: 45, drums: Drums::Driving, arp: Arp::Sixteenths, pad: 0.25, sevenths: false }
        }
        "funny" => Mood { bpm: 112.0, minor: false, progression: [0, 3, 4, 0], root: 53, drums: Drums::LoFi, arp: Arp::Bouncy, pad: 0.0, sevenths: false },
        "tense" => Mood { bpm: 100.0, minor: true, progression: [0, 1, 0, 5], root: 45, drums: Drums::Pulse, arp: Arp::Sixteenths, pad: 0.45, sevenths: false },
        "emotional" => Mood { bpm: 76.0, minor: true, progression: [0, 5, 2, 6], root: 48, drums: Drums::None, arp: Arp::Gentle, pad: 0.5, sevenths: true },
        // chill and anything else
        _ => Mood { bpm: 84.0, minor: false, progression: [1, 4, 0, 5], root: 50, drums: Drums::LoFi, arp: Arp::Gentle, pad: 0.45, sevenths: true },
    }
}

const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];

fn degree(minor: bool, d: i32) -> i32 {
    let scale = if minor { MINOR } else { MAJOR };
    let oct = d.div_euclid(7);
    scale.get(d.rem_euclid(7) as usize).copied().unwrap_or(0) + 12 * oct
}

/// The chord (MIDI notes) built on scale degree `d`.
fn chord(m: &Mood, d: i32) -> Vec<i32> {
    let mut notes = vec![degree(m.minor, d), degree(m.minor, d + 2), degree(m.minor, d + 4)];
    if m.sevenths {
        notes.push(degree(m.minor, d + 6));
    }
    notes.into_iter().map(|n| n + m.root + 12).collect()
}

fn freq(midi: i32) -> f32 {
    440.0 * 2f32.powf((midi as f32 - 69.0) / 12.0)
}

struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

/// Add `f(t)` for `len` seconds at `at` seconds into a stereo buffer, panned (-1 left .. 1 right).
fn add(buf: &mut [f32], at: f32, len: f32, pan: f32, mut f: impl FnMut(f32) -> f32) {
    let sr = SAMPLE_RATE as f32;
    let start = (at * sr) as usize;
    let n = (len * sr) as usize;
    let (gl, gr) = ((1.0 - pan).min(1.0) * 0.5_f32.sqrt() * 1.2, (1.0 + pan).min(1.0) * 0.5_f32.sqrt() * 1.2);
    let frames = buf.len() / 2;
    for i in 0..n {
        // wrap around, so notes that ring past the loop's end fade into its start
        let k = (start + i) % frames.max(1);
        let v = f(i as f32 / sr);
        if let Some(l) = buf.get_mut(2 * k) {
            *l += v * gl;
        }
        if let Some(r) = buf.get_mut(2 * k + 1) {
            *r += v * gr;
        }
    }
}

/// One loop of the mood's music (stereo, interleaved): four chords, repeated `bars / 4` times,
/// with the drums leaving out the first two bars.
fn render_loop(m: &Mood, bars: usize, seed: u32) -> Vec<f32> {
    let beat = 60.0 / m.bpm;
    let bar = beat * 4.0;
    let total = bar * bars as f32;
    let mut buf = vec![0f32; (total * SAMPLE_RATE as f32) as usize * 2];
    let mut noise = Noise(seed.max(1));
    for b in 0..bars {
        let t0 = b as f32 * bar;
        let d = m.progression.get(b % 4).copied().unwrap_or(0);
        let notes = chord(m, d);
        // pad: soft detuned saw-ish tones, slow attack
        if m.pad > 0.0 {
            for (k, &n) in notes.iter().enumerate() {
                let f0 = freq(n);
                let pan = (k as f32 - 1.0) * 0.4;
                let level = m.pad * 0.06;
                add(&mut buf, t0, bar + 0.4, pan, |t| {
                    let env = (t / 0.35).min(1.0) * (1.0 - ((t - bar).max(0.0) / 0.4)).max(0.0);
                    let s = (TAU * f0 * t).sin() + 0.35 * (TAU * f0 * 2.003 * t).sin() + 0.2 * (TAU * f0 * 0.997 * t).sin() + 0.12 * (TAU * f0 * 3.0 * t).sin();
                    s * env * level
                });
            }
        }
        // bass: root on the beats (eighths when driving), sine with a little overtone
        let root = degree(m.minor, d) + m.root - 12;
        let bf = freq(root);
        let steps: Vec<f32> = match m.drums {
            Drums::Driving | Drums::Pulse => (0..8).map(|i| i as f32 * beat / 2.0).collect(),
            Drums::None => vec![0.0, beat * 2.0],
            _ => (0..4).map(|i| i as f32 * beat).collect(),
        };
        let blen = steps.get(1).copied().unwrap_or(bar) * 0.95;
        for (i, &s) in steps.iter().enumerate() {
            let fifth = m.arp == Arp::Bouncy && i % 2 == 1;
            let f = if fifth { bf * 1.5 } else { bf };
            add(&mut buf, t0 + s, blen, 0.0, |t| {
                let env = (t / 0.01).min(1.0) * (-t * 3.0).exp();
                ((TAU * f * t).sin() + 0.3 * (TAU * f * 2.0 * t).sin()) * env * 0.22
            });
        }
        // arpeggio / plucks
        let (step, len, level) = match m.arp {
            Arp::Eighths => (beat / 2.0, beat * 0.45, 0.09),
            Arp::Sixteenths => (beat / 4.0, beat * 0.22, 0.07),
            Arp::Gentle => (beat / 2.0, beat * 1.6, 0.08),
            Arp::Bouncy => (beat / 2.0, beat * 0.18, 0.1),
        };
        if step > 0.0 {
            let count = (bar / step).round() as usize;
            for i in 0..count {
                if m.arp == Arp::Bouncy && i % 2 == 0 {
                    continue;
                }
                let n = notes.get(i % notes.len().max(1)).copied().unwrap_or(m.root) + if i % 8 >= 4 { 12 } else { 0 };
                let f = freq(n);
                let pan = if i % 2 == 0 { -0.35 } else { 0.35 };
                add(&mut buf, t0 + i as f32 * step, len, pan, |t| {
                    let env = (t / 0.004).min(1.0) * (-t * 6.0 / len.max(0.05)).exp();
                    ((TAU * f * t).sin() + 0.25 * (TAU * f * 3.0 * t).sin() * (-t * 20.0).exp()) * env * level
                });
            }
        }
        // drums, from the third bar
        if b < 2 || m.drums == Drums::None {
            continue;
        }
        let kick = |buf: &mut Vec<f32>, at: f32, level: f32| {
            add(buf, at, 0.35, 0.0, |t| {
                let f = 50.0 + 90.0 * (-t * 30.0).exp();
                (TAU * f * t).sin() * (-t * 9.0).exp() * level
            })
        };
        let snare = |buf: &mut Vec<f32>, at: f32, level: f32, noise: &mut Noise| {
            let mut n2 = Noise(noise.0 ^ 0x9e37_79b9);
            add(buf, at, 0.22, 0.05, |t| (n2.next() * 0.8 + (TAU * 190.0 * t).sin() * 0.4) * (-t * 18.0).exp() * level);
            noise.next();
        };
        let hat = |buf: &mut Vec<f32>, at: f32, level: f32, seed: u32| {
            let mut n3 = Noise(seed);
            let mut last = 0.0;
            add(buf, at, 0.05, 0.25, |t| {
                // a crude high-pass: the difference of successive noise samples
                let x = n3.next();
                let y = x - last;
                last = x;
                y * (-t * 80.0).exp() * level
            })
        };
        match m.drums {
            Drums::FourFloor | Drums::Driving => {
                for i in 0..4 {
                    kick(&mut buf, t0 + i as f32 * beat, 0.5);
                }
                snare(&mut buf, t0 + beat, 0.22, &mut noise);
                snare(&mut buf, t0 + 3.0 * beat, 0.22, &mut noise);
                let div = if m.drums == Drums::Driving { 4 } else { 2 };
                for i in 0..4 * div {
                    hat(&mut buf, t0 + i as f32 * beat / div as f32, if i % 2 == 0 { 0.09 } else { 0.05 }, seed.wrapping_add((b * 64 + i) as u32));
                }
            }
            Drums::LoFi => {
                kick(&mut buf, t0, 0.45);
                kick(&mut buf, t0 + 2.5 * beat, 0.4);
                snare(&mut buf, t0 + beat, 0.14, &mut noise);
                snare(&mut buf, t0 + 3.0 * beat, 0.14, &mut noise);
                for i in 0..8 {
                    // swung eighths
                    let swing = if i % 2 == 1 { beat * 0.08 } else { 0.0 };
                    hat(&mut buf, t0 + i as f32 * beat / 2.0 + swing, 0.045, seed.wrapping_add((b * 64 + i) as u32));
                }
            }
            Drums::Big => {
                for i in 0..4 {
                    kick(&mut buf, t0 + i as f32 * beat, if i % 2 == 0 { 0.6 } else { 0.35 });
                }
                // low tom on the last beat
                add(&mut buf, t0 + 3.5 * beat, 0.4, -0.2, |t| (TAU * (110.0 + 40.0 * (-t * 15.0).exp()) * t).sin() * (-t * 7.0).exp() * 0.3);
            }
            Drums::Pulse => {
                kick(&mut buf, t0, 0.45);
                kick(&mut buf, t0 + 2.0 * beat, 0.3);
            }
            Drums::None => {}
        }
    }
    buf
}

/// Beats per minute of the music generated for `mood_name`: its beats fall every `60 / bpm`
/// seconds from the start of the file, so pictures can change on them.
pub fn bpm(mood_name: &str) -> f64 {
    f64::from(mood(mood_name).bpm)
}

/// Seconds of the quiet opening of a generated piece: its first two bars have no drums. Starting
/// the music this far in begins on the full beat; the beats stay on the same grid.
pub fn intro_seconds(mood_name: &str) -> f64 {
    2.0 * 4.0 * 60.0 / bpm(mood_name)
}

/// The moods the generator knows (see [`crate::plan::MOODS`]).
pub fn moods() -> &'static [&'static str] {
    crate::plan::MOODS
}

/// Write a piece of `seconds` (capped at [`MAX_SECONDS`]) in `mood` as a 16-bit stereo WAV.
pub fn write_wav(out: &mut impl Write, mood_name: &str, seconds: f64, seed: u32) -> std::io::Result<()> {
    let m = mood(mood_name);
    let seconds = seconds.clamp(1.0, MAX_SECONDS);
    let bars = 16;
    let lp = render_loop(&m, bars, seed);
    // the loop after the first pass leaves out the drum-less intro bars
    let bar_frames = (60.0 / m.bpm * 4.0 * SAMPLE_RATE as f32) as usize;
    let loop_frames = lp.len() / 2;
    let peak = lp.iter().fold(0f32, |a, s| a.max(s.abs())).max(1e-6);
    let gain = 0.89 / peak; // -1 dBFS
    let frames = (seconds * SAMPLE_RATE as f64) as usize;
    let data_len = (frames * 4) as u32;
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + data_len).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?; // PCM
    out.write_all(&2u16.to_le_bytes())?;
    out.write_all(&SAMPLE_RATE.to_le_bytes())?;
    out.write_all(&(SAMPLE_RATE * 4).to_le_bytes())?;
    out.write_all(&4u16.to_le_bytes())?;
    out.write_all(&16u16.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&data_len.to_le_bytes())?;
    let fade = (1.5 * SAMPLE_RATE as f64) as usize;
    let repeat_from = (2 * bar_frames).min(loop_frames.saturating_sub(1));
    let mut chunk = Vec::with_capacity(64 * 1024);
    for i in 0..frames {
        let k = if i < loop_frames { i } else { repeat_from + (i - loop_frames) % (loop_frames - repeat_from).max(1) };
        let env = (i as f32 / fade as f32).min(1.0) * ((frames - i) as f32 / fade as f32).min(1.0);
        for c in 0..2 {
            let s = lp.get(2 * k + c).copied().unwrap_or(0.0) * gain * env;
            let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
            chunk.extend_from_slice(&v.to_le_bytes());
        }
        if chunk.len() >= 64 * 1024 {
            out.write_all(&chunk)?;
            chunk.clear();
        }
    }
    out.write_all(&chunk)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mood_makes_a_wav_of_the_asked_length_that_is_not_silent() {
        for m in moods() {
            let mut out = Vec::new();
            write_wav(&mut out, m, 4.0, 7).unwrap_or_else(|e| panic!("{m}: {e}"));
            assert_eq!(&out[0..4], b"RIFF");
            let data = &out[44..];
            assert_eq!(data.len(), 4 * 4 * SAMPLE_RATE as usize, "{m}");
            let loud = data.chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap_or(0);
            assert!(loud > 3000, "{m}: peak {loud}");
        }
    }

    #[test]
    fn moods_sound_different() {
        let render = |m: &str| {
            let mut out = Vec::new();
            write_wav(&mut out, m, 6.0, 1).unwrap_or_default();
            out
        };
        assert_ne!(render("upbeat"), render("romantic"));
        assert_eq!(render("tense"), render("tense"), "the same input gives the same file");
    }
}
