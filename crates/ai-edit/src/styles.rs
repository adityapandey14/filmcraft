//! Editing style presets and style mixing.
//!
//! Each preset describes how a popular kind of edit is usually cut: how long shots last, which
//! transitions join them and how often, where the speed changes, how often the picture punches in,
//! the colour look and whether captions run. A mix ("reels 60, travel 40") blends the presets:
//! numbers are averaged by weight, transition choices are pooled by weight, and a choice that can't
//! be averaged (frame shape, look) comes from the heaviest style.

use serde::{Deserialize, Serialize};

/// The frame shape of the edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Aspect {
    /// 9:16, 1080 × 1920: Reels, Shorts, TikTok, Stories.
    #[serde(rename = "9:16")]
    Vertical,
    /// 16:9, 1920 × 1080: YouTube, TV, most cameras.
    #[serde(rename = "16:9")]
    Wide,
    /// 1:1, 1080 × 1080.
    #[serde(rename = "1:1")]
    Square,
    /// 4:5, 1080 × 1350: feed posts.
    #[serde(rename = "4:5")]
    Portrait,
    /// The first clip's own frame size.
    #[serde(rename = "source")]
    Source,
}

impl Aspect {
    pub const ALL: [Aspect; 5] = [Aspect::Vertical, Aspect::Wide, Aspect::Square, Aspect::Portrait, Aspect::Source];

    /// `9:16`, `16:9`, `1:1`, `4:5` or `source`.
    pub fn label(self) -> &'static str {
        match self {
            Aspect::Vertical => "9:16",
            Aspect::Wide => "16:9",
            Aspect::Square => "1:1",
            Aspect::Portrait => "4:5",
            Aspect::Source => "source",
        }
    }

    /// Parse a label (`9:16`, `vertical`, `16x9`…).
    pub fn parse(s: &str) -> Option<Aspect> {
        let n = s.trim().to_ascii_lowercase().replace(['x', '/', ' '], ":");
        match n.as_str() {
            "9:16" | "vertical" | "portrait9:16" | "reel" | "reels" | "shorts" => Some(Aspect::Vertical),
            "16:9" | "wide" | "landscape" | "horizontal" => Some(Aspect::Wide),
            "1:1" | "square" => Some(Aspect::Square),
            "4:5" | "portrait" | "feed" => Some(Aspect::Portrait),
            "source" | "original" | "auto" | "" => Some(Aspect::Source),
            _ => None,
        }
    }

    /// Frame size, or `None` for [`Aspect::Source`].
    pub fn size(self) -> Option<(u32, u32)> {
        match self {
            Aspect::Vertical => Some((1080, 1920)),
            Aspect::Wide => Some((1920, 1080)),
            Aspect::Square => Some((1080, 1080)),
            Aspect::Portrait => Some((1080, 1350)),
            Aspect::Source => None,
        }
    }
}

/// The colour looks the Color Grading effect offers (its Creative ▸ Look choices).
pub const LOOKS: &[&str] = &["None", "Teal & Orange", "Warm Film", "Cool Blue", "Bleach Bypass", "Faded Matte", "Monochrome", "Golden Hour", "Night"];

/// The transitions an auto edit uses, by effect id ("cut" is a plain cut).
pub const TRANSITIONS: &[&str] = &[
    "cut",
    "cross_dissolve",
    "film_dissolve",
    "dip_to_black",
    "dip_to_white",
    "whip",
    "push",
    "slide",
    "cross_zoom",
    "zoom_blur",
    "flash",
    "glitch",
    "light_leak",
    "blur_dissolve",
    "morph_cut",
];

/// Everything a style says about an edit. Mixed styles are a `StyleParams` too.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleParams {
    pub aspect: Aspect,
    /// Length of the finished edit, in seconds (the footage may be shorter).
    pub target_seconds: f64,
    /// Typical shot length, in seconds.
    pub shot_seconds: f64,
    pub min_shot_seconds: f64,
    pub max_shot_seconds: f64,
    /// 0 prefers calm shots, 1 prefers shots with the most movement.
    pub energy: f64,
    /// Transition ids with their weights ("cut" for a plain cut).
    pub transitions: Vec<(String, f64)>,
    /// Share of the edits that get a transition (the rest are cuts).
    pub transition_rate: f64,
    /// Transition length in frames.
    pub transition_frames: f64,
    /// Share of the shots slowed down, and their speed in percent.
    pub slow_rate: f64,
    pub slow_speed: f64,
    /// Share of the shots sped up, and their speed in percent.
    pub fast_rate: f64,
    pub fast_speed: f64,
    /// Share of the shots that punch in, and the punch-in scale in percent (100 = none).
    pub zoom_rate: f64,
    pub zoom_scale: f64,
    /// One of [`LOOKS`].
    pub look: String,
    /// Look intensity, percent.
    pub look_intensity: f64,
    /// Vignette amount, 0 (none) to 1 (strong).
    pub vignette: f64,
    /// Saturation, percent (100 = unchanged).
    pub saturation: f64,
    /// Contrast, -100 to 100.
    pub contrast: f64,
    /// Captions from the speech (when the footage has a transcript).
    pub captions: bool,
    /// A short title over the first shot.
    pub hook_title: bool,
    /// Open on the strongest shot.
    pub hook_first: bool,
    /// Keep whole spoken passages, don't cut inside them, and drop the silent parts.
    pub keep_speech: bool,
    /// 1 keeps the footage in recorded order, 0 orders shots by strength.
    pub chronological: f64,
    /// Background music: 0 none, 0.5 only where nobody speaks, 1 under the whole edit.
    pub music_coverage: f64,
    /// The music's mood (one of [`crate::plan::MOODS`]) when the footage's topic doesn't suggest another.
    pub music_mood: String,
    /// Music level, dB.
    pub music_db: f64,
    /// Meme stickers: about how many per piece (0 none, 0.15 one piece in seven).
    pub sticker_rate: f64,
    /// A cold open: the strongest moments, up to this many seconds, played once more at the start
    /// before the edit runs in order (0 for none).
    #[serde(default)]
    pub teaser_seconds: f64,
    /// One continuous stretch of talk (a clip of a conversation) rather than the best lines from
    /// all over the footage.
    #[serde(default)]
    pub one_moment: bool,
    /// A clip's own song plays whole under the edit and the pictures are cut on its beats.
    #[serde(default)]
    pub keep_song: bool,
    /// Words that mark the line to open on ("result", "verdict"): a line with one is the hook.
    #[serde(default)]
    pub hook_words: Vec<String>,
    /// A scripted scene shot in several takes: the dialogue is cut back and forth in speaking
    /// order, with no speed changes or effects. Without it the planner still does so when the
    /// transcripts show two or more people, each talking in their own takes.
    #[serde(default)]
    pub dialogue: bool,
}

/// One preset.
#[derive(Clone, Debug)]
pub struct StylePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// Words in image labels, clip names or speech that suggest this style ("auto" picks by them).
    pub keywords: &'static [&'static str],
    pub params: StyleParams,
}

fn tr(list: &[(&str, f64)]) -> Vec<(String, f64)> {
    list.iter().map(|(id, w)| ((*id).to_string(), *w)).collect()
}

/// All presets, in menu order.
pub fn presets() -> Vec<StylePreset> {
    vec![
        StylePreset {
            id: "reels",
            name: "Reels / TikTok",
            description: "Vertical, fast and punchy: a hook first, quick cuts on the action, whip and zoom transitions, punch-ins, bold colour and captions",
            keywords: &["selfie", "dance", "outfit", "fashion", "party", "friends", "trend"],
            params: StyleParams {
                aspect: Aspect::Vertical,
                target_seconds: 30.0,
                shot_seconds: 1.2,
                min_shot_seconds: 0.4,
                max_shot_seconds: 2.5,
                energy: 0.8,
                transitions: tr(&[("cut", 0.55), ("whip", 0.15), ("cross_zoom", 0.12), ("flash", 0.1), ("glitch", 0.08)]),
                transition_rate: 0.35,
                transition_frames: 8.0,
                slow_rate: 0.1,
                slow_speed: 60.0,
                fast_rate: 0.1,
                fast_speed: 150.0,
                zoom_rate: 0.45,
                zoom_scale: 115.0,
                look: "Teal & Orange".into(),
                look_intensity: 60.0,
                vignette: 0.0,
                saturation: 115.0,
                contrast: 15.0,
                captions: true,
                hook_title: true,
                hook_first: true,
                keep_speech: false,
                chronological: 0.3,
                music_coverage: 1.0,
                music_mood: "upbeat".into(),
                music_db: -10.0,
                sticker_rate: 0.15,
                teaser_seconds: 0.0,
                one_moment: false,
                keep_song: false,
                hook_words: Vec::new(),
                dialogue: false,
            },
        },
        StylePreset {
            id: "shorts",
            name: "YouTube Shorts",
            description: "Vertical and story-led: a strong hook, steady pace, punch-ins on key moments and captions all the way",
            keywords: &["talking", "tutorial", "review", "unboxing"],
            params: StyleParams {
                aspect: Aspect::Vertical,
                target_seconds: 45.0,
                shot_seconds: 1.8,
                min_shot_seconds: 0.6,
                max_shot_seconds: 4.0,
                energy: 0.65,
                transitions: tr(&[("cut", 0.7), ("whip", 0.1), ("cross_zoom", 0.1), ("flash", 0.1)]),
                transition_rate: 0.2,
                transition_frames: 8.0,
                slow_rate: 0.05,
                slow_speed: 70.0,
                fast_rate: 0.05,
                fast_speed: 150.0,
                zoom_rate: 0.4,
                zoom_scale: 112.0,
                look: "None".into(),
                look_intensity: 0.0,
                vignette: 0.0,
                saturation: 110.0,
                contrast: 10.0,
                captions: true,
                hook_title: true,
                hook_first: true,
                keep_speech: true,
                chronological: 0.6,
                music_coverage: 0.8,
                music_mood: "upbeat".into(),
                music_db: -16.0,
                sticker_rate: 0.1,
                teaser_seconds: 0.0,
                one_moment: false,
                keep_song: false,
                hook_words: Vec::new(),
                dialogue: false,
            },
        },
        StylePreset {
            id: "podcast",
            name: "Podcast (full episode)",
            description: "Wide talking-head edit: silences dropped, cuts only between sentences, gentle alternating punch-ins to keep it alive, clean colour and captions",
            keywords: &["microphone", "podcast", "interview", "studio", "conversation", "headphones"],
            params: StyleParams {
                aspect: Aspect::Wide,
                target_seconds: 3600.0,
                shot_seconds: 8.0,
                min_shot_seconds: 2.0,
                max_shot_seconds: 25.0,
                energy: 0.1,
                transitions: tr(&[("cut", 0.85), ("morph_cut", 0.15)]),
                transition_rate: 0.1,
                transition_frames: 6.0,
                slow_rate: 0.0,
                slow_speed: 100.0,
                fast_rate: 0.0,
                fast_speed: 100.0,
                zoom_rate: 0.5,
                zoom_scale: 118.0,
                look: "None".into(),
                look_intensity: 0.0,
                vignette: 0.0,
                saturation: 100.0,
                contrast: 5.0,
                captions: true,
                hook_title: false,
                hook_first: false,
                keep_speech: true,
                chronological: 1.0,
                music_coverage: 0.3,
                music_mood: "chill".into(),
                music_db: -22.0,
                sticker_rate: 0.0,
                teaser_seconds: 0.0,
                one_moment: false,
                keep_song: false,
                hook_words: Vec::new(),
                dialogue: false,
            },
        },
        StylePreset {
            id: "podcast_clip",
            name: "Podcast clip (vertical)",
            description: "The best minute of a podcast for Reels or Shorts: vertical crop, a hook first, tight cuts between sentences, punch-ins and big captions",
            keywords: &["microphone", "podcast", "interview"],
            params: StyleParams {
                aspect: Aspect::Vertical,
                target_seconds: 60.0,
                shot_seconds: 4.0,
                min_shot_seconds: 1.5,
                max_shot_seconds: 10.0,
                energy: 0.3,
                transitions: tr(&[("cut", 0.9), ("flash", 0.1)]),
                transition_rate: 0.1,
                transition_frames: 4.0,
                slow_rate: 0.0,
                slow_speed: 100.0,
                fast_rate: 0.0,
                fast_speed: 100.0,
                zoom_rate: 0.6,
                zoom_scale: 120.0,
                look: "None".into(),
                look_intensity: 0.0,
                vignette: 0.0,
                saturation: 105.0,
                contrast: 10.0,
                captions: true,
                hook_title: true,
                hook_first: true,
                keep_speech: true,
                chronological: 0.8,
                music_coverage: 0.6,
                music_mood: "chill".into(),
                music_db: -22.0,
                sticker_rate: 0.1,
                teaser_seconds: 0.0,
                one_moment: false,
                keep_song: false,
                hook_words: Vec::new(),
                dialogue: false,
            },
        },
        StylePreset {
            id: "vlog",
            name: "Vlog",
            description: "Natural jump-cut vlog: talking parts kept, pauses cut, B-roll between, light punch-ins and captions",
            keywords: &["selfie", "street", "city", "cafe", "room", "talking"],
            params: StyleParams {
                aspect: Aspect::Wide,
                target_seconds: 480.0,
                shot_seconds: 3.0,
                min_shot_seconds: 0.8,
                max_shot_seconds: 8.0,
                energy: 0.5,
                transitions: tr(&[("cut", 0.85), ("whip", 0.1), ("cross_dissolve", 0.05)]),
                transition_rate: 0.15,
                transition_frames: 8.0,
                slow_rate: 0.05,
                slow_speed: 70.0,
                fast_rate: 0.1,
                fast_speed: 200.0,
                zoom_rate: 0.3,
                zoom_scale: 112.0,
                look: "None".into(),
                look_intensity: 0.0,
                vignette: 0.0,
                saturation: 105.0,
                contrast: 5.0,
                captions: true,
                hook_title: false,
                hook_first: true,
                keep_speech: true,
                chronological: 1.0,
                music_coverage: 0.6,
                music_mood: "chill".into(),
                music_db: -20.0,
                sticker_rate: 0.08,
                teaser_seconds: 0.0,
                one_moment: false,
                keep_song: false,
                hook_words: Vec::new(),
                dialogue: false,
            },
        },
        StylePreset {
            id: "travel",
            name: "Trip / travel film",
            description: "Travel montage: places in the order you saw them, flowing dissolves and whips, a little slow motion and hyperlapse, golden warm colour",
            keywords: &[
                "beach",
                "sea",
                "ocean",
                "mountain",
                "landscape",
                "sky",
                "sunset",
                "sunrise",
                "city",
                "lake",
                "forest",
                "airplane",
                "airport",
                "hotel",
                "waterfall",
                "temple",
                "road",
                "outdoor",
            ],
            params: StyleParams {
                aspect: Aspect::Wide,
                target_seconds: 90.0,
                shot_seconds: 2.5,
                min_shot_seconds: 1.0,
                max_shot_seconds: 5.0,
                energy: 0.5,
                transitions: tr(&[("cut", 0.4), ("cross_dissolve", 0.2), ("whip", 0.15), ("light_leak", 0.15), ("film_dissolve", 0.1)]),
                transition_rate: 0.4,
                transition_frames: 12.0,
                slow_rate: 0.15,
                slow_speed: 70.0,
                fast_rate: 0.15,
                fast_speed: 250.0,
                zoom_rate: 0.1,
                zoom_scale: 108.0,
                look: "Golden Hour".into(),
                look_intensity: 70.0,
                vignette: 0.3,
                saturation: 115.0,
                contrast: 10.0,
                captions: false,
                hook_title: true,
                hook_first: true,
                keep_speech: false,
                chronological: 0.8,
                music_coverage: 1.0,
                music_mood: "epic".into(),
                music_db: -8.0,
                sticker_rate: 0.03,
                teaser_seconds: 0.0,
                one_moment: false,
                keep_song: false,
                hook_words: Vec::new(),
                dialogue: false,
            },
        },
        StylePreset {
            id: "riding",
            name: "Riding / moto / bike",
            description: "Ride edit: high-speed action first, speed ramps between slow motion and fast, whip and zoom-blur transitions, gritty high-contrast colour",
            keywords: &["motorcycle", "bike", "bicycle", "helmet", "road", "highway", "car", "vehicle", "racing", "dirt", "offroad", "speed"],
            params: StyleParams {
                aspect: Aspect::Wide,
                target_seconds: 60.0,
                shot_seconds: 1.5,
                min_shot_seconds: 0.5,
                max_shot_seconds: 3.0,
                energy: 1.0,
                transitions: tr(&[("cut", 0.45), ("whip", 0.2), ("zoom_blur", 0.15), ("flash", 0.1), ("glitch", 0.1)]),
                transition_rate: 0.4,
                transition_frames: 6.0,
                slow_rate: 0.2,
                slow_speed: 40.0,
                fast_rate: 0.2,
                fast_speed: 200.0,
                zoom_rate: 0.3,
                zoom_scale: 112.0,
                look: "Bleach Bypass".into(),
                look_intensity: 70.0,
                vignette: 0.4,
                saturation: 90.0,
                contrast: 30.0,
                captions: false,
                hook_title: false,
                hook_first: true,
                keep_speech: false,
                chronological: 0.5,
                music_coverage: 1.0,
                music_mood: "energetic".into(),
                music_db: -8.0,
                sticker_rate: 0.06,
                teaser_seconds: 0.0,
                one_moment: false,
                keep_song: false,
                hook_words: Vec::new(),
                dialogue: false,
            },
        },
        StylePreset {
            id: "wedding",
            name: "Wedding / marriage film",
            description: "Wedding highlight film: unhurried shots, slow motion on the moments, soft dissolves and dips to white, warm filmic colour, story in order",
            keywords: &[
                "wedding", "bride", "groom", "dress", "ring", "flower", "bouquet", "ceremony", "church", "temple", "mandap", "saree", "veil", "cake", "dancing",
            ],
            params: StyleParams {
                aspect: Aspect::Wide,
                target_seconds: 180.0,
                shot_seconds: 4.0,
                min_shot_seconds: 2.0,
                max_shot_seconds: 8.0,
                energy: 0.2,
                transitions: tr(&[("cross_dissolve", 0.45), ("film_dissolve", 0.25), ("dip_to_white", 0.15), ("cut", 0.15)]),
                transition_rate: 0.7,
                transition_frames: 24.0,
                slow_rate: 0.45,
                slow_speed: 60.0,
                fast_rate: 0.0,
                fast_speed: 100.0,
                zoom_rate: 0.05,
                zoom_scale: 105.0,
                look: "Warm Film".into(),
                look_intensity: 60.0,
                vignette: 0.3,
                saturation: 95.0,
                contrast: -5.0,
                captions: false,
                hook_title: false,
                hook_first: false,
                keep_speech: false,
                chronological: 0.9,
                music_coverage: 1.0,
                music_mood: "romantic".into(),
                music_db: -10.0,
                sticker_rate: 0.0,
                teaser_seconds: 0.0,
                one_moment: false,
                keep_song: false,
                hook_words: Vec::new(),
                dialogue: false,
            },
        },
        StylePreset {
            id: "cinematic",
            name: "Cinematic",
            description: "Film-style edit: long, steady shots, slow motion, dissolves and dips to black, teal-and-orange grade with a vignette",
            keywords: &["landscape", "sky", "night", "silhouette", "portrait"],
            params: StyleParams {
                aspect: Aspect::Wide,
                target_seconds: 120.0,
                shot_seconds: 4.5,
                min_shot_seconds: 2.0,
                max_shot_seconds: 9.0,
                energy: 0.3,
                transitions: tr(&[("cut", 0.5), ("cross_dissolve", 0.25), ("dip_to_black", 0.15), ("film_dissolve", 0.1)]),
                transition_rate: 0.4,
                transition_frames: 18.0,
                slow_rate: 0.3,
                slow_speed: 80.0,
                fast_rate: 0.0,
                fast_speed: 100.0,
                zoom_rate: 0.05,
                zoom_scale: 105.0,
                look: "Teal & Orange".into(),
                look_intensity: 80.0,
                vignette: 0.5,
                saturation: 100.0,
                contrast: 15.0,
                captions: false,
                hook_title: false,
                hook_first: false,
                keep_speech: false,
                chronological: 0.7,
                music_coverage: 1.0,
                music_mood: "epic".into(),
                music_db: -10.0,
                sticker_rate: 0.0,
                teaser_seconds: 0.0,
                one_moment: false,
                keep_song: false,
                hook_words: Vec::new(),
                dialogue: false,
            },
        },
        StylePreset {
            id: "music_video",
            name: "Music video / beat edit",
            description: "Rhythm edit: very short shots, flashes and glitches, frequent punch-ins, moody cool colour",
            keywords: &["concert", "stage", "guitar", "music", "dance", "club", "lights"],
            params: StyleParams {
                aspect: Aspect::Wide,
                target_seconds: 60.0,
                shot_seconds: 0.8,
                min_shot_seconds: 0.3,
                max_shot_seconds: 2.0,
                energy: 0.9,
                transitions: tr(&[("cut", 0.5), ("flash", 0.2), ("glitch", 0.15), ("cross_zoom", 0.15)]),
                transition_rate: 0.3,
                transition_frames: 4.0,
                slow_rate: 0.1,
                slow_speed: 50.0,
                fast_rate: 0.1,
                fast_speed: 200.0,
                zoom_rate: 0.4,
                zoom_scale: 115.0,
                look: "Cool Blue".into(),
                look_intensity: 60.0,
                vignette: 0.3,
                saturation: 110.0,
                contrast: 25.0,
                captions: false,
                hook_title: false,
                hook_first: true,
                keep_speech: false,
                chronological: 0.2,
                music_coverage: 1.0,
                music_mood: "energetic".into(),
                music_db: -6.0,
                sticker_rate: 0.0,
                teaser_seconds: 0.0,
                one_moment: false,
                keep_song: false,
                hook_words: Vec::new(),
                dialogue: false,
            },
        },
        StylePreset {
            id: "sports",
            name: "Sports / action highlights",
            description: "Highlight reel: the biggest moments first, slow-motion replays, push and whip transitions, punchy contrast",
            keywords: &["sport", "ball", "football", "soccer", "cricket", "basketball", "tennis", "stadium", "skate", "surf", "ski", "gym", "running"],
            params: StyleParams {
                aspect: Aspect::Wide,
                target_seconds: 60.0,
                shot_seconds: 2.0,
                min_shot_seconds: 0.6,
                max_shot_seconds: 4.0,
                energy: 0.95,
                transitions: tr(&[("cut", 0.55), ("whip", 0.2), ("push", 0.15), ("flash", 0.1)]),
                transition_rate: 0.3,
                transition_frames: 8.0,
                slow_rate: 0.35,
                slow_speed: 50.0,
                fast_rate: 0.05,
                fast_speed: 150.0,
                zoom_rate: 0.3,
                zoom_scale: 112.0,
                look: "None".into(),
                look_intensity: 0.0,
                vignette: 0.2,
                saturation: 110.0,
                contrast: 25.0,
                captions: false,
                hook_title: false,
                hook_first: true,
                keep_speech: false,
                chronological: 0.4,
                music_coverage: 1.0,
                music_mood: "energetic".into(),
                music_db: -10.0,
                sticker_rate: 0.1,
                teaser_seconds: 0.0,
                one_moment: false,
                keep_song: false,
                hook_words: Vec::new(),
                dialogue: false,
            },
        },
        StylePreset {
            id: "documentary",
            name: "Documentary",
            description: "Calm, story-first edit: long shots, speech kept whole, plain cuts and the odd dissolve, natural colour and captions",
            keywords: &["interview", "people", "street", "nature", "animal", "history"],
            params: StyleParams {
                aspect: Aspect::Wide,
                target_seconds: 300.0,
                shot_seconds: 6.0,
                min_shot_seconds: 2.5,
                max_shot_seconds: 15.0,
                energy: 0.3,
                transitions: tr(&[("cut", 0.75), ("cross_dissolve", 0.25)]),
                transition_rate: 0.2,
                transition_frames: 15.0,
                slow_rate: 0.05,
                slow_speed: 80.0,
                fast_rate: 0.0,
                fast_speed: 100.0,
                zoom_rate: 0.1,
                zoom_scale: 106.0,
                look: "None".into(),
                look_intensity: 0.0,
                vignette: 0.1,
                saturation: 100.0,
                contrast: 5.0,
                captions: true,
                hook_title: false,
                hook_first: false,
                keep_speech: true,
                chronological: 1.0,
                music_coverage: 0.5,
                music_mood: "emotional".into(),
                music_db: -22.0,
                sticker_rate: 0.0,
                teaser_seconds: 0.0,
                one_moment: false,
                keep_song: false,
                hook_words: Vec::new(),
                dialogue: false,
            },
        },
    ]
}

/// The preset with this id (case and `-`/`_`/space insensitive), or a close name.
pub fn find(id: &str) -> Option<StylePreset> {
    let key = normalize(id);
    let aliases: &[(&str, &str)] = &[
        ("tiktok", "reels"),
        ("instagram", "reels"),
        ("reel", "reels"),
        ("short", "shorts"),
        ("youtubeshorts", "shorts"),
        ("trip", "travel"),
        ("holiday", "travel"),
        ("vacation", "travel"),
        ("ride", "riding"),
        ("moto", "riding"),
        ("motorcycle", "riding"),
        ("bike", "riding"),
        ("biking", "riding"),
        ("marriage", "wedding"),
        ("shaadi", "wedding"),
        ("film", "cinematic"),
        ("movie", "cinematic"),
        ("music", "music_video"),
        ("beat", "music_video"),
        ("sport", "sports"),
        ("action", "sports"),
        ("highlights", "sports"),
        ("doc", "documentary"),
        ("podcastclip", "podcast_clip"),
        ("clip", "podcast_clip"),
    ];
    let key = aliases.iter().find(|(a, _)| *a == key).map(|(_, to)| normalize(to)).unwrap_or(key);
    presets().into_iter().find(|p| normalize(p.id) == key || normalize(p.name) == key)
}

fn normalize(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// A style and its weight in a mix.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StyleWeight {
    pub style: String,
    pub weight: f64,
}

/// Parse `reels`, `reels+travel` or `reels:60,travel:40` (also `reels=60 travel=40`).
/// Unknown names are errors; weights default to equal.
pub fn parse_mix(spec: &str) -> Result<Vec<StyleWeight>, String> {
    let mut out = Vec::new();
    for part in spec.split(['+', ',', ';', ' ']).map(str::trim).filter(|p| !p.is_empty()) {
        let (name, weight) = match part.split_once([':', '=', '@']) {
            Some((n, w)) => (n.trim(), w.trim().trim_end_matches('%').parse::<f64>().map_err(|_| format!("bad weight in `{part}`"))?),
            None => (part, 1.0),
        };
        if name.eq_ignore_ascii_case("auto") {
            out.push(StyleWeight { style: "auto".into(), weight });
            continue;
        }
        let preset = find(name).ok_or_else(|| format!("unknown style `{name}` (styles: {})", presets().iter().map(|p| p.id).collect::<Vec<_>>().join(", ")))?;
        if !(weight.is_finite() && weight >= 0.0) {
            return Err(format!("the weight of `{name}` must be a number of 0 or more"));
        }
        out.push(StyleWeight { style: preset.id.to_string(), weight });
    }
    if out.is_empty() {
        return Err("name at least one style".into());
    }
    Ok(out)
}

/// Pick styles for footage from its words (image labels, clip names, speech): the presets whose
/// keywords appear most, up to two, weighted by how often. Speech-heavy footage leans to podcast or
/// vlog. Falls back to `travel` when nothing matches (it suits most mixed footage).
pub fn auto_mix(words: &[String], speech_ratio: f64, vertical_footage: bool) -> Vec<StyleWeight> {
    let words: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let mut scores: Vec<(&'static str, f64)> = presets()
        .iter()
        .map(|p| {
            let hits = p.keywords.iter().map(|k| words.iter().filter(|w| w.contains(k)).count()).sum::<usize>();
            (p.id, hits as f64)
        })
        .filter(|(_, s)| *s > 0.0)
        .collect();
    if speech_ratio > 0.5 {
        let talk = if vertical_footage { "podcast_clip" } else { "podcast" };
        scores.push((talk, (words.len() as f64).max(3.0) * speech_ratio));
    }
    scores.sort_by(|a, b| b.1.total_cmp(&a.1));
    // podcast and podcast_clip don't mix with each other
    scores.dedup_by(|a, b| a.0.starts_with("podcast") && b.0.starts_with("podcast"));
    scores.truncate(2);
    if scores.is_empty() {
        let id = if vertical_footage { "reels" } else { "travel" };
        return vec![StyleWeight { style: id.into(), weight: 1.0 }];
    }
    scores.into_iter().map(|(id, w)| StyleWeight { style: id.into(), weight: w }).collect()
}

/// Blend the styles of a mix into one set of parameters. Weights are normalised; a mix with no
/// positive weight counts every style equally. `auto` entries must be resolved first (they are
/// skipped here).
pub fn mix(weights: &[StyleWeight]) -> Option<StyleParams> {
    let found: Vec<(StyleParams, f64)> = weights.iter().filter_map(|w| find(&w.style).map(|p| (p.params, w.weight.max(0.0)))).collect();
    if found.is_empty() {
        return None;
    }
    let total: f64 = found.iter().map(|(_, w)| w).sum();
    let found: Vec<(StyleParams, f64)> = if total > 0.0 {
        found.into_iter().map(|(p, w)| (p, w / total)).collect()
    } else {
        found.iter().map(|(p, _)| (p.clone(), 1.0 / found.len() as f64)).collect()
    };
    let heaviest = found.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(p, _)| p.clone())?;
    let avg = |f: &dyn Fn(&StyleParams) -> f64| found.iter().map(|(p, w)| f(p) * w).sum::<f64>();
    let vote = |f: &dyn Fn(&StyleParams) -> bool| found.iter().filter(|(p, _)| f(p)).map(|(_, w)| w).sum::<f64>() >= 0.5;
    let mut transitions: Vec<(String, f64)> = Vec::new();
    for (p, w) in &found {
        for (id, tw) in &p.transitions {
            match transitions.iter_mut().find(|(t, _)| t == id) {
                Some(e) => e.1 += tw * w,
                None => transitions.push((id.clone(), tw * w)),
            }
        }
    }
    transitions.sort_by(|a, b| b.1.total_cmp(&a.1));
    // A look the heavier styles don't share keeps its intensity in proportion to its weight.
    let look_weight: f64 = found.iter().filter(|(p, _)| p.look == heaviest.look).map(|(_, w)| w).sum();
    Some(StyleParams {
        aspect: heaviest.aspect,
        target_seconds: avg(&|p| p.target_seconds),
        shot_seconds: avg(&|p| p.shot_seconds),
        min_shot_seconds: avg(&|p| p.min_shot_seconds),
        max_shot_seconds: avg(&|p| p.max_shot_seconds),
        energy: avg(&|p| p.energy),
        transitions,
        transition_rate: avg(&|p| p.transition_rate),
        transition_frames: avg(&|p| p.transition_frames),
        slow_rate: avg(&|p| p.slow_rate),
        slow_speed: weighted_speed(&found, |p| (p.slow_rate, p.slow_speed)),
        fast_rate: avg(&|p| p.fast_rate),
        fast_speed: weighted_speed(&found, |p| (p.fast_rate, p.fast_speed)),
        zoom_rate: avg(&|p| p.zoom_rate),
        zoom_scale: weighted_speed(&found, |p| (p.zoom_rate, p.zoom_scale)),
        look: heaviest.look.clone(),
        look_intensity: heaviest.look_intensity * look_weight,
        vignette: avg(&|p| p.vignette),
        saturation: avg(&|p| p.saturation),
        contrast: avg(&|p| p.contrast),
        captions: vote(&|p| p.captions),
        hook_title: vote(&|p| p.hook_title),
        hook_first: vote(&|p| p.hook_first),
        keep_speech: vote(&|p| p.keep_speech),
        chronological: avg(&|p| p.chronological),
        music_coverage: avg(&|p| p.music_coverage),
        music_mood: heaviest.music_mood.clone(),
        music_db: avg(&|p| p.music_db),
        sticker_rate: avg(&|p| p.sticker_rate),
        teaser_seconds: avg(&|p| p.teaser_seconds),
        one_moment: vote(&|p| p.one_moment),
        keep_song: vote(&|p| p.keep_song),
        hook_words: Vec::new(),
        dialogue: vote(&|p| p.dialogue),
    })
}

/// A value that only matters where its rate is above zero (a slow-motion speed), averaged over the
/// styles that use it, so a style with no slow motion doesn't pull another's 50 % up to 100 %.
fn weighted_speed(found: &[(StyleParams, f64)], f: impl Fn(&StyleParams) -> (f64, f64)) -> f64 {
    let (mut sum, mut weight) = (0.0, 0.0);
    for (p, w) in found {
        let (rate, value) = f(p);
        if rate > 0.0 {
            sum += value * w * rate;
            weight += w * rate;
        }
    }
    if weight > 0.0 { sum / weight } else { 100.0 }
}

/// A one-line description of a mix: `Reels / TikTok 60% + Trip / travel film 40%`.
pub fn describe(weights: &[StyleWeight]) -> String {
    let total: f64 = weights.iter().map(|w| w.weight.max(0.0)).sum();
    weights
        .iter()
        .map(|w| {
            let name = find(&w.style).map(|p| p.name).unwrap_or(w.style.as_str()).to_string();
            if weights.len() == 1 || total <= 0.0 { name } else { format!("{name} {:.0}%", w.weight.max(0.0) / total * 100.0) }
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_is_found_by_its_id_and_uses_known_looks_and_transitions() {
        for p in presets() {
            assert_eq!(find(p.id).map(|f| f.id), Some(p.id));
            assert!(LOOKS.contains(&p.params.look.as_str()), "{}: {}", p.id, p.params.look);
            for (t, _) in &p.params.transitions {
                assert!(TRANSITIONS.contains(&t.as_str()), "{}: {t}", p.id);
            }
            assert!(crate::plan::MOODS.contains(&p.params.music_mood.as_str()), "{}", p.id);
            assert!(p.params.min_shot_seconds <= p.params.shot_seconds && p.params.shot_seconds <= p.params.max_shot_seconds, "{}", p.id);
        }
    }

    #[test]
    fn a_mix_lies_between_its_styles() {
        let reels = find("reels").map(|p| p.params);
        let wedding = find("wedding").map(|p| p.params);
        let mixed = mix(&parse_mix("reels:50,wedding:50").unwrap_or_default());
        let (Some(r), Some(w), Some(m)) = (reels, wedding, mixed) else { panic!("presets missing") };
        assert!(m.shot_seconds > r.shot_seconds && m.shot_seconds < w.shot_seconds);
        assert!(m.transition_rate > r.transition_rate && m.transition_rate < w.transition_rate);
        // both styles' transitions are on offer
        assert!(m.transitions.iter().any(|(t, _)| t == "whip") && m.transitions.iter().any(|(t, _)| t == "dip_to_white"));
    }

    #[test]
    fn the_heavier_style_sets_the_frame_shape() {
        let m = mix(&parse_mix("reels:80,travel:20").unwrap_or_default());
        assert_eq!(m.map(|m| m.aspect), Some(Aspect::Vertical));
        let m = mix(&parse_mix("reels:20,travel:80").unwrap_or_default());
        assert_eq!(m.map(|m| m.aspect), Some(Aspect::Wide));
    }

    #[test]
    fn mixes_parse_in_every_spelling_and_unknown_styles_are_refused() {
        for spec in ["reels+travel", "reels, travel", "reels:1,travel:1", "Reels=50 Trip=50"] {
            let m = parse_mix(spec).unwrap_or_default();
            assert_eq!(m.iter().map(|w| w.style.as_str()).collect::<Vec<_>>(), ["reels", "travel"], "{spec}");
        }
        assert!(parse_mix("reels+nonsense").is_err());
        assert!(parse_mix("").is_err());
    }

    #[test]
    fn auto_picks_styles_from_what_the_footage_shows() {
        let words: Vec<String> = ["bride", "bouquet", "ring", "church"].iter().map(|s| s.to_string()).collect();
        assert_eq!(auto_mix(&words, 0.0, false).first().map(|w| w.style.as_str()), Some("wedding"));
        let words: Vec<String> = ["motorcycle", "helmet", "highway"].iter().map(|s| s.to_string()).collect();
        assert_eq!(auto_mix(&words, 0.0, false).first().map(|w| w.style.as_str()), Some("riding"));
        assert_eq!(auto_mix(&[], 0.9, false).first().map(|w| w.style.as_str()), Some("podcast"));
    }
}
