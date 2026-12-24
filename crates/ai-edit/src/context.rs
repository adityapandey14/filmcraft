//! What the planner knows about the footage: clips, their shots and how each shot looks and sounds.
//!
//! The engine fills this from its own analysis. Every measure is normalised to 0..1, so the
//! planner and the prompt don't depend on frame size or format.

use serde::{Deserialize, Serialize};

/// One shot: a stretch of a clip between two picture changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    /// `c1s3`: clip 1, shot 3 (what a model refers to).
    pub id: String,
    /// Index into [`VideoContext::clips`].
    pub clip: usize,
    /// Media time of the clip, seconds.
    pub start: f64,
    pub end: f64,
    /// How much the picture moves, 0 (still) to 1 (a lot).
    pub motion: f64,
    /// Average brightness, 0 (black) to 1 (white).
    pub brightness: f64,
    /// How colourful, 0 (grey) to 1.
    pub colorfulness: f64,
    /// Average sound level, 0 (silent) to 1 (loud); 0 when the clip has no sound.
    pub loudness: f64,
    /// Share of the shot with speech in it (from the transcript), 0..1.
    pub speech_ratio: f64,
    /// The words spoken in the shot, if the clip has a transcript.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speech: Option<String>,
    /// What the picture shows (image labels from on-device vision), most likely first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
}

impl Shot {
    pub fn seconds(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}

/// Spoken words with their media times, for cutting between sentences.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sentence {
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// Who says it, when the transcript names its speakers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
}

/// One clip of footage (a media item of the project).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClipContext {
    /// `c1`, `c2`…
    pub id: String,
    pub name: String,
    pub seconds: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_audio: bool,
    pub shots: Vec<Shot>,
    /// Sentences of the transcript, in media time (empty without one).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sentences: Vec<Sentence>,
    /// Beats of the clip's own music, media seconds (only measured for a music video).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beats: Vec<f64>,
}

/// A music track the user offered (their own library), by file name and the moods it suits.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MusicTrack {
    /// `m1`, `m2`…
    pub id: String,
    pub name: String,
    pub seconds: f64,
    /// Moods guessed from the folder and file name (`upbeat`, `chill`…).
    pub moods: Vec<String>,
}

/// A sticker image the user offered (their own library), by file name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StickerAsset {
    /// `k1`, `k2`…
    pub id: String,
    pub name: String,
}

/// All the footage of one auto edit.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VideoContext {
    pub clips: Vec<ClipContext>,
    /// The user's own music, if they set a music folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub music: Vec<MusicTrack>,
    /// The user's own stickers, if they set a sticker folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stickers: Vec<StickerAsset>,
}

impl VideoContext {
    pub fn total_seconds(&self) -> f64 {
        self.clips.iter().map(|c| c.seconds).sum()
    }

    pub fn shots(&self) -> impl Iterator<Item = &Shot> {
        self.clips.iter().flat_map(|c| c.shots.iter())
    }

    pub fn shot(&self, id: &str) -> Option<&Shot> {
        self.shots().find(|s| s.id.eq_ignore_ascii_case(id.trim()))
    }

    /// Share of all footage that has speech, 0..1.
    pub fn speech_ratio(&self) -> f64 {
        let total: f64 = self.shots().map(Shot::seconds).sum();
        if total <= 0.0 {
            return 0.0;
        }
        self.shots().map(|s| s.speech_ratio * s.seconds()).sum::<f64>() / total
    }

    /// Every label and clip name, for picking styles automatically.
    pub fn words(&self) -> Vec<String> {
        let mut w: Vec<String> = self.shots().flat_map(|s| s.labels.iter().cloned()).collect();
        w.extend(self.clips.iter().map(|c| c.name.clone()));
        for c in &self.clips {
            for s in &c.sentences {
                w.extend(s.text.split_whitespace().map(str::to_string));
            }
        }
        w
    }

    /// Most of the footage is taller than wide.
    pub fn mostly_vertical(&self) -> bool {
        let tall: f64 = self.clips.iter().filter(|c| c.height > c.width).map(|c| c.seconds).sum();
        tall * 2.0 > self.total_seconds()
    }
}
