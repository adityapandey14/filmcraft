//! The edit plan: which pieces of which shots, in what order, with what speed, transition, zoom,
//! caption, music and stickers. A model's plan is checked and repaired here before anything uses it.

use serde::{Deserialize, Serialize};

use crate::context::VideoContext;
use crate::styles::{Aspect, LOOKS, StyleParams, TRANSITIONS};

/// Moods of the music the planner can ask for (the built-in generator makes each of them).
pub const MOODS: &[&str] = &["upbeat", "chill", "epic", "romantic", "energetic", "funny", "tense", "emotional"];

/// The built-in stickers: id, the text drawn, its fill colour.
pub const STICKERS: &[(&str, &str, &str)] = &[
    ("lol", "LOL", "#ffd400"),
    ("wow", "WOW!", "#00e5ff"),
    ("omg", "OMG", "#ff3b6b"),
    ("bruh", "BRUH", "#b5ff3b"),
    ("wait", "WAIT FOR IT...", "#ffffff"),
    ("epic", "EPIC", "#ff8a00"),
    ("fire", "ON FIRE", "#ff5a1f"),
    ("hundred", "100%", "#ff2d2d"),
    ("mindblown", "MIND BLOWN", "#c86bff"),
    ("cute", "SO CUTE", "#ff8fd1"),
    ("nope", "NOPE", "#ff3b3b"),
    ("fail", "FAIL", "#ff3b3b"),
    ("plottwist", "PLOT TWIST", "#ffe14d"),
    ("savage", "SAVAGE", "#ff4d00"),
    ("facts", "FACTS", "#3bffb5"),
    ("love", "LOVE THIS", "#ff5c8a"),
];

/// One piece of the edit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    /// The shot it comes from (`c1s3`).
    pub shot: String,
    /// Index of the clip in the context (filled by [`EditPlan::validate`]).
    #[serde(default)]
    pub clip: usize,
    /// Media seconds of the clip.
    #[serde(rename = "in")]
    pub start: f64,
    #[serde(rename = "out")]
    pub end: f64,
    /// Percent; 100 = normal, 50 = half-speed slow motion.
    #[serde(default = "hundred")]
    pub speed: f64,
    /// Transition into this piece (one of [`TRANSITIONS`]); `cut` or none for a plain cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transition: Option<String>,
    /// Punch-in scale in percent (100 = none).
    #[serde(default = "hundred")]
    pub zoom: f64,
    /// Text over the piece (a hook title or a key line).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

fn hundred() -> f64 {
    100.0
}

impl Segment {
    /// Length on the timeline, seconds.
    pub fn edit_seconds(&self) -> f64 {
        (self.end - self.start).max(0.0) * 100.0 / self.speed.max(1.0)
    }
}

/// Background music over a run of pieces.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MusicCue {
    /// First and last piece (indices into `segments`, inclusive).
    pub from: usize,
    pub to: usize,
    /// One of [`MOODS`].
    pub mood: String,
    /// A track of the user's library (`m2`); none uses the built-in generated music.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    /// Level of the music, dB (about -18 under speech, -8 alone).
    #[serde(default = "music_db")]
    pub volume_db: f64,
    /// Lower the music while someone speaks.
    #[serde(default = "yes")]
    pub duck: bool,
    /// Why music fits here (shown to the user).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn music_db() -> f64 {
    -12.0
}
fn yes() -> bool {
    true
}

/// A sticker over a piece.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StickerCue {
    /// The piece it sits on (index into `segments`).
    pub segment: usize,
    /// Seconds into the piece (timeline time).
    #[serde(default)]
    pub offset: f64,
    #[serde(default = "sticker_seconds")]
    pub seconds: f64,
    /// A built-in sticker id ([`STICKERS`]) or a sticker of the user's library (`k3`).
    pub sticker: String,
    /// Text instead of the built-in sticker's own (short).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// `top`, `center`, `bottom`, `top-left`, `top-right`, `bottom-left` or `bottom-right`.
    #[serde(default = "center")]
    pub position: String,
    /// Why a sticker fits here (shown to the user).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn sticker_seconds() -> f64 {
    1.5
}
fn center() -> String {
    "center".into()
}

/// Positions a sticker may take.
pub const POSITIONS: &[&str] = &["top", "center", "bottom", "top-left", "top-right", "bottom-left", "bottom-right"];

/// The whole edit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditPlan {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default = "source_aspect")]
    pub aspect: Aspect,
    /// One of [`LOOKS`].
    #[serde(default = "none_look")]
    pub look: String,
    #[serde(default)]
    pub look_intensity: f64,
    #[serde(default)]
    pub vignette: f64,
    #[serde(default = "hundred")]
    pub saturation: f64,
    #[serde(default)]
    pub contrast: f64,
    /// Captions from the speech (needs a transcript).
    #[serde(default)]
    pub captions: bool,
    #[serde(default)]
    pub transition_frames: u32,
    pub segments: Vec<Segment>,
    #[serde(default)]
    pub music: Vec<MusicCue>,
    #[serde(default)]
    pub stickers: Vec<StickerCue>,
    /// The planner's own explanation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// A song from the footage played whole under the edit (a music video): the pieces then
    /// bring only their pictures.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub song: Option<SongCue>,
}

/// A stretch of one clip's sound, played without a cut from the start of the edit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SongCue {
    /// Index of the clip in the context.
    pub clip: usize,
    /// Media seconds of the clip.
    #[serde(rename = "in")]
    pub start: f64,
    #[serde(rename = "out")]
    pub end: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

fn source_aspect() -> Aspect {
    Aspect::Source
}
fn none_look() -> String {
    "None".into()
}

/// Shortest piece kept, seconds of media.
pub const MIN_SEGMENT_SECONDS: f64 = 0.25;
/// Most pieces in one plan.
pub const MAX_SEGMENTS: usize = 400;
/// Longest caption or sticker text, characters.
pub const MAX_TEXT_CHARS: usize = 80;

impl EditPlan {
    /// Length of the edit, seconds.
    pub fn edit_seconds(&self) -> f64 {
        self.segments.iter().map(Segment::edit_seconds).sum()
    }

    /// Where each piece starts on the timeline, seconds.
    pub fn segment_starts(&self) -> Vec<f64> {
        let mut t = 0.0;
        self.segments
            .iter()
            .map(|s| {
                let at = t;
                t += s.edit_seconds();
                at
            })
            .collect()
    }

    /// Check and repair a plan against the footage: drop pieces of unknown shots, keep in and out
    /// points inside their shot, clamp speeds, zooms and look settings to what the effects take,
    /// replace unknown transitions, looks, moods and stickers, and shorten long text. Returns what
    /// was repaired (empty when nothing was). Fails only when no piece is left.
    pub fn validate(&mut self, ctx: &VideoContext, style: &StyleParams) -> Result<Vec<String>, String> {
        let mut notes = Vec::new();
        let before = self.segments.len();
        let mut kept = Vec::new();
        let mut dropped_index = Vec::new();
        for (i, mut seg) in std::mem::take(&mut self.segments).into_iter().enumerate() {
            let Some(shot) = ctx.shot(&seg.shot) else {
                dropped_index.push(i);
                continue;
            };
            seg.shot = shot.id.clone();
            seg.clip = shot.clip;
            if !(seg.start.is_finite() && seg.end.is_finite()) {
                seg.start = shot.start;
                seg.end = shot.end;
            }
            // a model may give times relative to the shot: accept them when they fit inside it
            if seg.end <= shot.end - shot.start + 1e-6 && seg.start < shot.start && shot.start > 0.0 {
                seg.start += shot.start;
                seg.end += shot.start;
            }
            seg.start = seg.start.clamp(shot.start, shot.end);
            seg.end = seg.end.clamp(shot.start, shot.end);
            if seg.end < seg.start {
                std::mem::swap(&mut seg.start, &mut seg.end);
            }
            if seg.end - seg.start < MIN_SEGMENT_SECONDS {
                // widen around the middle when the shot allows, else drop it
                let mid = (seg.start + seg.end) / 2.0;
                seg.start = (mid - MIN_SEGMENT_SECONDS / 2.0).max(shot.start);
                seg.end = (seg.start + MIN_SEGMENT_SECONDS).min(shot.end);
                if seg.end - seg.start < MIN_SEGMENT_SECONDS - 1e-6 {
                    dropped_index.push(i);
                    continue;
                }
            }
            seg.speed = if seg.speed.is_finite() { seg.speed.clamp(10.0, 1000.0) } else { 100.0 };
            seg.zoom = if seg.zoom.is_finite() { seg.zoom.clamp(100.0, 160.0) } else { 100.0 };
            seg.transition = match seg.transition.take().map(|t| t.trim().to_ascii_lowercase().replace([' ', '-'], "_")) {
                None => None,
                Some(t) if t.is_empty() || t == "cut" || t == "none" => None,
                Some(t) if TRANSITIONS.contains(&t.as_str()) => Some(t),
                Some(t) => {
                    notes.push(format!("unknown transition `{t}` replaced by a cross dissolve"));
                    Some("cross_dissolve".into())
                }
            };
            seg.caption = seg.caption.take().map(|c| clip_text(c.trim())).filter(|c| !c.is_empty());
            kept.push((i, seg));
        }
        if kept.len() > MAX_SEGMENTS {
            notes.push(format!("kept the first {MAX_SEGMENTS} of {} pieces", kept.len()));
            kept.truncate(MAX_SEGMENTS);
        }
        // indices of music and stickers follow the pieces that are left
        let remap = |old: usize| -> Option<usize> { kept.iter().position(|(i, _)| *i == old) };
        let nearest = |old: usize| -> Option<usize> { kept.iter().position(|(i, _)| *i >= old).or_else(|| kept.len().checked_sub(1)) };
        if kept.is_empty() {
            return Err(format!("none of the {before} pieces named a shot of the footage"));
        }
        if !dropped_index.is_empty() {
            notes.push(format!("dropped {} piece(s) that named no shot of the footage or were too short", dropped_index.len()));
        }
        let mut music = Vec::new();
        for mut cue in std::mem::take(&mut self.music) {
            let (Some(from), Some(to)) = (nearest(cue.from), nearest(cue.to.max(cue.from))) else { continue };
            cue.from = from;
            cue.to = to.max(from);
            let mood = cue.mood.trim().to_ascii_lowercase();
            cue.mood = if MOODS.contains(&mood.as_str()) { mood } else { closest_mood(&mood).to_string() };
            if let Some(t) = cue.track.take() {
                if ctx.music.iter().any(|m| m.id.eq_ignore_ascii_case(t.trim())) {
                    cue.track = Some(t.trim().to_ascii_lowercase());
                } else {
                    notes.push(format!("music track `{t}` is not in the music folder: generated music used instead"));
                }
            }
            cue.volume_db = if cue.volume_db.is_finite() { cue.volume_db.clamp(-40.0, 0.0) } else { music_db() };
            cue.reason = cue.reason.map(|r| clip_text(r.trim()));
            music.push(cue);
        }
        // overlapping cues: a later one starts after the one before
        music.sort_by_key(|c| c.from);
        let mut last_to: Option<usize> = None;
        music.retain_mut(|c| {
            if let Some(l) = last_to {
                if c.to <= l {
                    return false;
                }
                c.from = c.from.max(l + 1);
            }
            last_to = Some(c.to);
            true
        });
        self.music = music;
        let mut stickers = Vec::new();
        for mut st in std::mem::take(&mut self.stickers) {
            let Some(seg) = remap(st.segment) else { continue };
            st.segment = seg;
            let id = st.sticker.trim().to_ascii_lowercase();
            let builtin = STICKERS.iter().any(|(s, _, _)| *s == id);
            let user = ctx.stickers.iter().any(|k| k.id.eq_ignore_ascii_case(&id));
            if !(builtin || user) {
                if st.text.as_deref().is_some_and(|t| !t.trim().is_empty()) {
                    st.sticker = "custom".into();
                } else {
                    notes.push(format!("unknown sticker `{}` dropped", st.sticker));
                    continue;
                }
            } else {
                st.sticker = id;
            }
            st.text = st.text.map(|t| clip_text(t.trim())).filter(|t| !t.is_empty());
            let seg_len = kept.get(seg).map(|(_, s)| s.edit_seconds()).unwrap_or(1.0);
            st.offset = if st.offset.is_finite() { st.offset.clamp(0.0, (seg_len - 0.2).max(0.0)) } else { 0.0 };
            st.seconds = if st.seconds.is_finite() { st.seconds.clamp(0.4, 6.0) } else { sticker_seconds() };
            let pos = st.position.trim().to_ascii_lowercase().replace(' ', "-");
            st.position = if POSITIONS.contains(&pos.as_str()) { pos } else { center() };
            st.reason = st.reason.map(|r| clip_text(r.trim()));
            stickers.push(st);
        }
        // at most one sticker every two seconds of edit, so they stay a spice
        self.segments = kept.into_iter().map(|(_, s)| s).collect();
        let max_stickers = (self.edit_seconds() / 2.0).ceil().max(1.0) as usize;
        if stickers.len() > max_stickers {
            notes.push(format!("kept {max_stickers} of {} stickers", stickers.len()));
            stickers.truncate(max_stickers);
        }
        self.stickers = stickers;
        if !LOOKS.contains(&self.look.as_str()) {
            let found = LOOKS.iter().find(|l| l.eq_ignore_ascii_case(self.look.trim()));
            self.look = found.map(|l| (*l).to_string()).unwrap_or_else(|| style.look.clone());
        }
        self.look_intensity = finite_or(self.look_intensity, style.look_intensity).clamp(0.0, 200.0);
        self.vignette = finite_or(self.vignette, style.vignette).clamp(0.0, 1.0);
        self.saturation = finite_or(self.saturation, style.saturation).clamp(0.0, 200.0);
        self.contrast = finite_or(self.contrast, style.contrast).clamp(-100.0, 100.0);
        if self.transition_frames == 0 {
            self.transition_frames = style.transition_frames.round().clamp(2.0, 60.0) as u32;
        }
        self.transition_frames = self.transition_frames.clamp(2, 60);
        self.title = self.title.take().map(|t| clip_text(t.trim())).filter(|t| !t.is_empty());
        if let Some(song) = self.song.take() {
            self.song = checked_song(song, ctx, &mut notes);
        }
        Ok(notes)
    }
}

/// A song cue kept inside its clip, or dropped when the clip has no sound or the song is too short.
fn checked_song(song: SongCue, ctx: &VideoContext, notes: &mut Vec<String>) -> Option<SongCue> {
    let Some(c) = ctx.clips.get(song.clip).filter(|c| c.has_audio) else {
        notes.push(format!("song clip {} has no sound and was left out", song.clip + 1));
        return None;
    };
    let start = finite_or(song.start, 0.0).clamp(0.0, c.seconds.max(0.0));
    let end = finite_or(song.end, c.seconds).clamp(start, c.seconds.max(start));
    if end - start < MIN_SEGMENT_SECONDS {
        notes.push("the song was too short and was left out".into());
        return None;
    }
    Some(SongCue { start, end, reason: song.reason.map(|r| clip_text(r.trim())), ..song })
}

fn finite_or(v: f64, d: f64) -> f64 {
    if v.is_finite() { v } else { d }
}

fn clip_text(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(MAX_TEXT_CHARS).collect()
}

/// The listed mood nearest a free word (`happy` → `upbeat`).
pub fn closest_mood(word: &str) -> &'static str {
    let w = word.to_ascii_lowercase();
    let table: &[(&[&str], &str)] = &[
        (&["happy", "fun", "joy", "bright", "pop", "dance", "party", "positive"], "upbeat"),
        (&["calm", "relax", "lofi", "lo-fi", "ambient", "soft", "mellow", "background"], "chill"),
        (&["cinematic", "grand", "heroic", "orchestral", "big", "inspir"], "epic"),
        (&["love", "wedding", "romance", "tender"], "romantic"),
        (&["action", "fast", "drive", "sport", "rock", "hype", "intense"], "energetic"),
        (&["comic", "comedy", "silly", "quirky", "meme", "laugh"], "funny"),
        (&["suspense", "dark", "mystery", "thrill", "scary"], "tense"),
        (&["sad", "nostalg", "touching", "heart", "memory"], "emotional"),
    ];
    table.iter().find(|(words, _)| words.iter().any(|k| w.contains(k))).map(|(_, m)| *m).unwrap_or("chill")
}

/// A listed mood as it is, else the nearest one ([`closest_mood`]).
pub fn closest_mood_or_same(word: &str) -> &'static str {
    let w = word.trim().to_ascii_lowercase();
    MOODS.iter().find(|m| **m == w).copied().unwrap_or_else(|| closest_mood(&w))
}

/// The text a sticker shows: its own `text`, else the built-in sticker's.
pub fn sticker_text(cue: &StickerCue) -> Option<String> {
    cue.text.clone().or_else(|| STICKERS.iter().find(|(id, _, _)| *id == cue.sticker).map(|(_, t, _)| (*t).to_string()))
}

/// The fill colour of a built-in sticker (yellow for custom text).
pub fn sticker_color(id: &str) -> &'static str {
    STICKERS.iter().find(|(s, _, _)| *s == id).map(|(_, _, c)| *c).unwrap_or("#ffd400")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{ClipContext, Shot};
    use crate::styles::find;

    fn ctx() -> VideoContext {
        let shot = |id: &str, a: f64, b: f64| Shot { id: id.into(), clip: 0, start: a, end: b, ..Default::default() };
        VideoContext {
            clips: vec![ClipContext {
                id: "c1".into(),
                name: "a.mov".into(),
                seconds: 10.0,
                shots: vec![shot("c1s1", 0.0, 4.0), shot("c1s2", 4.0, 10.0)],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    fn style() -> StyleParams {
        find("reels").map(|p| p.params).unwrap_or_else(|| panic!("reels"))
    }

    fn seg(shot: &str, a: f64, b: f64) -> Segment {
        Segment { shot: shot.into(), clip: 9, start: a, end: b, speed: 100.0, transition: None, zoom: 100.0, caption: None }
    }

    fn plan(segments: Vec<Segment>) -> EditPlan {
        EditPlan {
            title: None,
            aspect: Aspect::Vertical,
            look: "None".into(),
            look_intensity: 0.0,
            vignette: 0.0,
            saturation: 100.0,
            contrast: 0.0,
            captions: false,
            transition_frames: 0,
            segments,
            music: vec![],
            stickers: vec![],
            notes: None,
            song: None,
        }
    }

    #[test]
    fn pieces_stay_inside_their_shots_and_unknown_shots_are_dropped() {
        let mut p = plan(vec![seg("c1s1", -3.0, 9.0), seg("nope", 0.0, 1.0), seg("C1S2", 8.0, 5.0)]);
        let notes = p.validate(&ctx(), &style()).unwrap_or_default();
        assert_eq!(p.segments.len(), 2);
        let (a, b) = (&p.segments[0], &p.segments[1]);
        assert!(a.start >= 0.0 && a.end <= 4.0 && a.end > a.start);
        assert!(b.start >= 4.0 && b.end <= 10.0 && b.end > b.start, "reversed points are put in order");
        assert_eq!(b.clip, 0);
        assert!(!notes.is_empty());
    }

    #[test]
    fn a_plan_with_no_usable_piece_is_refused() {
        let mut p = plan(vec![seg("x", 0.0, 1.0)]);
        assert!(p.validate(&ctx(), &style()).is_err());
    }

    #[test]
    fn music_and_stickers_follow_the_pieces_that_are_left() {
        let mut p = plan(vec![seg("gone", 0.0, 1.0), seg("c1s1", 0.0, 3.0), seg("c1s2", 4.0, 9.0)]);
        p.music = vec![MusicCue { from: 0, to: 2, mood: "happy vibes".into(), track: Some("m7".into()), volume_db: 5.0, duck: true, reason: None }];
        p.stickers = vec![
            StickerCue { segment: 2, offset: 99.0, seconds: 1.0, sticker: "LOL".into(), text: None, position: "middle".into(), reason: None },
            StickerCue { segment: 0, offset: 0.0, seconds: 1.0, sticker: "lol".into(), text: None, position: "top".into(), reason: None },
        ];
        p.validate(&ctx(), &style()).unwrap_or_default();
        assert_eq!(p.music.len(), 1);
        let m = &p.music[0];
        assert!(m.from <= m.to && m.to < p.segments.len());
        assert_eq!(m.mood, "upbeat");
        assert_eq!(m.track, None, "a track that isn't in the library falls back to generated music");
        assert!(m.volume_db <= 0.0);
        assert_eq!(p.stickers.len(), 1, "the sticker on the dropped piece goes with it");
        let s = &p.stickers[0];
        assert_eq!(s.segment, 1);
        assert!(s.offset < p.segments[1].edit_seconds());
        assert_eq!(s.position, "center");
    }
}
