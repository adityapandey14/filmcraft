//! The upload kit: everything needed to post an edit on a video sharing site, made from the edit
//! plan and the footage summary.
//!
//! - Title options, a description and tags: drafted by the user's AI provider when one is set up,
//!   otherwise by the built-in templates of the [`VideoType`]. Both are checked against the site's
//!   limits (titles up to 100 characters, descriptions up to 5000, no angle brackets).
//! - Chapters: at least three, the first at 0:00, each 10 seconds or longer, as YouTube's
//!   chapter rules ask; titled from what each part shows or says.
//! - Thumbnail moments: the frames most likely to make a good thumbnail (well exposed, colourful,
//!   people, not blurred by motion), spread over the video.
//! - The end screen window (the last 5 to 20 seconds of a video of at least 25 seconds), the
//!   export preset and bitrate, and checks (a vertical video over 3 minutes is not a Short; a
//!   Short over one minute with a copyright claim is blocked).
//!
//! The engine renders the thumbnail frames, writes the caption file and saves the kit's files.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::context::VideoContext;
use crate::plan::EditPlan;
use crate::prompt::extract_json;
use crate::providers::{ProviderConfig, ProviderInfo, ProviderKind, build_request, parse_response};
use crate::styles::Aspect;
use crate::video_types::VideoType;
use crate::{AiError, Result};

/// Longest title the site takes, in characters.
pub const TITLE_MAX: usize = 100;
/// Longest description the site takes, in characters.
pub const DESCRIPTION_MAX: usize = 5000;
/// Tags are kept under this many characters in all, so they always fit.
pub const TAGS_MAX: usize = 500;
/// Shortest chapter, seconds.
pub const CHAPTER_MIN_SECONDS: f64 = 10.0;
/// Fewest chapters the site shows.
pub const CHAPTERS_MIN: usize = 3;
/// Most chapters the kit makes.
pub const CHAPTERS_MAX: usize = 15;
/// Longest Short, seconds.
pub const SHORT_MAX_SECONDS: f64 = 180.0;
/// A Short longer than this is blocked while it has any copyright claim.
pub const SHORT_CLAIM_SECONDS: f64 = 60.0;
/// Shortest video that can have an end screen, seconds.
pub const END_SCREEN_MIN_VIDEO: f64 = 25.0;
/// Longest end screen, seconds.
pub const END_SCREEN_SECONDS: f64 = 20.0;
/// Hashtags put in a description at most.
pub const HASHTAGS_MAX: usize = 3;

/// One chapter: where it starts in the edit and its title.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chapter {
    pub start: f64,
    pub title: String,
}

/// A good frame for the thumbnail.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThumbnailMoment {
    /// Edit time, seconds.
    pub seconds: f64,
    /// The piece it is in.
    pub segment: usize,
    /// 0..1, higher is better.
    pub score: f64,
    pub why: String,
}

/// Title options, description, tags and hashtags.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    pub titles: Vec<String>,
    pub description: String,
    pub tags: Vec<String>,
    pub hashtags: Vec<String>,
    /// A few big words for the thumbnail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_text: Option<String>,
    /// Who wrote it (`Built-in templates`, `Anthropic Claude (…)`).
    #[serde(default)]
    pub written_by: String,
    /// Why the built-in drafts were used instead of the provider's, when they were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
}

/// What the kit is made from.
pub struct KitInput<'a> {
    pub video_type: Option<&'a VideoType>,
    pub ctx: &'a VideoContext,
    pub plan: &'a EditPlan,
    /// The user's title or subject, if they gave one.
    pub user_title: Option<&'a str>,
    /// Music from the user's own folder is in the edit (it may be claimed).
    pub library_music: bool,
    /// FilmCraft's own generated music is in the edit (credited in the description).
    pub generated_music: bool,
    pub fps: f64,
}

/// Everything but the files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Kit {
    pub video_type: Option<String>,
    pub seconds: f64,
    pub aspect: String,
    pub metadata: Metadata,
    pub chapters: Vec<Chapter>,
    /// From, to (edit seconds).
    pub end_screen: Option<(f64, f64)>,
    pub thumbnails: Vec<ThumbnailMoment>,
    /// The built-in export preset that fits, if one does.
    pub export_preset: Option<String>,
    /// Recommended video bitrate for the frame size and rate, Mbit/s.
    pub video_mbps: f64,
    pub checks: Vec<String>,
}

// ---------------------------------------------------------------------------------------------
// Text helpers

/// Words that say nothing about a video's subject.
const STOP: &[&str] = &[
    "the",
    "and",
    "that",
    "this",
    "with",
    "from",
    "have",
    "just",
    "like",
    "what",
    "when",
    "your",
    "you",
    "they",
    "them",
    "there",
    "their",
    "here",
    "about",
    "really",
    "very",
    "going",
    "gonna",
    "know",
    "think",
    "yeah",
    "okay",
    "right",
    "were",
    "will",
    "would",
    "could",
    "should",
    "been",
    "into",
    "then",
    "than",
    "some",
    "more",
    "much",
    "also",
    "because",
    "where",
    "which",
    "while",
    "these",
    "those",
    "other",
    "only",
    "even",
    "over",
    "back",
    "still",
    "thing",
    "things",
    "something",
    "people",
    "want",
    "need",
    "make",
    "made",
    "look",
    "looks",
    "good",
    "great",
    "well",
    "actually",
    "maybe",
    "today",
    "video",
    "clip",
    "image",
    "frame",
    "outdoor",
    "indoor",
    "photo",
    "picture",
    "object",
    "scene",
    "camera",
    "light",
    "person",
    "does",
    "doing",
    "done",
    "before",
    "after",
    "again",
    "always",
    "almost",
    "around",
    "every",
    "above",
    "below",
    "many",
    "most",
    "being",
    "said",
    "says",
    "tomorrow",
    "yesterday",
    "thank",
    "thanks",
    "please",
    "ready",
    "wait",
    "left",
    "last",
    "next",
    "first",
    "biggest",
    "little",
    "everyone",
    "someone",
    "sure",
    "honestly",
    "pretty",
    "nice",
    "come",
    "coming",
    "came",
    "take",
    "took",
    "give",
    "gave",
    "tell",
    "told",
    "talk",
    "talking",
    "went",
    "getting",
    "gets",
];

fn is_word(w: &str) -> bool {
    w.chars().count() >= 4 && w.chars().all(char::is_alphabetic) && !STOP.contains(&w)
}

/// A clip name as a subject: `goa_beach_day2.mov` → `goa beach day2`; camera names give nothing.
fn clean_name(name: &str) -> Option<String> {
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name);
    let words: Vec<&str> = stem.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().any(char::is_alphabetic)).collect();
    let camera = ["img", "mvi", "dji", "gopr", "gopro", "vid", "pxl", "dsc", "mov", "clip", "video", "untitled", "screen", "recording"];
    let words: Vec<&str> = words.into_iter().filter(|w| !camera.contains(&w.to_ascii_lowercase().as_str())).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    // cut at a word boundary when one is near the end
    let cut: String = s.chars().take(max).collect();
    match cut.rfind(' ') {
        Some(i) if i > max * 2 / 3 => cut[..i].trim_end_matches([',', ';', ':', '-', '|']).trim_end().to_string(),
        _ => cut,
    }
}

/// Text the site takes: no angle brackets, no control characters.
fn site_text(s: &str) -> String {
    s.chars().filter(|c| *c != '<' && *c != '>' && (!c.is_control() || *c == '\n')).collect()
}

/// The words people say and labels the frames show, most frequent first.
fn frequent_words(ctx: &VideoContext, from_speech: bool) -> Vec<String> {
    let mut counts: Vec<(String, usize)> = Vec::new();
    let mut add = |w: &str| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        if !is_word(&w) {
            return;
        }
        match counts.iter_mut().find(|(x, _)| *x == w) {
            Some(e) => e.1 += 1,
            None => counts.push((w, 1)),
        }
    };
    if from_speech {
        for c in &ctx.clips {
            for s in &c.sentences {
                s.text.split_whitespace().for_each(&mut add);
            }
        }
    } else {
        for sh in ctx.shots() {
            sh.labels.iter().for_each(|l| add(l));
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    // a word said once is no subject ("almost", "around")
    let min = if from_speech { 2 } else { 1 };
    counts.into_iter().filter(|(_, n)| *n >= min).map(|(w, _)| w).collect()
}

/// The video's subject: the user's title, else a meaningful clip name, else what the frames show
/// most, else what is said most.
pub fn topic(ctx: &VideoContext, user_title: Option<&str>) -> String {
    if let Some(t) = user_title.map(str::trim).filter(|t| !t.is_empty()) {
        return t.to_string();
    }
    if let Some(n) = ctx.clips.iter().find_map(|c| clean_name(&c.name)) {
        return capitalise(&n);
    }
    if let Some(w) = frequent_words(ctx, false).first() {
        return capitalise(w);
    }
    if let Some(w) = frequent_words(ctx, true).first() {
        return capitalise(w);
    }
    "My video".into()
}

/// `0:00` (or `0:00:00` when the video is an hour or longer).
pub fn timestamp(seconds: f64, long: bool) -> String {
    let t = seconds.max(0.0).floor() as u64;
    let (h, m, s) = (t / 3600, (t % 3600) / 60, t % 60);
    if long { format!("{h}:{m:02}:{s:02}") } else { format!("{:02}:{s:02}", t / 60) }
}

/// The chapters as description lines, `00:00 Intro`.
pub fn chapter_lines(chapters: &[Chapter], seconds: f64) -> String {
    let long = seconds >= 3600.0;
    chapters.iter().map(|c| format!("{} {}", timestamp(c.start, long), c.title)).collect::<Vec<_>>().join("\n")
}

// ---------------------------------------------------------------------------------------------
// Chapters

/// The words a run of pieces says or shows: a short phrase from the first sentence spoken in it,
/// else its most common label, else its clip's name.
fn part_title(ctx: &VideoContext, plan: &EditPlan, from: usize, to: usize) -> Option<String> {
    let segs = plan.segments.get(from..to)?;
    for sg in segs {
        let Some(clip) = ctx.clips.get(sg.clip) else { continue };
        if let Some(s) = clip.sentences.iter().find(|s| s.start >= sg.start - 0.2 && s.start < sg.end) {
            let mut words: Vec<&str> = s.text.split_whitespace().take(6).collect();
            // end at a clause ("Today is a big day, I" → "Today is a big day") and not on a little word
            if let Some(k) = words.iter().position(|w| w.ends_with([',', '.', '!', '?', ';', ':']))
                && k >= 1
            {
                words.truncate(k + 1);
            }
            let small = ["a", "an", "the", "i", "to", "of", "and", "is", "it", "we", "you", "at", "on", "for", "that", "with", "my", "our", "in", "so", "but"];
            while words.len() > 2 && words.last().is_some_and(|w| small.contains(&w.to_lowercase().as_str())) {
                words.pop();
            }
            if words.len() >= 2 {
                let phrase = words.join(" ");
                return Some(capitalise(phrase.trim_end_matches(['.', ',', '!', '?', ';', ':'])));
            }
        }
    }
    let mut labels: Vec<(String, usize)> = Vec::new();
    for sg in segs {
        if let Some(sh) = ctx.shot(&sg.shot) {
            for l in sh.labels.iter().take(2) {
                let l = l.to_lowercase();
                if !is_word(&l) {
                    continue;
                }
                match labels.iter_mut().find(|(x, _)| *x == l) {
                    Some(e) => e.1 += 1,
                    None => labels.push((l, 1)),
                }
            }
        }
    }
    labels.sort_by_key(|l| std::cmp::Reverse(l.1));
    if let Some((l, _)) = labels.first() {
        return Some(capitalise(l));
    }
    segs.first().and_then(|sg| ctx.clips.get(sg.clip)).and_then(|c| clean_name(&c.name)).map(|n| capitalise(&n))
}

/// Chapters for the edit: an intro over the hook (when the type has a long hook), then parts of
/// about even length that start where the footage changes clip or subject. Empty when the video
/// can't hold three chapters of 10 seconds.
pub fn chapters(plan: &EditPlan, ctx: &VideoContext, video_type: Option<&VideoType>) -> Vec<Chapter> {
    let total = plan.edit_seconds();
    // Shorts and clips show no chapters
    if video_type.is_some_and(|t| !t.chapters) || plan.segments.is_empty() || total < CHAPTER_MIN_SECONDS * CHAPTERS_MIN as f64 {
        return Vec::new();
    }
    let starts = plan.segment_starts();
    let wanted = ((total / 120.0).round() as usize).clamp(CHAPTERS_MIN, CHAPTERS_MAX);
    let target = (total / wanted as f64).max(CHAPTER_MIN_SECONDS);
    // where each chapter's pieces start
    let mut bounds: Vec<usize> = vec![0];
    let hook = video_type.map(|t| t.hook_seconds).unwrap_or(0.0);
    let mut k0 = 0;
    if hook >= CHAPTER_MIN_SECONDS
        && total >= hook + CHAPTER_MIN_SECONDS * 2.0
        && let Some(k) = starts.iter().position(|s| *s >= hook - 0.01)
        && k > 0
        && starts[k] >= CHAPTER_MIN_SECONDS
    {
        bounds.push(k);
        k0 = k;
    }
    let mut last = k0;
    for k in (k0 + 1)..plan.segments.len() {
        let elapsed = starts[k] - starts[last];
        let left = total - starts[k];
        if left < CHAPTER_MIN_SECONDS || elapsed < CHAPTER_MIN_SECONDS {
            continue;
        }
        let changes = plan.segments[k].clip != plan.segments[k - 1].clip || {
            let a = ctx.shot(&plan.segments[k].shot).and_then(|s| s.labels.first());
            let b = ctx.shot(&plan.segments[k - 1].shot).and_then(|s| s.labels.first());
            a.is_some() && a != b
        };
        if (elapsed >= target * 0.7 && changes) || elapsed >= target * 1.4 {
            bounds.push(k);
            last = k;
        }
    }
    if bounds.len() < CHAPTERS_MIN {
        // too few natural breaks: split by time at piece starts
        bounds = vec![0];
        for k in 1..plan.segments.len() {
            let prev = bounds.last().map(|b| starts[*b]).unwrap_or(0.0);
            if starts[k] - prev >= target && total - starts[k] >= CHAPTER_MIN_SECONDS {
                bounds.push(k);
            }
        }
    }
    if bounds.len() < CHAPTERS_MIN {
        return Vec::new();
    }
    let id = video_type.map(|t| t.id).unwrap_or("");
    let has_intro = bounds.get(1).is_some_and(|b| *b == k0 && k0 > 0);
    let mut used: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for (n, &b) in bounds.iter().enumerate() {
        let end = bounds.get(n + 1).copied().unwrap_or(plan.segments.len());
        let words = part_title(ctx, plan, b, end);
        let number = if has_intro { n } else { n + 1 };
        let mut title = if n == 0 && has_intro {
            "Intro".to_string()
        } else {
            match (id, words) {
                // the speaker's own numbering wins ("Step two, add…", "And number one, lemons"); a
                // count of our own would disagree with it, so a part without one gets none
                ("tutorial", Some(w)) => from_word(&w, "step ").unwrap_or(w),
                ("listicle", Some(w)) => from_word(&w, "number ").unwrap_or(w),
                ("tutorial", None) => format!("Step {number}"),
                (_, Some(w)) => w,
                (_, None) => format!("Part {number}"),
            }
        };
        title = truncate_chars(&site_text(&title), 48);
        if used.contains(&title) {
            // the same name again (one long clip): it joins the chapter before when enough are left
            if out.len() + bounds.len() - n > CHAPTERS_MIN {
                continue;
            }
            title = format!("{title}, part {number}");
        }
        used.push(title.clone());
        out.push(Chapter { start: if n == 0 { 0.0 } else { starts[b] }, title });
    }
    out
}

/// `text` from the first `word` on, capitalised ("And number one, lemons" → "Number one, lemons").
fn from_word(text: &str, word: &str) -> Option<String> {
    let i = text.to_lowercase().find(word)?;
    text.get(i..).map(capitalise)
}

/// What keeps chapters from showing: the site needs the first at 0:00, at least three, in order,
/// each at least 10 seconds long.
pub fn chapter_problems(chapters: &[Chapter], seconds: f64) -> Vec<String> {
    let mut out = Vec::new();
    if chapters.is_empty() {
        return out;
    }
    if chapters.len() < CHAPTERS_MIN {
        out.push(format!("chapters need at least {CHAPTERS_MIN} timestamps"));
    }
    if chapters.first().is_some_and(|c| c.start > 0.0) {
        out.push("the first chapter must start at 0:00".into());
    }
    for (k, c) in chapters.iter().enumerate() {
        let end = chapters.get(k + 1).map(|n| n.start).unwrap_or(seconds);
        if end - c.start < CHAPTER_MIN_SECONDS {
            out.push(format!("chapter \"{}\" is shorter than 10 seconds", c.title));
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Thumbnails

/// The best thumbnail moments, best first and at least a tenth of the video apart.
pub fn thumbnail_moments(plan: &EditPlan, ctx: &VideoContext, count: usize) -> Vec<ThumbnailMoment> {
    let starts = plan.segment_starts();
    let total = plan.edit_seconds();
    let people = ["person", "people", "face", "man", "woman", "child", "girl", "boy", "selfie", "portrait", "crowd", "bride", "groom", "adult"];
    let mut scored: Vec<ThumbnailMoment> = plan
        .segments
        .iter()
        .enumerate()
        .filter(|(_, sg)| sg.edit_seconds() >= 0.5)
        .map(|(k, sg)| {
            let sh = ctx.shot(&sg.shot);
            let bright = sh.map(|s| s.brightness).unwrap_or(0.5);
            let colour = sh.map(|s| s.colorfulness).unwrap_or(0.3);
            let motion = sh.map(|s| s.motion).unwrap_or(0.3);
            let has_people = sh.is_some_and(|s| s.labels.iter().any(|l| people.iter().any(|p| l.to_lowercase().contains(p))));
            let exposure = 1.0 - ((bright - 0.55).abs() * 2.2).min(1.0);
            let sharp = 1.0 - ((motion - 0.35).max(0.0) * 1.6).min(1.0);
            let mut score = exposure * 0.35 + colour.clamp(0.0, 1.0) * 0.3 + sharp * 0.2;
            let mut why = Vec::new();
            if exposure > 0.7 {
                why.push("well exposed");
            }
            if colour > 0.45 {
                why.push("colourful");
            }
            if sharp > 0.8 {
                why.push("sharp");
            }
            if has_people {
                score += 0.15;
                why.push("people in frame");
            }
            if k == 0 {
                score += 0.05;
                why.push("the hook");
            }
            // two fifths in: past the transition, before the cut
            let at = starts.get(k).copied().unwrap_or(0.0) + sg.edit_seconds() * 0.4;
            ThumbnailMoment {
                seconds: at,
                segment: k,
                score: score.clamp(0.0, 1.0),
                why: if why.is_empty() { "best of the rest".into() } else { why.join(", ") },
            }
        })
        .collect();
    scored.sort_by(|a, b| b.score.total_cmp(&a.score));
    let gap = total / 10.0;
    let mut out: Vec<ThumbnailMoment> = Vec::new();
    for m in scored {
        if out.len() >= count {
            break;
        }
        if out.iter().all(|o| (o.seconds - m.seconds).abs() >= gap) {
            out.push(m);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Metadata

fn hashtag(s: &str) -> Option<String> {
    let t: String = s.split_whitespace().map(capitalise).collect::<String>().chars().filter(|c| c.is_alphanumeric()).collect();
    (t.chars().count() >= 2).then(|| format!("#{t}"))
}

/// The spoken lines of the edit, in edit order, as one text.
fn edit_speech(plan: &EditPlan, ctx: &VideoContext, max_chars: usize) -> String {
    let mut out = String::new();
    for sg in &plan.segments {
        let Some(clip) = ctx.clips.get(sg.clip) else { continue };
        for s in clip.sentences.iter().filter(|s| s.start >= sg.start - 0.2 && s.start < sg.end) {
            if out.chars().count() + s.text.chars().count() + 1 > max_chars {
                return out;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(s.text.trim());
        }
    }
    out
}

/// Tags: the subject, what the frames show, the type's own; under [`TAGS_MAX`] characters.
fn make_tags(topic: &str, ctx: &VideoContext, video_type: Option<&VideoType>, extra: &[String]) -> Vec<String> {
    let mut candidates: Vec<String> = vec![topic.to_lowercase()];
    candidates.extend(extra.iter().map(|t| t.trim().trim_start_matches('#').to_lowercase()));
    candidates.extend(frequent_words(ctx, false).into_iter().take(6));
    if let Some(t) = video_type {
        candidates.extend(t.tags.iter().map(|s| s.to_string()));
        candidates.extend(t.tags.iter().take(2).filter(|s| !repeats_topic(&format!("{{topic}} {s}"), topic)).map(|s| format!("{} {s}", topic.to_lowercase())));
    }
    candidates.extend(frequent_words(ctx, true).into_iter().take(4));
    let mut out: Vec<String> = Vec::new();
    let mut len = 0;
    for c in candidates {
        let c = truncate_chars(&site_text(c.trim()), 60);
        if c.chars().count() < 2 || out.contains(&c) {
            continue;
        }
        let add = c.chars().count() + if out.is_empty() { 0 } else { 1 };
        if len + add > TAGS_MAX {
            continue;
        }
        len += add;
        out.push(c);
    }
    out
}

/// A title pattern that would say the subject's own words twice ("Study with me with me",
/// "Breakout stream stream highlights").
fn repeats_topic(pattern: &str, topic: &str) -> bool {
    let topic = topic.to_lowercase();
    let words = |s: &str| s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let t = words(&topic);
    let Some((before, after)) = pattern.to_lowercase().split_once("{topic}").map(|(a, b)| (a.to_string(), b.to_string())) else { return false };
    let (b, a) = (words(&before), words(&after));
    let phrase_in_topic = |w: &[String]| w.len() >= 2 && format!(" {} ", t.join(" ")).contains(&format!(" {} ", w.join(" ")));
    // the subject's last words open what follows it, or its first words close what comes before
    let overlap_after = (1..=a.len().min(t.len())).any(|n| t[t.len() - n..] == a[..n]);
    let overlap_before = (1..=b.len().min(t.len())).any(|n| b[b.len() - n..] == t[..n]);
    overlap_after || overlap_before || phrase_in_topic(&a) || phrase_in_topic(&b)
}

/// Titles, description and tags from the type's templates, with no model.
pub fn builtin_metadata(input: &KitInput, chapters: &[Chapter]) -> Metadata {
    let topic = topic(input.ctx, input.user_title);
    let vt = input.video_type;
    let patterns: &[&str] = vt.map(|t| t.titles).unwrap_or(&["{topic}"]);
    let mut titles: Vec<String> = Vec::new();
    if let Some(t) = input.user_title.map(str::trim).filter(|t| !t.is_empty()) {
        titles.push(t.to_string());
    }
    for p in patterns {
        if repeats_topic(p, &topic) {
            continue;
        }
        let t = p.replace("{topic}", &topic);
        if !titles.contains(&t) {
            titles.push(t);
        }
    }
    // too few left (the subject already says what the patterns add): plain ones that always fit
    let minutes = (input.plan.edit_seconds() / 60.0).round().max(1.0);
    for t in [format!("{topic}: full video"), format!("{topic} ({minutes:.0} min)")] {
        if titles.len() < 3 && !titles.contains(&t) {
            titles.push(t);
        }
    }
    titles.truncate(4);
    let speech = edit_speech(input.plan, input.ctx, 300);
    let summary = if speech.chars().count() >= 40 {
        truncate_chars(&speech, 280)
    } else {
        // what the frames show, as a plain line for viewers
        let seen: Vec<String> = frequent_words(input.ctx, false).into_iter().filter(|w| !topic.to_lowercase().contains(w.as_str())).take(3).collect();
        match seen.as_slice() {
            [] => format!("{topic}."),
            [a] => format!("{topic}. Featuring {a}."),
            [rest @ .., last] => format!("{topic}. Featuring {} and {last}.", rest.join(", ")),
        }
    };
    let mut hashtags: Vec<String> = Vec::new();
    for h in [Some(topic.clone()), vt.and_then(|t| t.tags.first()).map(|s| s.to_string())].into_iter().flatten() {
        if let Some(h) = hashtag(&h)
            && !hashtags.contains(&h)
        {
            hashtags.push(h);
        }
    }
    if vt.is_some_and(VideoType::is_short) && !hashtags.iter().any(|h| h.eq_ignore_ascii_case("#shorts")) {
        hashtags.push("#Shorts".into());
    }
    hashtags.truncate(HASHTAGS_MAX);
    let mut m = Metadata {
        titles,
        description: summary,
        tags: make_tags(&topic, input.ctx, vt, &[]),
        hashtags,
        thumbnail_text: Some(truncate_chars(&topic.to_uppercase(), 24)),
        written_by: "Built-in templates".into(),
        fallback: None,
    };
    finish_description(&mut m, input, chapters);
    m
}

/// Put the chapters, the music credit and the hashtags under the description text and fit it to
/// the site's limits. The chapter lines are always the kit's own, so their times are right.
fn finish_description(m: &mut Metadata, input: &KitInput, chapters: &[Chapter]) {
    let seconds = input.plan.edit_seconds();
    let body = m.description.replace("{{CHAPTERS}}", "");
    // drop any timestamps a model wrote itself
    let body: Vec<&str> = body.lines().filter(|l| !looks_like_timestamp(l)).collect();
    let mut parts = vec![body.join("\n").trim().to_string()];
    if !chapters.is_empty() {
        parts.push(format!("Chapters\n{}", chapter_lines(chapters, seconds)));
    }
    if input.generated_music {
        parts.push("Music: original music made with FilmCraft.".into());
    }
    let tags: Vec<String> = m.hashtags.iter().take(HASHTAGS_MAX).cloned().collect();
    if !tags.is_empty() && !parts.iter().any(|p| tags.iter().all(|t| p.contains(t.as_str()))) {
        parts.push(tags.join(" "));
    }
    let text = site_text(&parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("\n\n"));
    m.description = truncate_chars(&text, DESCRIPTION_MAX);
}

fn looks_like_timestamp(line: &str) -> bool {
    let first = line.split_whitespace().next().unwrap_or("");
    let parts: Vec<&str> = first.split(':').collect();
    parts.len() >= 2 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// Fit a model's (or anyone's) metadata to the site's limits.
pub fn sanitize(m: &mut Metadata) {
    m.titles = m.titles.iter().map(|t| truncate_chars(site_text(t).trim(), TITLE_MAX)).filter(|t| !t.is_empty()).collect();
    m.titles.dedup();
    m.titles.truncate(5);
    let mut seen = Vec::new();
    let mut len = 0;
    for t in std::mem::take(&mut m.tags) {
        let t = truncate_chars(site_text(t.trim().trim_start_matches('#')).trim(), 60);
        if t.is_empty() || seen.contains(&t) {
            continue;
        }
        let add = t.chars().count() + usize::from(!seen.is_empty());
        if len + add > TAGS_MAX {
            continue;
        }
        len += add;
        seen.push(t);
    }
    m.tags = seen;
    m.hashtags = m.hashtags.iter().filter_map(|h| hashtag(h.trim_start_matches('#'))).take(HASHTAGS_MAX).collect();
    m.thumbnail_text = m.thumbnail_text.as_deref().map(|t| truncate_chars(site_text(t).trim(), 32)).filter(|t| !t.is_empty());
}

/// The prompt that asks a model for the metadata.
pub fn metadata_prompt(input: &KitInput, chapters: &[Chapter], draft: &Metadata) -> (String, String) {
    let system = "You write the title, description and tags for a video creator's upload to a video sharing site. \
        Answer with one JSON object only: {\"titles\":[3 to 5 strings],\"description\":string,\"tags\":[strings],\"hashtags\":[up to 3 strings],\"thumbnailText\":string}. \
        Titles: under 70 characters when possible and never over 100, specific and curiosity-raising, honest about what the video shows, no clickbait lies, no angle brackets. \
        Description: the first two lines say what the video is about and why to watch, with the main keywords; then a short paragraph; then write {{CHAPTERS}} on its own line where the chapter list goes. No links, no invented facts, no angle brackets. \
        Tags: 8 to 15 search phrases. thumbnailText: 2 to 4 big words for the thumbnail. Write in the language the speakers use."
        .to_string();
    let mut user = String::new();
    if let Some(t) = input.video_type {
        user.push_str(&format!("Video type: {} ({}).\n", t.name, t.description));
    }
    user.push_str(&format!("Length: {}.\n", timestamp(input.plan.edit_seconds(), input.plan.edit_seconds() >= 3600.0)));
    if let Some(t) = input.user_title.map(str::trim).filter(|t| !t.is_empty()) {
        user.push_str(&format!("The creator's own title or subject: {t}\n"));
    }
    let labels: Vec<String> = frequent_words(input.ctx, false).into_iter().take(15).collect();
    if !labels.is_empty() {
        user.push_str(&format!("What the frames show: {}.\n", labels.join(", ")));
    }
    let names: Vec<String> = input.ctx.clips.iter().filter_map(|c| clean_name(&c.name)).take(10).collect();
    if !names.is_empty() {
        user.push_str(&format!("Clip names: {}.\n", names.join("; ")));
    }
    let speech = edit_speech(input.plan, input.ctx, 3000);
    if !speech.is_empty() {
        user.push_str(&format!("What is said in the edit:\n{speech}\n"));
    }
    if !chapters.is_empty() {
        user.push_str(&format!("Chapters (kept as they are):\n{}\n", chapter_lines(chapters, input.plan.edit_seconds())));
    }
    if let Ok(d) = serde_json::to_string(&serde_json::json!({"titles": draft.titles, "tags": draft.tags})) {
        user.push_str(&format!("A plain draft to improve on: {d}\n"));
    }
    (system, user)
}

/// Read a model's metadata answer.
pub fn parse_metadata(answer: &str) -> std::result::Result<Metadata, String> {
    let json = extract_json(answer).ok_or("the answer holds no JSON object")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("the answer's JSON doesn't parse: {e}"))?;
    let strings = |key: &str| -> Vec<String> {
        match v.get(key) {
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(str::to_string).collect(),
            Some(Value::String(s)) => s.split(',').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(),
            _ => Vec::new(),
        }
    };
    let titles = {
        let mut t = strings("titles");
        if t.is_empty() {
            t = strings("title");
        }
        t
    };
    if titles.is_empty() {
        return Err("the answer has no titles".into());
    }
    Ok(Metadata {
        titles,
        description: v.get("description").and_then(Value::as_str).unwrap_or_default().to_string(),
        tags: strings("tags"),
        hashtags: strings("hashtags"),
        thumbnail_text: v.get("thumbnailText").or_else(|| v.get("thumbnail_text")).and_then(Value::as_str).map(str::to_string),
        written_by: String::new(),
        fallback: None,
    })
}

/// Metadata from the provider, or the built-in drafts with the reason when it can't. Never fails.
pub fn make_metadata(input: &KitInput, chapters: &[Chapter], provider: &ProviderInfo, config: &ProviderConfig, t: &mut crate::planner::Transports) -> Metadata {
    let draft = builtin_metadata(input, chapters);
    if provider.kind == ProviderKind::Builtin {
        return draft;
    }
    let model = if config.model.trim().is_empty() { provider.default_model.to_string() } else { config.model.trim().to_string() };
    let by = if model.is_empty() || model == "system" { provider.name.to_string() } else { format!("{} ({model})", provider.name) };
    match ask(input, chapters, &draft, provider, config, t) {
        Ok(mut m) => {
            if m.description.trim().is_empty() {
                m.description = draft.description.clone();
            }
            if m.tags.is_empty() {
                m.tags = draft.tags.clone();
            }
            if m.hashtags.is_empty() {
                m.hashtags = draft.hashtags.clone();
            }
            sanitize(&mut m);
            if m.titles.is_empty() {
                return Metadata { fallback: Some(format!("{by}: no usable title")), ..draft };
            }
            finish_description(&mut m, input, chapters);
            m.written_by = by;
            m
        }
        Err(e) => Metadata { fallback: Some(format!("{by}: {e}")), ..draft },
    }
}

fn ask(
    input: &KitInput,
    chapters: &[Chapter],
    draft: &Metadata,
    provider: &ProviderInfo,
    config: &ProviderConfig,
    t: &mut crate::planner::Transports,
) -> Result<Metadata> {
    let (system, user) = metadata_prompt(input, chapters, draft);
    let answer = match provider.kind {
        ProviderKind::Apple => (t.apple)(&system, &user)?,
        _ => {
            let http = build_request(provider, config, &system, &user, &[])?;
            let (status, body) = (t.http)(&http)?;
            parse_response(provider.kind, status, &body)?
        }
    };
    parse_metadata(&answer).map_err(AiError::BadAnswer)
}

// ---------------------------------------------------------------------------------------------
// The kit

/// Recommended video bitrate (Mbit/s) for SDR uploads by frame height and rate, from YouTube's
/// recommended upload encoding settings.
pub fn recommended_mbps(width: u32, height: u32, fps: f64) -> f64 {
    let lines = width.min(height);
    let high = fps > 31.0;
    let (std, hfr) = match lines {
        l if l >= 4320 => (120.0, 180.0),
        l if l >= 2160 => (40.0, 60.0),
        l if l >= 1440 => (16.0, 24.0),
        l if l >= 1080 => (8.0, 12.0),
        l if l >= 720 => (5.0, 7.5),
        l if l >= 480 => (2.5, 4.0),
        _ => (1.0, 1.5),
    };
    if high { hfr } else { std }
}

/// The end screen window: the last 20 seconds (at most) of a video of at least 25 seconds.
pub fn end_screen_window(seconds: f64) -> Option<(f64, f64)> {
    (seconds >= END_SCREEN_MIN_VIDEO).then(|| ((seconds - END_SCREEN_SECONDS).max(0.0), seconds))
}

/// What could go wrong when posting.
pub fn checks(input: &KitInput, seconds: f64, chapters: &[Chapter]) -> Vec<String> {
    let mut out = Vec::new();
    let aspect = input.plan.aspect;
    let vertical = matches!(aspect, Aspect::Vertical | Aspect::Square);
    let wants_short = input.video_type.is_some_and(VideoType::is_short);
    if wants_short && !vertical {
        out.push(format!("The frame is {}: only vertical or square videos count as Shorts, so this one posts as a regular video", aspect.label()));
    }
    if vertical && seconds > SHORT_MAX_SECONDS {
        out.push(format!("The video is {:.0} seconds long: Shorts can be up to 3 minutes, so it posts as a regular video", seconds));
    }
    if vertical && seconds > SHORT_CLAIM_SECONDS && seconds <= SHORT_MAX_SECONDS && input.library_music {
        out.push("This Short is over one minute and uses music from your own folder: a Short over one minute with any copyright claim is blocked, so use music you own or FilmCraft's generated music".into());
    }
    if input.video_type.is_some_and(|t| t.end_screen) && seconds < END_SCREEN_MIN_VIDEO {
        out.push("The video is shorter than 25 seconds, so it can't have an end screen".into());
    }
    if input.video_type.is_some_and(|t| t.chapters) && chapters.is_empty() {
        out.push("No chapters: the site needs at least three, each 10 seconds or longer, so the video is too short or has one long part".into());
    }
    out.extend(chapter_problems(chapters, seconds));
    out
}

/// Put the kit together (the metadata comes from [`make_metadata`] or [`builtin_metadata`]).
pub fn build_kit(input: &KitInput, metadata: Metadata, chapters: Vec<Chapter>, frame: (u32, u32), thumbnails: usize) -> Kit {
    let seconds = input.plan.edit_seconds();
    let (w, h) = frame;
    let export_preset = match input.plan.aspect {
        Aspect::Vertical => Some("YouTube Shorts 1080×1920".to_string()),
        Aspect::Wide if w.min(h) >= 2160 => Some("YouTube 2160p 4K Ultra HD".to_string()),
        Aspect::Wide => Some("YouTube 1080p Full HD".to_string()),
        _ => None,
    };
    let end_screen =
        if input.video_type.is_none_or(|t| t.end_screen) && !input.video_type.is_some_and(VideoType::is_short) { end_screen_window(seconds) } else { None };
    Kit {
        video_type: input.video_type.map(|t| t.id.to_string()),
        seconds,
        aspect: input.plan.aspect.label().to_string(),
        checks: checks(input, seconds, &chapters),
        thumbnails: thumbnail_moments(input.plan, input.ctx, thumbnails),
        metadata,
        chapters,
        end_screen,
        export_preset,
        video_mbps: recommended_mbps(w, h, input.fps),
    }
}

impl Kit {
    /// The kit as a short upload guide (`upload-guide.md`).
    pub fn guide(&self, captions_file: Option<&str>, thumbnail_files: &[String]) -> String {
        let mut s = String::from("# Upload guide\n\n");
        let long = self.seconds >= 3600.0;
        s.push_str(&format!("Length {} · frame {}", timestamp(self.seconds, long), self.aspect));
        if let Some(t) = &self.video_type {
            s.push_str(&format!(" · video type {t}"));
        }
        s.push_str("\n\n## Export\n\n");
        match &self.export_preset {
            Some(p) => s.push_str(&format!("File ▸ Export with the preset \"{p}\" (MP4, H.264, AAC).\n")),
            None => s.push_str("Export as MP4 with H.264 video and AAC audio at the sequence's frame size.\n"),
        }
        s.push_str(&format!("Recommended video bitrate for this size and frame rate: about {} Mbit/s; audio 48 kHz stereo.\n", self.video_mbps));
        s.push_str("\n## Title (pick one)\n\n");
        for t in &self.metadata.titles {
            s.push_str(&format!("- {t}\n"));
        }
        s.push_str("\n## Description\n\nIn description.txt (chapters included).\n");
        if !self.chapters.is_empty() {
            s.push_str("\n## Chapters\n\n");
            s.push_str(&chapter_lines(&self.chapters, self.seconds));
            s.push('\n');
        }
        s.push_str("\n## Tags\n\n");
        s.push_str(&self.metadata.tags.join(", "));
        s.push('\n');
        s.push_str("\n## Thumbnail\n\n");
        if thumbnail_files.is_empty() {
            s.push_str("No frames were saved.\n");
        } else {
            for (f, m) in thumbnail_files.iter().zip(&self.thumbnails) {
                s.push_str(&format!("- {f}: at {} ({})\n", timestamp(m.seconds, long), m.why));
            }
        }
        if let Some(t) = &self.metadata.thumbnail_text {
            s.push_str(&format!("Big text idea for the thumbnail: {t}\n"));
        }
        if let Some(c) = captions_file {
            s.push_str(&format!("\n## Captions\n\nUpload {c} as the subtitles of the video.\n"));
        }
        if let Some((a, b)) = self.end_screen {
            s.push_str(&format!(
                "\n## End screen\n\nFrom {} to {}: keep this part free of important text so end screen elements fit.\n",
                timestamp(a, long),
                timestamp(b, long)
            ));
        }
        if !self.checks.is_empty() {
            s.push_str("\n## Check before posting\n\n");
            for c in &self.checks {
                s.push_str(&format!("- {c}\n"));
            }
        }
        s.push_str(&format!("\nWritten by: {}", self.metadata.written_by));
        if let Some(f) = &self.metadata.fallback {
            s.push_str(&format!(" (the AI model couldn't write it: {f})"));
        }
        s.push('\n');
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{ClipContext, Sentence, Shot};
    use crate::plan::Segment;
    use crate::video_types;

    fn footage(shots: usize, secs: f64) -> (VideoContext, EditPlan) {
        let shot_list: Vec<Shot> = (0..shots)
            .map(|k| Shot {
                id: format!("c1s{}", k + 1),
                clip: 0,
                start: k as f64 * secs,
                end: (k + 1) as f64 * secs,
                motion: if k % 3 == 0 { 0.9 } else { 0.2 },
                brightness: if k % 4 == 1 { 0.55 } else { 0.15 },
                colorfulness: 0.5,
                labels: vec![if k < shots / 2 { "beach".into() } else { "mountain".into() }],
                ..Default::default()
            })
            .collect();
        let segments = shot_list
            .iter()
            .map(|s| Segment { shot: s.id.clone(), clip: 0, start: s.start, end: s.end, speed: 100.0, transition: None, zoom: 100.0, caption: None })
            .collect();
        let sentences = vec![Sentence { start: 0.5, end: 3.0, text: "Welcome to our trip to the coast of Goa".into(), speaker: None }];
        let ctx = VideoContext {
            clips: vec![ClipContext {
                id: "c1".into(),
                name: "goa_trip.mov".into(),
                seconds: shots as f64 * secs,
                width: 1920,
                height: 1080,
                fps: 30.0,
                shots: shot_list,
                sentences,
                ..Default::default()
            }],
            ..Default::default()
        };
        let plan = EditPlan {
            title: None,
            aspect: Aspect::Wide,
            look: "None".into(),
            look_intensity: 0.0,
            vignette: 0.0,
            saturation: 100.0,
            contrast: 0.0,
            captions: false,
            transition_frames: 0,
            segments,
            music: Vec::new(),
            stickers: Vec::new(),
            notes: None,
            song: None,
        };
        (ctx, plan)
    }

    #[test]
    fn chapter_titles_keep_the_speakers_numbering() {
        assert_eq!(from_word("And number one, lemons", "number ").as_deref(), Some("Number one, lemons"));
        assert_eq!(from_word("Here we go", "number "), None);
    }

    #[test]
    fn titles_dont_say_the_subject_twice() {
        assert!(repeats_topic("{topic} with me", "Study with me"));
        assert!(repeats_topic("{topic} stream highlights", "Breakout stream"));
        assert!(repeats_topic("{topic} with me (real time)", "Study with me"));
        assert!(!repeats_topic("{topic} | vlog", "Market day"));
    }

    #[test]
    fn chapters_follow_the_site_rules() {
        let (ctx, plan) = footage(60, 6.0);
        let vt = video_types::find("travel_vlog");
        let ch = chapters(&plan, &ctx, vt.as_ref());
        assert!(ch.len() >= CHAPTERS_MIN, "{ch:?}");
        assert!(chapter_problems(&ch, plan.edit_seconds()).is_empty(), "{ch:?}");
        assert!(ch.windows(2).all(|w| w[0].start < w[1].start));
        // a clip too short for three chapters gets none
        let (ctx, plan) = footage(4, 5.0);
        assert!(chapters(&plan, &ctx, vt.as_ref()).is_empty()); // nor does a type the site shows no chapters for, however long
        let (ctx, plan) = footage(60, 6.0);
        assert!(chapters(&plan, &ctx, video_types::find("short").as_ref()).is_empty());
    }

    #[test]
    fn thumbnails_prefer_well_exposed_frames_and_spread_out() {
        let (ctx, plan) = footage(40, 3.0);
        let th = thumbnail_moments(&plan, &ctx, 3);
        assert_eq!(th.len(), 3);
        // the best moment is a well-exposed shot, not a dark one
        let best = ctx.shot(&plan.segments[th[0].segment].shot).map(|s| s.brightness).unwrap_or(0.0);
        assert!(best > 0.4, "{best}");
        for (a, b) in th.iter().zip(th.iter().skip(1)) {
            assert!((a.seconds - b.seconds).abs() >= plan.edit_seconds() / 10.0);
        }
    }

    #[test]
    fn metadata_fits_the_site_limits_whatever_a_model_answers() {
        let (ctx, plan) = footage(30, 4.0);
        let vt = video_types::find("vlog");
        let input = KitInput { video_type: vt.as_ref(), ctx: &ctx, plan: &plan, user_title: None, library_music: false, generated_music: true, fps: 30.0 };
        let ch = chapters(&plan, &ctx, vt.as_ref());
        let long_title = "x".repeat(300);
        let answer = format!(
            "Sure! {{\"titles\":[\"{long_title}\",\"Goa <3 trip\"],\"description\":\"Our trip.\\n00:07 wrong chapter\\n{{{{CHAPTERS}}}}\",\"tags\":[\"{}\"],\"hashtags\":[\"goa\",\"travel\",\"beach\",\"fourth\"]}}",
            "tag ".repeat(200)
        );
        let mut http = |_: &crate::providers::HttpRequest| Ok((200u16, serde_json::json!({"content":[{"type":"text","text": answer}]})));
        let mut apple = |_: &str, _: &str| Err(AiError::NotConfigured("no".into()));
        let info = crate::providers::find("claude").unwrap_or_else(|| panic!("claude"));
        let cfg = ProviderConfig { api_key: Some("k".into()), ..Default::default() };
        let m = make_metadata(&input, &ch, &info, &cfg, &mut crate::planner::Transports { http: &mut http, apple: &mut apple });
        assert!(m.fallback.is_none(), "{:?}", m.fallback);
        assert!(m.titles.iter().all(|t| t.chars().count() <= TITLE_MAX && !t.contains('<')));
        assert!(m.description.chars().count() <= DESCRIPTION_MAX);
        assert!(m.tags.join(",").chars().count() <= TAGS_MAX);
        assert!(m.hashtags.len() <= HASHTAGS_MAX);
        // the model's own timestamp is replaced by the kit's chapters, which start at 00:00
        assert!(!m.description.contains("wrong chapter"));
        assert!(m.description.contains("00:00 "));
        assert!(m.description.contains("original music made with FilmCraft"));

        // a provider that fails gives the built-in drafts and says why
        let mut down = |_: &crate::providers::HttpRequest| Err(AiError::Request("offline".into()));
        let m = make_metadata(&input, &ch, &info, &cfg, &mut crate::planner::Transports { http: &mut down, apple: &mut apple });
        assert!(m.fallback.as_deref().is_some_and(|f| f.contains("offline")));
        assert!(!m.titles.is_empty());
    }

    #[test]
    fn checks_catch_what_keeps_a_short_from_counting() {
        let (ctx, mut plan) = footage(50, 4.0); // 200 s
        plan.aspect = Aspect::Vertical;
        let vt = video_types::find("short");
        let input =
            KitInput { video_type: vt.as_ref(), ctx: &ctx, plan: &plan, user_title: Some("Goa"), library_music: true, generated_music: false, fps: 30.0 };
        let c = checks(&input, plan.edit_seconds(), &[]);
        assert!(c.iter().any(|m| m.contains("3 minutes")), "{c:?}");
        let mut wide = plan.clone();
        wide.aspect = Aspect::Wide;
        let input = KitInput { plan: &wide, ..input };
        assert!(checks(&input, 40.0, &[]).iter().any(|m| m.contains("vertical or square")));
    }
}
