//! Reels: several short vertical videos, each in its own style, from one batch of videos and photos.
//!
//! The engine analyses the footage as it does for an auto edit ([`VideoContext`]), measures the
//! photos ([`photo_stats`]) and finds where the subject of each shot and photo is ([`focus_point`]),
//! so a 9:16 crop keeps it in frame. [`plan_reels`] then makes the plans: for each reel a style
//! ([`styles`]), the pieces in order with their length, speed, framing and camera move, the
//! transitions, the text and the music. Everything is decided here, without a model or network;
//! the engine only builds and renders what the plan says.
//!
//! The pictures change on the beat. The music is FilmCraft's own ([`crate::music`]), whose tempo
//! is known exactly, so every cut of a music-led reel lands on a beat of the track under it. A reel
//! that tells a story keeps whole sentences instead and puts the music low under the speech.
//!
//! Reels of one batch share their material, so the planner keeps count of what each reel used and
//! the next one picks other moments where it can.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::context::{Sentence, Shot, VideoContext};
use crate::music;

/// Frame of every reel: 9:16 at 1080 × 1920.
pub const WIDTH: u32 = 1080;
pub const HEIGHT: u32 = 1920;
/// Most reels one request makes.
pub const MAX_REELS: usize = 12;
/// Shortest and longest reel a user can ask for, seconds.
pub const MIN_SECONDS: f64 = 6.0;
pub const MAX_SECONDS: f64 = 90.0;

/// A photo of the batch, as the engine measured it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Photo {
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// Average brightness, 0..1.
    pub brightness: f64,
    /// How colourful, 0..1.
    pub colorfulness: f64,
    /// How sharp, 0 (blurred) to 1.
    pub sharpness: f64,
    /// Where the subject is, 0..1 across and down.
    pub focus: (f64, f64),
}

/// How a style puts its pieces in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// The strongest moments first, the energy building to a strong finish.
    Energy,
    /// The best moment as the hook, then the others in the order they happened.
    Best,
    /// In the order things happened.
    Chronological,
    /// The best photo first, then the photos in the order they were given.
    Photos,
    /// Whole sentences in the order they were said, the most catching line first.
    Story,
}

/// One kind of reel.
#[derive(Clone, Debug)]
pub struct ReelStyle {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// Typical length, seconds.
    pub seconds: f64,
    /// Mood of the generated music (one of [`crate::plan::MOODS`]); it sets the tempo.
    pub mood: &'static str,
    /// Start the music after its quiet intro, on the full beat.
    pub skip_intro: bool,
    /// Piece lengths in beats at the start (the hook), then the pattern that repeats, then the last piece.
    pub hook_beats: &'static [u32],
    pub beats: &'static [u32],
    pub end_beats: u32,
    /// How much movement in the picture counts when choosing (0..1), how much calm does, and how
    /// much strong colour does.
    pub energy: f64,
    pub calm: f64,
    pub vivid: f64,
    /// Share of the pieces that are photos when there are photos.
    pub photo_share: f64,
    pub order: Order,
    /// Slow motion: speed in percent and the share of video pieces slowed (0 for none).
    pub slow: f64,
    pub slow_rate: f64,
    /// Speed-up: speed in percent and the share of moving video pieces sped up.
    pub fast: f64,
    pub fast_rate: f64,
    /// Punch-in: zoom (1.15 = 15 % closer) and the share of video pieces punched in.
    pub punch: f64,
    pub punch_rate: f64,
    /// Slow push of the camera over a video piece and over a photo (0.1 = 10 % closer by the end).
    pub drift: f64,
    pub photo_drift: f64,
    /// Transition between pieces ("cut" for none), how often (every n pieces, 1 = every piece)
    /// and how long, frames.
    pub transition: &'static str,
    pub transition_every: usize,
    pub transition_frames: u32,
    /// Colour: a look of the Color Grading effect, its strength, saturation, contrast, vignette.
    pub look: &'static str,
    pub look_intensity: f64,
    pub saturation: f64,
    pub contrast: f64,
    pub vignette: f64,
    /// Level of the footage's own sound in dB (`None`: silent, the music carries it).
    pub footage_db: Option<f64>,
    /// Level of the music in dB.
    pub music_db: f64,
    /// Captions from the speech.
    pub captions: bool,
    /// End on the best moment again, in slow motion.
    pub replay: bool,
    /// Text over the opening when the user gave no title.
    pub default_text: Option<&'static str>,
}

/// All reel styles, in the order a batch uses them.
pub fn styles() -> Vec<ReelStyle> {
    vec![
        ReelStyle {
            id: "highlights",
            name: "Best Moments",
            description: "The strongest moments of the footage: the best one first as the hook, the others in the order they happened, cut every two beats, and the best moment again in slow motion at the end",
            seconds: 20.0,
            mood: "upbeat",
            skip_intro: true,
            hook_beats: &[4],
            beats: &[4],
            end_beats: 8,
            energy: 0.55,
            calm: 0.0,
            vivid: 0.3,
            photo_share: 0.15,
            order: Order::Best,
            slow: 100.0,
            slow_rate: 0.0,
            fast: 100.0,
            fast_rate: 0.0,
            punch: 1.12,
            punch_rate: 0.25,
            drift: 0.04,
            photo_drift: 0.1,
            transition: "cut",
            transition_every: 0,
            transition_frames: 6,
            look: "None",
            look_intensity: 0.0,
            saturation: 108.0,
            contrast: 8.0,
            vignette: 0.0,
            footage_db: Some(-16.0),
            music_db: -2.0,
            captions: false,
            replay: true,
            default_text: None,
        },
        ReelStyle {
            id: "beat_montage",
            name: "Beat Montage",
            description: "Videos and photos cut on every beat of upbeat music: four quick cuts as the hook, then a cut every two beats, photos pushed in, a whip on the bar now and then",
            seconds: 16.0,
            mood: "upbeat",
            skip_intro: true,
            hook_beats: &[1, 1, 1, 1],
            beats: &[2, 2, 2, 2, 2, 2, 4],
            end_beats: 4,
            energy: 0.6,
            calm: 0.0,
            vivid: 0.3,
            photo_share: 0.35,
            order: Order::Energy,
            slow: 100.0,
            slow_rate: 0.0,
            fast: 100.0,
            fast_rate: 0.0,
            punch: 1.12,
            punch_rate: 0.3,
            drift: 0.04,
            photo_drift: 0.12,
            transition: "whip",
            transition_every: 8,
            transition_frames: 6,
            look: "None",
            look_intensity: 0.0,
            saturation: 112.0,
            contrast: 10.0,
            vignette: 0.0,
            footage_db: None,
            music_db: 0.0,
            captions: false,
            replay: false,
            default_text: None,
        },
        ReelStyle {
            id: "photo_story",
            name: "Photo Story",
            description: "The photos as a slideshow that moves: each one slowly pushed in or panned across toward its subject, soft dissolves, calm music and a warm look",
            seconds: 20.0,
            mood: "chill",
            skip_intro: false,
            hook_beats: &[4],
            beats: &[4],
            end_beats: 6,
            energy: 0.0,
            calm: 0.3,
            vivid: 0.2,
            photo_share: 1.0,
            order: Order::Photos,
            slow: 100.0,
            slow_rate: 0.0,
            fast: 100.0,
            fast_rate: 0.0,
            punch: 1.0,
            punch_rate: 0.0,
            drift: 0.05,
            photo_drift: 0.14,
            transition: "cross_dissolve",
            transition_every: 1,
            transition_frames: 12,
            look: "Warm Film",
            look_intensity: 35.0,
            saturation: 104.0,
            contrast: 6.0,
            vignette: 0.15,
            footage_db: None,
            music_db: 0.0,
            captions: false,
            replay: false,
            default_text: None,
        },
        ReelStyle {
            id: "story",
            name: "Mini Vlog",
            description: "What is said, as a short story: whole sentences in the order they were said, the most catching line first, captions all the way, photos and quiet shots between the lines and soft music under the speech",
            seconds: 30.0,
            mood: "chill",
            skip_intro: false,
            hook_beats: &[],
            beats: &[4],
            end_beats: 4,
            energy: 0.2,
            calm: 0.2,
            vivid: 0.2,
            photo_share: 0.2,
            order: Order::Story,
            slow: 100.0,
            slow_rate: 0.0,
            fast: 100.0,
            fast_rate: 0.0,
            punch: 1.12,
            punch_rate: 0.5,
            drift: 0.03,
            photo_drift: 0.1,
            transition: "cut",
            transition_every: 0,
            transition_frames: 6,
            look: "None",
            look_intensity: 0.0,
            saturation: 104.0,
            contrast: 6.0,
            vignette: 0.0,
            footage_db: Some(0.0),
            music_db: -18.0,
            captions: true,
            replay: false,
            default_text: None,
        },
        ReelStyle {
            id: "fast_cuts",
            name: "Quick Cuts",
            description: "Short and fast on driving music: eight cuts on the beat as the hook, punch-ins on every other cut, moving shots sped up, a whip on the bar",
            seconds: 13.0,
            mood: "energetic",
            skip_intro: true,
            hook_beats: &[1, 1, 1, 1, 1, 1, 1, 1],
            beats: &[2, 2, 2, 2, 1, 1, 2, 4],
            end_beats: 4,
            energy: 0.8,
            calm: 0.0,
            vivid: 0.3,
            photo_share: 0.25,
            order: Order::Energy,
            slow: 100.0,
            slow_rate: 0.0,
            fast: 150.0,
            fast_rate: 0.3,
            punch: 1.16,
            punch_rate: 0.5,
            drift: 0.0,
            photo_drift: 0.15,
            transition: "whip",
            transition_every: 6,
            transition_frames: 5,
            look: "None",
            look_intensity: 0.0,
            saturation: 115.0,
            contrast: 14.0,
            vignette: 0.0,
            footage_db: None,
            music_db: 0.0,
            captions: false,
            replay: false,
            default_text: None,
        },
        ReelStyle {
            id: "cinematic",
            name: "Cinematic",
            description: "Slow and wide: the most beautiful steady shots in the order they happened, a cut every bar, slow motion and slow camera pushes, dissolves, a teal and orange grade and epic music",
            seconds: 22.0,
            mood: "epic",
            skip_intro: false,
            hook_beats: &[4],
            beats: &[4, 4, 8],
            end_beats: 8,
            energy: 0.1,
            calm: 0.25,
            vivid: 0.5,
            photo_share: 0.2,
            order: Order::Chronological,
            slow: 60.0,
            slow_rate: 0.5,
            fast: 100.0,
            fast_rate: 0.0,
            punch: 1.0,
            punch_rate: 0.0,
            drift: 0.07,
            photo_drift: 0.1,
            transition: "cross_dissolve",
            transition_every: 3,
            transition_frames: 14,
            look: "Teal & Orange",
            look_intensity: 40.0,
            saturation: 95.0,
            contrast: 14.0,
            vignette: 0.25,
            footage_db: None,
            music_db: 0.0,
            captions: false,
            replay: false,
            default_text: None,
        },
    ]
}

/// A style by id (also its name, any case).
pub fn find_style(id: &str) -> Option<ReelStyle> {
    let id = id.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    styles().into_iter().find(|s| s.id == id || s.name.to_ascii_lowercase().replace(' ', "_") == id)
}

/// Where a piece comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    /// A stretch of a video clip (index into [`VideoContext::clips`]), media seconds.
    Video { clip: usize, start: f64, end: f64 },
    /// A photo (index into the photos).
    Photo { photo: usize },
}

/// Where the crop is and how close: `x`, `y` are the point of the source at the centre of the
/// frame (0..1); `zoom` 1 just covers the frame. The engine keeps the frame covered, so a point
/// near an edge moves the crop only as far as it can go.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Framing {
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

/// One piece of a reel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub source: Source,
    /// Length in the reel, seconds.
    pub seconds: f64,
    /// Speed in percent (100 normal).
    pub speed: f64,
    /// Framing at the start and at the end of the piece (a camera move when they differ).
    pub from: Framing,
    pub to: Framing,
    /// Transition into this piece (`None`: a cut).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<String>,
    /// The piece keeps its own sound.
    pub sound: bool,
    /// Why it is there (`hook`, `replay`, `line`, `b-roll`…).
    pub role: String,
    /// Turn of the picture at the start and at the end of the piece, degrees clockwise.
    #[serde(default, skip_serializing_if = "is_level")]
    pub roll: (f64, f64),
}

fn is_level(roll: &(f64, f64)) -> bool {
    roll.0 == 0.0 && roll.1 == 0.0
}

impl Piece {
    /// Seconds of source the piece uses.
    pub fn source_seconds(&self) -> f64 {
        self.seconds * self.speed / 100.0
    }
}

/// Text on the picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextCard {
    pub text: String,
    pub at: f64,
    pub seconds: f64,
}

/// The reel's music: FilmCraft's own, in a mood, started `offset` seconds in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReelMusic {
    pub mood: String,
    pub bpm: f64,
    pub offset: f64,
    pub seed: u32,
    pub db: f64,
}

/// The plan of one reel.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReelPlan {
    /// The style's id and the reel's name (`Beat Montage 2`).
    pub style: String,
    pub name: String,
    pub pieces: Vec<Piece>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music: Option<ReelMusic>,
    /// Level of the footage's own sound for the pieces that keep it, dB.
    pub footage_db: f64,
    pub captions: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<TextCard>,
    pub look: String,
    pub look_intensity: f64,
    pub saturation: f64,
    pub contrast: f64,
    pub vignette: f64,
    pub transition_frames: u32,
    /// What the planner could not do as the style says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// Frame size when it isn't the reels' 9:16 ([`WIDTH`] × [`HEIGHT`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<(u32, u32)>,
    /// Exposure, temperature and tint on top of the look.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grade: Option<crate::reference::Grade>,
}

impl ReelPlan {
    /// The frame to build in.
    pub fn frame(&self) -> (u32, u32) {
        self.frame.unwrap_or((WIDTH, HEIGHT))
    }

    pub fn seconds(&self) -> f64 {
        self.pieces.iter().map(|p| p.seconds).sum()
    }

    /// Start of each piece in the reel, seconds.
    pub fn starts(&self) -> Vec<f64> {
        let mut t = 0.0;
        self.pieces
            .iter()
            .map(|p| {
                let s = t;
                t += p.seconds;
                s
            })
            .collect()
    }
}

/// What to make.
#[derive(Clone, Debug, Default)]
pub struct ReelRequest {
    /// How many reels.
    pub count: usize,
    /// Styles to use, in order, repeated as needed (empty: every style that suits the material).
    pub styles: Vec<String>,
    /// Length of each reel, seconds (`None`: each style's own).
    pub seconds: Option<f64>,
    /// The user's text for the opening.
    pub title: Option<String>,
    /// Add music (else the pacing still follows the style's tempo).
    pub music: bool,
    /// Changes every choice that is not decided by the footage, for other versions.
    pub variation: u64,
}

/// How a shot looks, from its middle frame ([`shot_look`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShotLook {
    /// Where the subject is, 0..1 across and down.
    pub focus: (f64, f64),
    /// How much there is to see: the share of the picture with edges or texture in it, 0 (a bare
    /// wall) to 1. Below about 0.3 the picture is mostly empty.
    pub detail: f64,
    /// Average colour of a 2 × 3 grid of the picture, 0..1 per channel, to tell shots that look
    /// alike (two angles of one close-up) from different ones.
    pub signature: Vec<f64>,
}

/// The footage and photos of a batch.
#[derive(Clone, Copy, Debug)]
pub struct ReelInput<'a> {
    pub ctx: &'a VideoContext,
    pub photos: &'a [Photo],
    /// How each shot looks, by shot id.
    pub shots: &'a BTreeMap<String, ShotLook>,
}

/// The styles a request will make, in order: the ones asked for, else every style that suits the
/// material, repeated up to `count`. Styles that can't be made from the material are left out,
/// with the reason in the second list.
pub fn pick_styles(req: &ReelRequest, input: &ReelInput) -> (Vec<ReelStyle>, Vec<String>) {
    let has_video = input.ctx.shots().any(|s| s.seconds() >= 0.4);
    let photos = input.photos.len();
    let speech = input.ctx.clips.iter().any(|c| !c.sentences.is_empty());
    let mut notes = Vec::new();
    let usable = |s: &ReelStyle| match s.order {
        Order::Photos => photos >= 3 || (photos >= 1 && has_video),
        Order::Story => speech,
        Order::Best => has_video,
        _ => has_video || photos >= 2,
    };
    let wanted: Vec<ReelStyle> = if req.styles.is_empty() {
        styles().into_iter().filter(|s| usable(s)).collect()
    } else {
        let mut out = Vec::new();
        for id in &req.styles {
            match find_style(id) {
                Some(s) if usable(&s) => out.push(s),
                Some(s) => notes.push(match s.order {
                    Order::Photos => format!("{} needs photos, so it was left out", s.name),
                    Order::Story => format!("{} needs speech (a transcript), so it was left out", s.name),
                    _ => format!("{} needs video clips, so it was left out", s.name),
                }),
                None => notes.push(format!("unknown reel style `{id}`")),
            }
        }
        if out.is_empty() {
            out = styles().into_iter().filter(|s| usable(s)).collect();
        }
        out
    };
    let count = req.count.clamp(1, MAX_REELS);
    let out = if wanted.is_empty() { Vec::new() } else { (0..count).map(|k| wanted[k % wanted.len()].clone()).collect() };
    (out, notes)
}

/// Plan the reels of a request. Reels that can't be made (no material) are left out.
pub fn plan_reels(req: &ReelRequest, input: &ReelInput) -> Vec<ReelPlan> {
    let (list, _) = pick_styles(req, input);
    let units = units_of(input);
    if units.is_empty() {
        return Vec::new();
    }
    let mut uses: BTreeMap<String, u32> = BTreeMap::new();
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let mut out = Vec::new();
    for (k, style) in list.iter().enumerate() {
        let n = seen.entry(style.id).or_insert(0);
        *n += 1;
        let name = if *n == 1 { style.name.to_string() } else { format!("{} {}", style.name, n) };
        let seed = req.variation.wrapping_mul(1_000_003).wrapping_add(k as u64 * 7919 + 17);
        let plan =
            if style.order == Order::Story { plan_story(style, req, input, &units, &mut uses, seed) } else { plan_beats(style, req, &units, &mut uses, seed) };
        if let Some(mut p) = plan {
            p.name = name;
            out.push(p);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Material

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Video(usize),
    Photo(usize),
}

/// A shot or a photo that can become a piece.
#[derive(Clone, Debug)]
struct Unit {
    key: String,
    kind: Kind,
    /// Usable media seconds of a shot (a photo has no limit).
    start: f64,
    end: f64,
    /// How good it looks, 0..1 (exposure, colour, sharpness).
    look: f64,
    /// Movement in the picture among the batch, 0..1 (photos sit at 0.3).
    energy: f64,
    /// Colour among the batch, 0..1.
    colour: f64,
    /// Detail among the batch, 0..1 (photos sit at 0.6).
    detail: f64,
    /// Mostly empty (a bare wall, a corridor, a table with nothing on it).
    bare: bool,
    /// See [`ShotLook::signature`] (empty for photos).
    signature: Vec<f64>,
    loud: f64,
    speech: f64,
    focus: (f64, f64),
    /// Recorded order: clip, then time (photos after the clips, in the order given).
    chron: (usize, f64),
    /// Source size, for framing.
    width: u32,
    height: u32,
}

impl Unit {
    fn available(&self) -> f64 {
        match self.kind {
            Kind::Photo(_) => f64::INFINITY,
            Kind::Video(_) => self.end - self.start,
        }
    }
    fn is_photo(&self) -> bool {
        matches!(self.kind, Kind::Photo(_))
    }
}

/// Rank of each value among all of them, 0..1 (ties share a rank).
fn ranks(v: &[f64]) -> Vec<f64> {
    if v.len() < 2 {
        return vec![0.5; v.len()];
    }
    let n = (v.len() - 1) as f64;
    v.iter().map(|x| v.iter().filter(|y| **y < *x).count() as f64 / n).collect()
}

fn exposure(b: f64) -> f64 {
    let d = ((b - 0.5).abs() * 2.0).min(1.0);
    1.0 - d * d
}

/// Shots too short, too dark or blown out to use are left out; a cut is never exactly on the
/// frame the analysis found, so a little is kept off each end.
fn units_of(input: &ReelInput) -> Vec<Unit> {
    let shots: Vec<&Shot> = input.ctx.shots().filter(|s| s.seconds() >= 0.45 && s.brightness > 0.06 && s.brightness < 0.97).collect();
    let motion = ranks(&shots.iter().map(|s| s.motion).collect::<Vec<_>>());
    let colour = ranks(&shots.iter().map(|s| s.colorfulness).collect::<Vec<_>>());
    let looks: Vec<ShotLook> =
        shots.iter().map(|s| input.shots.get(&s.id).cloned().unwrap_or_else(|| ShotLook { focus: (0.5, 0.45), detail: 0.5, signature: Vec::new() })).collect();
    let detail = ranks(&looks.iter().map(|l| l.detail).collect::<Vec<_>>());
    let mut out = Vec::new();
    for (k, s) in shots.iter().enumerate() {
        let Some(c) = input.ctx.clips.get(s.clip) else { continue };
        let trim = (s.seconds() * 0.06).min(0.12);
        out.push(Unit {
            key: s.id.clone(),
            kind: Kind::Video(s.clip),
            start: s.start + trim,
            end: s.end - trim,
            look: 0.5 * exposure(s.brightness) + 0.5 * colour[k],
            energy: motion[k],
            colour: colour[k],
            detail: detail[k],
            bare: input.shots.get(&s.id).is_some_and(|l| l.detail < 0.3),
            signature: looks[k].signature.clone(),
            loud: s.loudness,
            speech: s.speech_ratio,
            focus: looks[k].focus,
            chron: (s.clip, s.start),
            width: c.width,
            height: c.height,
        });
    }
    let clips = input.ctx.clips.len();
    for (i, p) in input.photos.iter().enumerate() {
        if p.width == 0 || p.height == 0 {
            continue;
        }
        out.push(Unit {
            key: format!("p{}", i + 1),
            kind: Kind::Photo(i),
            start: 0.0,
            end: 0.0,
            look: (0.5 * exposure(p.brightness) + 0.5 * (p.colorfulness * 1.6).min(1.0)) * (0.6 + 0.4 * p.sharpness.clamp(0.0, 1.0)),
            energy: 0.3,
            colour: (p.colorfulness * 2.0).min(1.0),
            detail: 0.6,
            bare: false,
            signature: Vec::new(),
            loud: 0.0,
            speech: 0.0,
            focus: p.focus,
            chron: (clips + i, 0.0),
            width: p.width,
            height: p.height,
        });
    }
    out
}

/// How far apart two colour signatures are: the mean difference per value, 0 (the same) to 1.
fn likeness(a: &[f64], b: &[f64]) -> f64 {
    if a.is_empty() || a.len() != b.len() {
        return 1.0;
    }
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f64>() / a.len() as f64
}

/// A small, steady number from a seed and a key, 0..1, so versions differ but a run repeats.
fn jitter(seed: u64, key: &str) -> f64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ seed;
    for b in key.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// How well a unit suits a style, before what was used and what comes next.
fn suit(style: &ReelStyle, u: &Unit) -> f64 {
    let mut s = 0.4 * u.look + 0.2 * u.detail + style.vivid * u.colour + style.energy * u.energy + style.calm * (1.0 - u.energy) + 0.15 * u.loud * style.energy;
    // a grey or empty picture (a bare wall, a corridor, a table with nothing on it) is a weak piece
    // whatever moves in it
    if u.colour < 0.2 {
        s -= 0.3;
    }
    if u.detail < 0.2 {
        s -= 0.2;
    }
    if u.bare {
        s -= 0.6;
    }
    // talk to camera makes a poor silent montage piece
    if style.footage_db.is_none() {
        s -= 0.6 * u.speech;
    }
    s
}

// ---------------------------------------------------------------------------------------------
// Music-led reels

/// The piece lengths in beats: the hook, the pattern repeated, the last piece, `total` in all.
/// With `stretch` 2 every piece is twice as long (fewer, longer pieces for little material).
fn rhythm(style: &ReelStyle, total: u32, stretch: u32) -> Vec<u32> {
    let mut out: Vec<u32> = Vec::new();
    let end = style.end_beats.max(1).min(total);
    let mut left = total - end;
    for &b in style.hook_beats {
        let b = b * stretch;
        if b == 0 || b > left {
            break;
        }
        out.push(b);
        left -= b;
    }
    let pattern: &[u32] = if style.beats.is_empty() { &[4] } else { style.beats };
    let mut k = 0;
    while left > 0 {
        let b = (pattern[k % pattern.len()].max(1) * stretch).min(left);
        out.push(b);
        left -= b;
        k += 1;
    }
    out.push(end);
    out
}

fn total_beats(seconds: f64, beat: f64) -> u32 {
    // whole bars, at least two
    let bars = (seconds / (4.0 * beat)).round().max(2.0);
    (bars as u32) * 4
}

/// A music-led reel: pieces on the beat of the style's music.
fn plan_beats(style: &ReelStyle, req: &ReelRequest, units: &[Unit], uses: &mut BTreeMap<String, u32>, seed: u64) -> Option<ReelPlan> {
    let mut notes = Vec::new();
    let pool: Vec<&Unit> = match style.order {
        Order::Best => units.iter().filter(|u| !u.is_photo()).chain(units.iter().filter(|u| u.is_photo())).collect(),
        _ => units.iter().collect(),
    };
    if pool.is_empty() {
        return None;
    }
    let bpm = music::bpm(style.mood);
    let beat = 60.0 / bpm;
    let video_secs: f64 = pool.iter().filter(|u| !u.is_photo()).map(|u| u.available()).sum();
    let photos: Vec<&Unit> = pool.iter().copied().filter(|u| u.is_photo()).collect();
    let mut want = req.seconds.unwrap_or(style.seconds).clamp(MIN_SECONDS, MAX_SECONDS);
    // little material makes a shorter reel rather than one that repeats itself
    let material = video_secs + photos.len() as f64 * 4.0 * beat;
    let short = material < want * 1.2;
    if short {
        want = (material / 1.2).max(MIN_SECONDS);
    }
    let mut total = total_beats(want, beat);
    if style.order == Order::Photos {
        // a photo story gives each photo its time; with many photos each gets less, down to two beats
        let n = photos.len().max(1) as u32;
        let per = (total / n).clamp(2, 4);
        if photos.len() >= 3 && n * per <= total + 8 {
            total = ((n * per).div_ceil(4) * 4).max(8);
        }
    }
    let slots = if style.order == Order::Photos && photos.len() >= 3 {
        let n = photos.len() as u32;
        let per = (total / n).clamp(2, 4);
        let mut s: Vec<u32> = vec![per; (total / per) as usize];
        let used: u32 = s.iter().sum();
        if let Some(last) = s.last_mut() {
            *last += total - used;
        }
        s
    } else {
        // no shot or photo twice: fewer, longer pieces when there are few to choose from, and a
        // shorter reel when even that is not enough
        let distinct = pool.len();
        let mut stretch = 1;
        while rhythm(style, total, stretch).len() > distinct && stretch < 4 {
            stretch *= 2;
        }
        while rhythm(style, total, stretch).len() > distinct && total > 8 {
            total -= 4;
        }
        rhythm(style, total, stretch)
    };
    if short && style.order != Order::Photos {
        notes.push(format!("there is little material, so this reel is about {:.0} s", f64::from(total) * beat));
    }

    let mut pieces: Vec<Piece> = Vec::new();
    let mut picked: Vec<usize> = Vec::new(); // index into pool per piece
    let n = slots.len();
    let replay_slot = style.replay && n >= 3;
    let mut beat_at = 0u32;
    // the photo story keeps the user's order after its hook
    let mut photo_order: Vec<usize> = (0..pool.len()).filter(|i| pool[*i].is_photo()).collect();
    // a second photo story of the same photos tells them in another order
    if photo_order.iter().any(|i| uses.contains_key(&pool[*i].key)) {
        photo_order.sort_by(|a, b| jitter(seed, &pool[*a].key).total_cmp(&jitter(seed, &pool[*b].key)));
    }
    let mut next_photo = 0usize;
    let mut photo_hook: Option<usize> = None;
    for (i, &b) in slots.iter().enumerate() {
        let secs = f64::from(b) * beat;
        let last = i + 1 == n;
        if last && replay_slot {
            // the hook again, slowed down
            if let Some(&h) = picked.first() {
                let u = pool[h];
                let speed = if u.is_photo() { 100.0 } else { (u.available() / secs * 100.0).clamp(40.0, 60.0) };
                if u.is_photo() || u.available() >= secs * speed / 100.0 {
                    pieces.push(make_piece(style, u, Slot { i, n, beat: beat_at, secs }, speed, "replay", seed));
                    picked.push(h);
                    beat_at += b;
                    continue;
                }
            }
        }
        let want_photo = !photos.is_empty() && style.photo_share > 0.0 && {
            let s = style.photo_share;
            ((i + 1) as f64 * s).floor() > (i as f64 * s).floor()
        };
        let choice = if style.order == Order::Photos && !photo_order.is_empty() {
            if i == 0 {
                let hook_score = |k: usize| pool[k].look - f64::from(uses.get(&format!("hook:{}", pool[k].key)).copied().unwrap_or(0));
                let best = photo_order.iter().copied().max_by(|a, b| hook_score(*a).total_cmp(&hook_score(*b)));
                photo_hook = best;
                best
            } else {
                let mut c = None;
                while next_photo < photo_order.len() {
                    let p = photo_order[next_photo];
                    next_photo += 1;
                    if Some(p) != photo_hook {
                        c = Some(p);
                        break;
                    }
                }
                c.or_else(|| best_unit(style, &pool, &picked, uses, Slot { i, n, beat: beat_at, secs }, false, seed))
            }
        } else {
            best_unit(style, &pool, &picked, uses, Slot { i, n, beat: beat_at, secs }, want_photo, seed)
        };
        let Some(c) = choice else {
            notes.push("ran out of usable shots".into());
            break;
        };
        let u = pool[c];
        let role = if i < style.hook_beats.len().max(1) { "hook" } else { "beat" };
        let speed = speed_for(style, u, secs, i, seed);
        pieces.push(make_piece(style, u, Slot { i, n, beat: beat_at, secs }, speed, role, seed));
        picked.push(c);
        beat_at += b;
    }
    if pieces.is_empty() {
        return None;
    }
    if style.order == Order::Best || style.order == Order::Chronological {
        reorder(style, &mut pieces, &picked, &pool, beat);
    }
    for &c in &picked {
        *uses.entry(pool[c].key.clone()).or_insert(0) += 1;
    }
    // what opened this reel opens no other where something else can
    if let Some(&h) = picked.first() {
        *uses.entry(format!("hook:{}", pool[h].key)).or_insert(0) += 1;
    }
    let skip = if style.skip_intro { music::intro_seconds(style.mood) } else { 0.0 };
    let text = req.title.clone().or(style.default_text.map(str::to_string)).filter(|t| !t.trim().is_empty());
    let texts =
        text.map(|t| vec![TextCard { text: t, at: 0.0, seconds: pieces.first().map(|p| p.seconds).unwrap_or(2.0).clamp(1.6, 3.0) }]).unwrap_or_default();
    Some(ReelPlan {
        style: style.id.to_string(),
        name: style.name.to_string(),
        pieces,
        music: req.music.then(|| ReelMusic { mood: style.mood.to_string(), bpm, offset: skip, seed: (seed % 100_000) as u32 + 1, db: style.music_db }),
        footage_db: style.footage_db.unwrap_or(-120.0),
        captions: style.captions,
        texts,
        look: style.look.to_string(),
        look_intensity: style.look_intensity,
        saturation: style.saturation,
        contrast: style.contrast,
        vignette: style.vignette,
        transition_frames: style.transition_frames,
        notes,
        frame: None,
        grade: None,
    })
}

/// Where a piece goes: slot `i` of `n`, starting `beat` beats in, `secs` long.
#[derive(Clone, Copy, Debug)]
struct Slot {
    i: usize,
    n: usize,
    beat: u32,
    secs: f64,
}

/// The best unit for a slot, among those with enough material.
fn best_unit(style: &ReelStyle, pool: &[&Unit], picked: &[usize], uses: &BTreeMap<String, u32>, at: Slot, want_photo: bool, seed: u64) -> Option<usize> {
    let Slot { i, n, secs, .. } = at;
    let pos = i as f64 / n.max(1) as f64;
    let prev = picked.last().map(|k| pool[*k]);
    let hook = i < style.hook_beats.len().max(1);
    let mut best: Option<(f64, usize)> = None;
    for (k, u) in pool.iter().enumerate() {
        if u.available() + 1e-6 < secs {
            continue;
        }
        let mut s = suit(style, u);
        // the hook is the strongest moments; a montage builds toward its end
        if style.order == Order::Energy {
            s += u.energy * style.energy * if hook { 0.8 } else { 0.2 + 0.4 * pos };
        }
        if hook {
            s += 0.3 * u.look - 0.5 * f64::from(uses.get(&format!("hook:{}", u.key)).copied().unwrap_or(0));
        }
        s -= 0.8 * f64::from(uses.get(&u.key).copied().unwrap_or(0));
        let here = picked.iter().filter(|p| **p == k).count();
        s -= 1.5 * here as f64;
        // spread the reel over the clips: each piece already taken from this clip counts against it,
        // and the clip just shown more so
        if let Kind::Video(c) = u.kind {
            let same = picked.iter().filter(|p| pool[**p].kind == Kind::Video(c)).count();
            s -= 0.12 * same as f64;
            if prev.is_some_and(|p| p.kind == Kind::Video(c)) {
                s -= 0.25;
            }
        }
        if let (Some(p), Kind::Video(c)) = (prev, u.kind)
            && p.kind == Kind::Video(c)
            && (u.start - p.end).abs() < 3.0
        {
            // the same shot again right away is a jump cut
            s -= 0.6;
        }
        // two shots that look alike in one reel (two angles of the same close-up) read as a repeat
        if !u.signature.is_empty() {
            let near = picked
                .iter()
                .map(|p| pool[*p])
                .filter(|p| p.signature.len() == u.signature.len())
                .map(|p| likeness(&p.signature, &u.signature))
                .fold(f64::INFINITY, f64::min);
            if near < 0.05 {
                s -= 0.6;
            } else if near < 0.09 {
                s -= 0.3;
            }
        }
        if want_photo {
            s += if u.is_photo() { 0.5 } else { -0.1 };
        } else if u.is_photo() && style.photo_share < 0.99 {
            s -= 0.3;
        }
        if prev.is_some_and(|p| p.is_photo()) && u.is_photo() && style.photo_share < 0.5 {
            s -= 0.3;
        }
        s += 0.15 * jitter(seed, &u.key);
        if best.is_none_or(|(b, _)| s > b) {
            best = Some((s, k));
        }
    }
    best.map(|(_, k)| k)
}

/// Slow motion or a speed-up where the style has them and the shot is long enough.
fn speed_for(style: &ReelStyle, u: &Unit, secs: f64, i: usize, seed: u64) -> f64 {
    if u.is_photo() {
        return 100.0;
    }
    let r = jitter(seed ^ 0x5eed, &format!("{}#{i}", u.key));
    if style.fast_rate > 0.0 && u.energy > 0.55 && r < style.fast_rate && u.available() >= secs * style.fast / 100.0 {
        return style.fast;
    }
    if style.slow_rate > 0.0 && r < style.slow_rate && u.energy < 0.85 {
        return style.slow;
    }
    100.0
}

fn make_piece(style: &ReelStyle, u: &Unit, at: Slot, speed: f64, role: &str, seed: u64) -> Piece {
    let Slot { i, beat: beat_at, secs, .. } = at;
    let src_len = secs * speed / 100.0;
    let source = match u.kind {
        Kind::Photo(p) => Source::Photo { photo: p },
        Kind::Video(c) => {
            let room = (u.available() - src_len).max(0.0);
            // the middle of the shot for the hook and replay; elsewhere a steady but varied place
            let frac = if role == "hook" || role == "replay" { 0.5 } else { 0.2 + 0.6 * jitter(seed ^ 0xa11, &u.key) };
            let start = u.start + room * frac;
            Source::Video { clip: c, start, end: start + src_len.min(u.available()) }
        }
    };
    let (from, to) = camera(style, u, i, role, seed);
    let transition = (i > 0
        && style.transition != "cut"
        && style.transition_every > 0
        && i % style.transition_every == 0
        && (style.transition_every == 1 || beat_at.is_multiple_of(4)))
    .then(|| style.transition.to_string());
    Piece { source, seconds: secs, speed, from, to, transition, sound: style.footage_db.is_some() && !u.is_photo(), role: role.to_string(), roll: (0.0, 0.0) }
}

/// The framing and camera move of a piece. Photos wider than the frame pan across toward their
/// subject; taller ones push in on it. Video pieces punch in or push slowly as the style says.
fn camera(style: &ReelStyle, u: &Unit, i: usize, role: &str, seed: u64) -> (Framing, Framing) {
    let (fx, fy) = u.focus;
    let r = jitter(seed ^ 0xca, &format!("{}#{i}", u.key));
    if u.is_photo() {
        let aspect = f64::from(u.width) / f64::from(u.height.max(1));
        let frame = f64::from(WIDTH) / f64::from(HEIGHT);
        let d = style.photo_drift;
        if aspect > frame * 1.25 {
            // the crop covers this share of the photo's width; pan across part of what is left,
            // ending on the subject
            let crop = frame / aspect;
            let span = ((1.0 - crop) * 0.5).min(0.22);
            let dir = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
            let a = Framing { x: fx - dir * span, y: fy, zoom: 1.0 + d * 0.3 };
            let b = Framing { x: fx, y: fy, zoom: 1.0 + d * 0.6 };
            return (a, b);
        }
        // push in (or, every third photo, ease out) toward the subject
        let wide = Framing { x: 0.5 + (fx - 0.5) * 0.4, y: 0.5 + (fy - 0.5) * 0.4, zoom: 1.0 };
        let close = Framing { x: fx, y: fy, zoom: 1.0 + d };
        return if i % 3 == 2 { (close, wide) } else { (wide, close) };
    }
    if role == "replay" {
        return (Framing { x: fx, y: fy, zoom: 1.05 }, Framing { x: fx, y: fy, zoom: 1.18 });
    }
    if style.punch_rate > 0.0 && r < style.punch_rate && role != "hook" {
        let z = style.punch;
        return (Framing { x: fx, y: fy, zoom: z }, Framing { x: fx, y: fy, zoom: z + style.drift * 0.5 });
    }
    let push = style.drift;
    if push > 0.0 && i % 2 == 1 {
        (Framing { x: fx, y: fy, zoom: 1.0 + push }, Framing { x: fx, y: fy, zoom: 1.0 })
    } else {
        (Framing { x: fx, y: fy, zoom: 1.0 }, Framing { x: fx, y: fy, zoom: 1.0 + push })
    }
}

/// `Best`: the hook stays first, the replay last, the others in recorded order. `Chronological`:
/// all in recorded order. Lengths stay where they were, so the cuts stay on the beat; a piece only
/// moves into a slot its shot is long enough for.
fn reorder(style: &ReelStyle, pieces: &mut [Piece], picked: &[usize], pool: &[&Unit], beat: f64) {
    let n = pieces.len();
    let lo = usize::from(style.order == Order::Best);
    let hi = if style.replay && n >= 3 && pieces.last().is_some_and(|p| p.role == "replay") { n - 1 } else { n };
    if hi <= lo + 1 {
        return;
    }
    let mut idx: Vec<usize> = (lo..hi).collect();
    idx.sort_by(|a, b| pool[picked[*a]].chron.partial_cmp(&pool[picked[*b]].chron).unwrap_or(std::cmp::Ordering::Equal));
    let lengths: Vec<f64> = (lo..hi).map(|k| pieces[k].seconds).collect();
    let old: Vec<Piece> = pieces[lo..hi].to_vec();
    let fits = idx.iter().zip(&lengths).all(|(k, len)| {
        let u = pool[picked[*k]];
        u.is_photo() || u.available() + 1e-6 >= len * old[*k - lo].speed / 100.0
    });
    if !fits {
        return;
    }
    let mut beat_at = (pieces[..lo].iter().map(|p| p.seconds).sum::<f64>() / beat).round() as u32;
    for (j, (k, len)) in idx.iter().zip(&lengths).enumerate() {
        let u = pool[picked[*k]];
        let p = &old[*k - lo];
        let mut q = p.clone();
        q.seconds = *len;
        if let Source::Video { clip, .. } = p.source {
            let src = len * p.speed / 100.0;
            let room = (u.available() - src).max(0.0);
            let start = u.start + room * 0.5;
            q.source = Source::Video { clip, start, end: start + src };
        }
        let i = lo + j;
        q.transition = (i > 0
            && style.transition != "cut"
            && style.transition_every > 0
            && i % style.transition_every == 0
            && (style.transition_every == 1 || beat_at.is_multiple_of(4)))
        .then(|| style.transition.to_string());
        pieces[i] = q;
        beat_at += (len / beat).round() as u32;
    }
}

// ---------------------------------------------------------------------------------------------
// Story reels

const HOOK_WORDS: &[&str] =
    &["wait", "best", "never", "secret", "finally", "believe", "craziest", "favourite", "favorite", "here's", "this is", "you have to", "look at"];

fn hook_score(s: &Sentence) -> f64 {
    let t = s.text.to_lowercase();
    let mut h = 0.0;
    if t.contains('?') {
        h += 1.0;
    }
    if t.contains('!') {
        h += 0.8;
    }
    h += HOOK_WORDS.iter().filter(|w| t.contains(*w)).count() as f64 * 0.7;
    let len = s.end - s.start;
    // a hook is short
    if !(1.0..=6.0).contains(&len) {
        h -= 0.8;
    }
    h
}

/// A story reel: whole sentences in the order they were said, the most catching one first, with
/// quiet shots or photos between some lines.
fn plan_story(style: &ReelStyle, req: &ReelRequest, input: &ReelInput, units: &[Unit], uses: &mut BTreeMap<String, u32>, seed: u64) -> Option<ReelPlan> {
    let ctx = input.ctx;
    let mut lines: Vec<(usize, Sentence)> = Vec::new();
    for (c, clip) in ctx.clips.iter().enumerate() {
        for s in &clip.sentences {
            let len = s.end - s.start;
            if (0.5..=14.0).contains(&len) && !s.text.trim().is_empty() {
                lines.push((c, s.clone()));
            }
        }
    }
    if lines.is_empty() {
        return None;
    }
    let want = req.seconds.unwrap_or(style.seconds).clamp(MIN_SECONDS, MAX_SECONDS);
    let hook = lines
        .iter()
        .enumerate()
        .map(|(k, (_, s))| (hook_score(s) + 0.1 * jitter(seed, &s.text), k))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|(h, _)| *h >= 0.7)
        .map(|(_, k)| k);
    // the lines in order until the reel is long enough, the hook first when it is not the first line
    let mut chosen: Vec<usize> = Vec::new();
    let mut total = 0.0;
    if let Some(h) = hook {
        chosen.push(h);
        total += lines[h].1.end - lines[h].1.start;
    }
    for k in 0..lines.len() {
        if Some(k) == hook {
            continue;
        }
        let len = lines[k].1.end - lines[k].1.start;
        if total >= want * 0.8 {
            break;
        }
        if total + len > want * 1.5 {
            continue;
        }
        chosen.push(k);
        total += len;
    }
    let beat = 60.0 / music::bpm(style.mood);
    let broll: Vec<&Unit> = {
        let mut b: Vec<&Unit> = units.iter().filter(|u| u.speech < 0.2 && u.available() >= 3.0 * beat).collect();
        b.sort_by(|x, y| {
            let s = |u: &Unit| suit(style, u) - 0.8 * f64::from(uses.get(&u.key).copied().unwrap_or(0)) + 0.1 * jitter(seed, &u.key);
            s(y).total_cmp(&s(x))
        });
        b
    };
    let mut pieces = Vec::new();
    let mut used_broll = 0usize;
    let mut speech_secs = 0.0;
    let mut last_clip: Option<usize> = None;
    let mut punch_next = false;
    for (j, &k) in chosen.iter().enumerate() {
        let (c, s) = &lines[k];
        let clip = &ctx.clips[*c];
        // whole words: a little air before, a little after, never into the next line
        let next_start = clip.sentences.iter().map(|x| x.start).filter(|t| *t > s.start + 0.01).fold(f64::INFINITY, f64::min);
        let prev_end = clip.sentences.iter().map(|x| x.end).filter(|t| *t < s.end - 0.01).fold(f64::NEG_INFINITY, f64::max);
        let a = (s.start - 0.12).max(0.0).max(prev_end + 0.02);
        let b = (s.end + 0.25).min(clip.seconds).min(next_start - 0.03).max(s.end);
        let shot = clip.shots.iter().find(|sh| sh.start <= (s.start + s.end) / 2.0 && sh.end > (s.start + s.end) / 2.0);
        let focus = shot.and_then(|sh| input.shots.get(&sh.id)).map(|l| l.focus).unwrap_or((0.5, 0.4));
        // two lines of one clip in a row: the second a little closer, which hides the jump
        punch_next = if last_clip == Some(*c) { !punch_next } else { false };
        let z = if punch_next { style.punch } else { 1.0 };
        let f = Framing { x: focus.0, y: focus.1, zoom: z };
        pieces.push(Piece {
            source: Source::Video { clip: *c, start: a, end: b },
            seconds: b - a,
            speed: 100.0,
            from: f,
            to: Framing { zoom: z + style.drift, ..f },
            transition: None,
            sound: true,
            role: if j == 0 && hook.is_some() { "hook".into() } else { "line".into() },
            roll: (0.0, 0.0),
        });
        speech_secs += b - a;
        last_clip = Some(*c);
        // after every second line, a quiet shot or a photo (at most a quarter of the reel)
        let room = (speech_secs * 0.33) - used_broll as f64 * 4.0 * beat;
        if j % 2 == 1 && j + 1 < chosen.len() && room > 0.0 && used_broll < broll.len() {
            let u = broll[used_broll];
            used_broll += 1;
            let secs = 4.0 * beat;
            let mut p = make_piece(style, u, Slot { i: j + 1, n: usize::MAX, beat: 0, secs }, 100.0, "b-roll", seed);
            p.sound = false;
            p.transition = None;
            *uses.entry(u.key.clone()).or_insert(0) += 1;
            pieces.push(p);
            last_clip = None;
        }
    }
    let text = req.title.clone().filter(|t| !t.trim().is_empty());
    let texts = text.map(|t| vec![TextCard { text: t, at: 0.0, seconds: 2.5 }]).unwrap_or_default();
    Some(ReelPlan {
        style: style.id.to_string(),
        name: style.name.to_string(),
        pieces,
        music: req.music.then(|| ReelMusic {
            mood: style.mood.to_string(),
            bpm: music::bpm(style.mood),
            offset: 0.0,
            seed: (seed % 100_000) as u32 + 1,
            db: style.music_db,
        }),
        footage_db: style.footage_db.unwrap_or(0.0),
        captions: style.captions,
        texts,
        look: style.look.to_string(),
        look_intensity: style.look_intensity,
        saturation: style.saturation,
        contrast: style.contrast,
        vignette: style.vignette,
        transition_frames: style.transition_frames,
        notes: Vec::new(),
        frame: None,
        grade: None,
    })
}

// ---------------------------------------------------------------------------------------------
// Picture measures

/// Brightness, colourfulness and sharpness of a photo from its RGBA pixels (any size; a few hundred
/// pixels across is plenty), each 0..1.
pub fn photo_stats(rgba: &[u8], w: usize, h: usize) -> (f64, f64, f64) {
    if w < 3 || h < 3 || rgba.len() < w * h * 4 {
        return (0.0, 0.0, 0.0);
    }
    let luma: Vec<f64> =
        rgba.as_chunks::<4>().0.iter().take(w * h).map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])).collect();
    let n = luma.len() as f64;
    let brightness = luma.iter().sum::<f64>() / n / 255.0;
    let (mut rg_s, mut yb_s, mut rg_q, mut yb_q) = (0.0, 0.0, 0.0, 0.0);
    for p in rgba.as_chunks::<4>().0.iter().take(w * h) {
        let (r, g, b) = (f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
        let rg = r - g;
        let yb = 0.5 * (r + g) - b;
        rg_s += rg;
        yb_s += yb;
        rg_q += rg * rg;
        yb_q += yb * yb;
    }
    let (mrg, myb) = (rg_s / n, yb_s / n);
    let (srg, syb) = ((rg_q / n - mrg * mrg).max(0.0).sqrt(), (yb_q / n - myb * myb).max(0.0).sqrt());
    let colorful = (((srg * srg + syb * syb).sqrt() + 0.3 * (mrg * mrg + myb * myb).sqrt()) / 110.0).min(1.0);
    // variance of the Laplacian
    let (mut sum, mut sq, mut m) = (0.0, 0.0, 0.0);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let c = luma[y * w + x];
            let l = luma[y * w + x - 1] + luma[y * w + x + 1] + luma[(y - 1) * w + x] + luma[(y + 1) * w + x] - 4.0 * c;
            sum += l;
            sq += l * l;
            m += 1.0;
        }
    }
    let var = if m > 0.0 { (sq / m - (sum / m).powi(2)).max(0.0) } else { 0.0 };
    let sharpness = var / (var + 150.0);
    (brightness, colorful, sharpness)
}

/// Where the subject of a picture is, 0..1 across and down: where most of what stands out comes
/// together (texture and corners rather than long straight lines, strong colour, skin tones and,
/// given the next frame, what moves), weighed toward the centre. A plain picture gives about the
/// centre.
pub fn focus_point(rgba: &[u8], w: usize, h: usize, next: Option<&[u8]>) -> (f64, f64) {
    if w < 3 || h < 3 || rgba.len() < w * h * 4 {
        return (0.5, 0.5);
    }
    let px = |k: usize| (f64::from(rgba[4 * k]), f64::from(rgba[4 * k + 1]), f64::from(rgba[4 * k + 2]));
    let luma: Vec<f64> = (0..w * h)
        .map(|k| {
            let (r, g, b) = px(k);
            0.299 * r + 0.587 * g + 0.114 * b
        })
        .collect();
    let next_luma: Option<Vec<f64>> = next
        .filter(|n| n.len() >= w * h * 4)
        .map(|n| (0..w * h).map(|k| 0.299 * f64::from(n[4 * k]) + 0.587 * f64::from(n[4 * k + 1]) + 0.114 * f64::from(n[4 * k + 2])).collect());
    let mut weight = vec![0.0f64; w * h];
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let k = y * w + x;
            let (r, g, b) = px(k);
            let (gx, gy) = ((luma[k + 1] - luma[k - 1]).abs(), (luma[k + w] - luma[k - w]).abs());
            let edge = (gx + gy) / 255.0;
            // a corner or texture changes both ways; a long line (a table edge, a horizon) one way
            let corner = (gx * gy).sqrt() / 128.0;
            let cb = 128.0 - 0.168_736 * r - 0.331_264 * g + 0.5 * b;
            let cr = 128.0 + 0.5 * r - 0.418_688 * g - 0.081_312 * b;
            let skin = if (77.0..=127.0).contains(&cb) && (137.0..=173.0).contains(&cr) && luma[k] > 50.0 { 1.0 } else { 0.0 };
            let chroma = ((cb - 128.0).powi(2) + (cr - 128.0).powi(2)).sqrt() / 90.0;
            let moving = next_luma.as_ref().map_or(0.0, |n| (n[k] - luma[k]).abs() / 255.0 * 4.0);
            let (dx, dy) = (x as f64 / w as f64 - 0.5, y as f64 / h as f64 - 0.45);
            let prior = (1.0 - 1.2 * (dx * dx + dy * dy)).max(0.2);
            weight[k] = (0.6 * corner.min(1.0) + 0.15 * edge.min(1.0) + 0.3 * chroma.min(1.0) + 0.8 * skin + 1.2 * moving.min(1.0)) * prior;
        }
    }
    // the strongest fifth of the picture
    let mut sorted = weight.clone();
    sorted.sort_by(|a, b| b.total_cmp(a));
    let cut = sorted.get(sorted.len() / 5).copied().unwrap_or(0.0);
    let (mut sx, mut sy, mut sw) = (0.0, 0.0, 0.0);
    for y in 0..h {
        for x in 0..w {
            let v = weight[y * w + x];
            if v > cut && v > 0.0 {
                sx += v * (x as f64 + 0.5);
                sy += v * (y as f64 + 0.5);
                sw += v;
            }
        }
    }
    if sw <= 0.0 {
        return (0.5, 0.5);
    }
    let (cx, cy) = (sx / sw / w as f64, sy / sw / h as f64);
    // the densest place: the weights summed over a box a fifth of the picture across
    let mut sum = vec![0.0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        for x in 0..w {
            sum[(y + 1) * (w + 1) + x + 1] = weight[y * w + x] + sum[y * (w + 1) + x + 1] + sum[(y + 1) * (w + 1) + x] - sum[y * (w + 1) + x];
        }
    }
    let r = (w.min(h) / 5).max(2);
    let (mut best, mut bx, mut by) = (f64::NEG_INFINITY, w / 2, h / 2);
    for y in 0..h {
        let (y0, y1) = (y.saturating_sub(r), (y + r + 1).min(h));
        for x in 0..w {
            let (x0, x1) = (x.saturating_sub(r), (x + r + 1).min(w));
            let v = (sum[y1 * (w + 1) + x1] - sum[y0 * (w + 1) + x1] - sum[y1 * (w + 1) + x0] + sum[y0 * (w + 1) + x0]) / ((y1 - y0) * (x1 - x0)) as f64;
            if v > best {
                (best, bx, by) = (v, x, y);
            }
        }
    }
    let (px, py) = ((bx as f64 + 0.5) / w as f64, (by as f64 + 0.5) / h as f64);
    (0.6 * px + 0.4 * cx, 0.6 * py + 0.4 * cy)
}

/// How a picture looks ([`ShotLook`]) from its RGBA pixels and, for what moves, the next frame.
pub fn shot_look(rgba: &[u8], w: usize, h: usize, next: Option<&[u8]>) -> ShotLook {
    let focus = focus_point(rgba, w, h, next);
    if w < 3 || h < 3 || rgba.len() < w * h * 4 {
        return ShotLook { focus, ..Default::default() };
    }
    let luma = |k: usize| 0.299 * f64::from(rgba[4 * k]) + 0.587 * f64::from(rgba[4 * k + 1]) + 0.114 * f64::from(rgba[4 * k + 2]);
    let mut busy = 0usize;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let k = y * w + x;
            if (luma(k + 1) - luma(k - 1)).abs() + (luma(k + w) - luma(k - w)).abs() >= 12.0 {
                busy += 1;
            }
        }
    }
    let detail = busy as f64 / ((w - 2) * (h - 2)) as f64;
    let mut signature = vec![0.0; 18];
    let mut counts = [0usize; 6];
    for y in 0..h {
        for x in 0..w {
            let cell = (y * 3 / h).min(2) * 2 + (x * 2 / w).min(1);
            let k = 4 * (y * w + x);
            for c in 0..3 {
                signature[cell * 3 + c] += f64::from(rgba[k + c]) / 255.0;
            }
            counts[cell] += 1;
        }
    }
    for (cell, n) in counts.iter().enumerate() {
        for c in 0..3 {
            signature[cell * 3 + c] /= (*n).max(1) as f64;
        }
    }
    ShotLook { focus, detail, signature }
}

/// Motion settings for a framing: the scale (percent of the source size) and the position (frame
/// pixels) that put `f` at the centre of a `fw` × `fh` frame, kept covered. `sw` × `sh` is the
/// source's display size.
pub fn motion_for(f: Framing, sw: f64, sh: f64, fw: f64, fh: f64) -> (f64, (f64, f64)) {
    if sw <= 0.0 || sh <= 0.0 {
        return (100.0, (fw / 2.0, fh / 2.0));
    }
    let cover = (fw / sw).max(fh / sh);
    let k = cover * f.zoom.clamp(1.0, 3.0);
    let (w, h) = (sw * k, sh * k);
    // the source point (x, y) at the frame centre; the picture never leaves an edge uncovered
    let mut px = fw / 2.0 + (0.5 - f.x) * w;
    let mut py = fh / 2.0 + (0.5 - f.y) * h;
    let (mx, my) = (((w - fw) / 2.0).max(0.0), ((h - fh) / 2.0).max(0.0));
    px = px.clamp(fw / 2.0 - mx, fw / 2.0 + mx);
    py = py.clamp(fh / 2.0 - my, fh / 2.0 + my);
    (k * 100.0, (px, py))
}

/// [`motion_for`] for a picture turned by `roll` degrees (clockwise): a quarter turn swaps the
/// source's width and height and moves the framing point with the picture, so a wide picture
/// turned sideways fills a tall frame. Rotation is about the picture's centre.
pub fn motion_for_rolled(f: Framing, roll: f64, sw: f64, sh: f64, fw: f64, fh: f64) -> (f64, (f64, f64)) {
    let quarters = ((roll / 90.0).round() as i64).rem_euclid(4);
    let (sw, sh, x, y) = match quarters {
        1 => (sh, sw, 1.0 - f.y, f.x),
        2 => (sw, sh, 1.0 - f.x, 1.0 - f.y),
        3 => (sh, sw, f.y, 1.0 - f.x),
        _ => (sw, sh, f.x, f.y),
    };
    motion_for(Framing { x, y, zoom: f.zoom }, sw, sh, fw, fh)
}

#[cfg(test)]
mod tests;
