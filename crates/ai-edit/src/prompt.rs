//! The words sent to a model, and reading its answer back.
//!
//! The prompt holds the mixed style, the footage summary (one line per shot), the user's own
//! notes and the built-in planner's draft, and asks for one JSON object in the shape of
//! [`EditPlan`]. A compact form fits small on-device models (Apple's has a few thousand tokens).

use std::fmt::Write as _;

use crate::context::VideoContext;
use crate::plan::{EditPlan, MOODS, POSITIONS, STICKERS};
use crate::styles::{LOOKS, StyleParams, TRANSITIONS};

/// How much detail the prompt carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Budget {
    /// Small on-device models (Apple's has a 4096-token context): at most 30 shots and 30 draft
    /// pieces, short speech excerpts.
    Compact,
    /// Cloud and larger local models: up to 400 shots and longer speech.
    Full,
}

impl Budget {
    fn max_shots(self) -> usize {
        match self {
            Budget::Compact => 30,
            Budget::Full => 400,
        }
    }
    fn speech_chars(self) -> usize {
        match self {
            Budget::Compact => 60,
            Budget::Full => 220,
        }
    }
}

/// The system prompt: who the model is and the answer's exact shape.
pub fn system_prompt() -> String {
    let stickers: Vec<&str> = STICKERS.iter().map(|(id, _, _)| *id).collect();
    format!(
        "You are a professional video editor who cuts social media videos, vlogs, podcasts, travel films, ride edits and wedding films. \
You receive a summary of raw footage (clips split into shots, with how much each moves, how bright and colourful it is, how loud, what is said and what is seen) \
and an editing style. You decide which pieces to use and in what order, their speed, the transitions, punch-in zooms, on-screen text, \
where background music fits (and its mood), and where a meme sticker fits. Use music where it helps: montages, B-roll and quiet stretches; \
keep it low or out where people talk about something serious. Use stickers sparingly and only where the moment or the words are funny, surprising or impressive; \
never on emotional or serious moments.\n\
Answer with ONE JSON object and nothing else, in this shape:\n\
{{\"title\":str|null,\"look\":str,\"lookIntensity\":0-200,\"captions\":bool,\
\"segments\":[{{\"shot\":\"c1s2\",\"in\":seconds,\"out\":seconds,\"speed\":percent,\"transition\":str|null,\"zoom\":percent,\"caption\":str|null}}],\
\"music\":[{{\"from\":segmentIndex,\"to\":segmentIndex,\"mood\":str,\"track\":str|null,\"volumeDb\":number,\"duck\":bool,\"reason\":str}}],\
\"stickers\":[{{\"segment\":segmentIndex,\"offset\":seconds,\"seconds\":seconds,\"sticker\":str,\"text\":str|null,\"position\":str,\"reason\":str}}],\
\"notes\":str}}\n\
Rules: `in` and `out` are seconds of the clip's own time and must lie inside the named shot. speed: 100 normal, below 100 slow motion, above 100 faster; \
never change the speed of a piece where someone talks. transition is the transition INTO the piece, one of: {}. zoom: 100 none, up to 130. \
look: one of {}. mood: one of {}. sticker: one of {} (or a music-library/sticker-library id from the footage summary; use `text` to change a sticker's words). \
position: one of {}. Segment indices count from 0. Keep captions and sticker text short.",
        TRANSITIONS.join(", "),
        LOOKS.join(", "),
        MOODS.join(", "),
        stickers.join(", "),
        POSITIONS.join(", "),
    )
}

/// The user prompt: style, user notes, footage and the draft.
pub fn user_prompt(ctx: &VideoContext, style: &StyleParams, style_name: &str, user_notes: Option<&str>, draft: Option<&EditPlan>, budget: Budget) -> String {
    let mut p = String::new();
    let _ = writeln!(p, "STYLE: {style_name}");
    let transitions: Vec<String> = style.transitions.iter().map(|(t, w)| format!("{t} {:.0}%", w * 100.0)).collect();
    let _ = writeln!(
        p,
        "Frame {}, about {:.0} s long, shots {:.1}-{:.1} s (typically {:.1} s). Prefer {} shots. Transitions on about {:.0}% of edits ({}), {:.0} frames. \
Slow motion ({:.0}%) on about {:.0}% of pieces, faster ({:.0}%) on {:.0}%. Punch-in to {:.0}% on {:.0}% of pieces. Look {} at {:.0}%. {}{}{}{}",
        style.aspect.label(),
        style.target_seconds,
        style.min_shot_seconds,
        style.max_shot_seconds,
        style.shot_seconds,
        if style.energy > 0.66 {
            "high-action"
        } else if style.energy < 0.33 {
            "calm"
        } else {
            "varied"
        },
        style.transition_rate * 100.0,
        transitions.join(", "),
        style.transition_frames,
        style.slow_speed,
        style.slow_rate * 100.0,
        style.fast_speed,
        style.fast_rate * 100.0,
        style.zoom_scale,
        style.zoom_rate * 100.0,
        style.look,
        style.look_intensity,
        if style.hook_first { "Open on the strongest moment (a hook). " } else { "" },
        if style.keep_speech { "Keep whole sentences; drop silences and filler. " } else { "" },
        if style.chronological >= 0.5 { "Keep roughly the order it was filmed. " } else { "Order for impact, not by time. " },
        if style.captions { "Captions from the speech. " } else { "" },
    );
    let _ = writeln!(
        p,
        "Music: {} (default mood {}, about {:.0} dB). Stickers: {}.",
        if style.music_coverage >= 0.75 {
            "usually under the whole edit"
        } else if style.music_coverage >= 0.15 {
            "only where nobody speaks or as a quiet bed"
        } else {
            "rarely"
        },
        style.music_mood,
        style.music_db,
        if style.sticker_rate <= 0.0 {
            "none for this style".to_string()
        } else {
            format!("about one per {:.0} pieces, only where they fit", 1.0 / style.sticker_rate)
        }
    );
    if let Some(n) = user_notes.map(str::trim).filter(|n| !n.is_empty()) {
        let _ = writeln!(p, "USER NOTES (follow them): {}", n.chars().take(800).collect::<String>());
    }
    let _ = writeln!(
        p,
        "FOOTAGE ({:.0} s in {} clips; m = motion, b = brightness, c = colour, l = loudness, sp = share with speech):",
        ctx.total_seconds(),
        ctx.clips.len()
    );
    let total_shots: usize = ctx.clips.iter().map(|c| c.shots.len()).sum();
    let keep_every = total_shots.div_ceil(budget.max_shots()).max(1);
    for clip in &ctx.clips {
        let _ =
            writeln!(p, "{} \"{}\" {:.1}s {}x{}{}", clip.id, clip.name, clip.seconds, clip.width, clip.height, if clip.has_audio { "" } else { " (no sound)" });
        for (k, s) in clip.shots.iter().enumerate() {
            // very long footage: every n-th shot, so the prompt stays in budget
            if k % keep_every != 0 {
                continue;
            }
            let _ = write!(
                p,
                " {} {:.1}-{:.1} m{:.2} b{:.2} c{:.2} l{:.2} sp{:.1}",
                s.id, s.start, s.end, s.motion, s.brightness, s.colorfulness, s.loudness, s.speech_ratio
            );
            if !s.labels.is_empty() {
                let _ = write!(p, " sees: {}", s.labels.iter().take(4).cloned().collect::<Vec<_>>().join(", "));
            }
            if let Some(t) = s.speech.as_deref().filter(|t| !t.is_empty()) {
                let t: String = t.chars().take(budget.speech_chars()).collect();
                let _ = write!(p, " says: \"{}\"", t.replace('"', "'"));
            }
            p.push('\n');
        }
    }
    if !ctx.music.is_empty() {
        let _ = writeln!(p, "MUSIC LIBRARY (the user's own tracks; use their id in `track`):");
        for m in ctx.music.iter().take(40) {
            let _ = writeln!(p, " {} \"{}\" {:.0}s moods: {}", m.id, m.name, m.seconds, m.moods.join(", "));
        }
    }
    if !ctx.stickers.is_empty() {
        let _ = writeln!(p, "STICKER LIBRARY (the user's own images; use their id in `sticker`):");
        for k in ctx.stickers.iter().take(40) {
            let _ = writeln!(p, " {} \"{}\"", k.id, k.name);
        }
    }
    if let Some(d) = draft {
        let _ = writeln!(p, "DRAFT from a simple rule-based editor (improve on it: better hook, better order, smarter music and sticker choices):");
        let starts = d.segment_starts();
        let max_draft = if budget == Budget::Compact { 30 } else { usize::MAX };
        for (k, s) in d.segments.iter().enumerate().take(max_draft) {
            let _ = writeln!(
                p,
                " {k}: {} {:.2}-{:.2} speed {:.0} zoom {:.0} {} @{:.1}s",
                s.shot,
                s.start,
                s.end,
                s.speed,
                s.zoom,
                s.transition.as_deref().unwrap_or("cut"),
                starts.get(k).copied().unwrap_or(0.0)
            );
        }
        for m in &d.music {
            let _ = writeln!(p, " music {}-{} {} {:.0}dB", m.from, m.to, m.mood, m.volume_db);
        }
        for s in &d.stickers {
            let _ = writeln!(p, " sticker {} on {}", s.sticker, s.segment);
        }
    }
    p.push_str("Return only the JSON object.");
    p
}

/// The JSON object in a model's answer (it may wrap it in prose or a code fence).
pub fn extract_json(answer: &str) -> Option<&str> {
    let start = answer.find('{')?;
    // the matching closing brace, skipping braces inside strings
    let bytes = answer.as_bytes();
    let (mut depth, mut in_str, mut esc) = (0i32, false, false);
    for (i, &b) in bytes.iter().enumerate().skip(start) {
        if in_str {
            match (esc, b) {
                (true, _) => esc = false,
                (false, b'\\') => esc = true,
                (false, b'"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return answer.get(start..=i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Read a model's answer as a plan. Keys may be camelCase or snake_case; a missing aspect or
/// look takes the style's.
pub fn parse_plan(answer: &str, style: &StyleParams) -> Result<EditPlan, String> {
    let json = extract_json(answer).ok_or("the answer holds no JSON object")?;
    let mut v: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("the answer's JSON doesn't parse: {e}"))?;
    normalize_keys(&mut v);
    if let Some(o) = v.as_object_mut() {
        o.entry("aspect").or_insert_with(|| serde_json::json!(style.aspect));
        o.entry("look").or_insert_with(|| serde_json::json!(style.look));
        if o.get("look_intensity").is_none_or(|x| !x.is_number()) {
            o.insert("look_intensity".into(), serde_json::json!(style.look_intensity));
        }
        o.entry("vignette").or_insert_with(|| serde_json::json!(style.vignette));
        o.entry("saturation").or_insert_with(|| serde_json::json!(style.saturation));
        o.entry("contrast").or_insert_with(|| serde_json::json!(style.contrast));
        // a model may drop the frame shape or write it its own way
        if let Some(a) = o.get("aspect").and_then(|a| a.as_str()).and_then(crate::styles::Aspect::parse) {
            o.insert("aspect".into(), serde_json::json!(a));
        }
        // null lists are empty lists
        for key in ["music", "stickers"] {
            if o.get(key).is_some_and(serde_json::Value::is_null) {
                o.insert(key.into(), serde_json::json!([]));
            }
        }
    }
    serde_json::from_value(v).map_err(|e| format!("the answer is not an edit plan: {e}"))
}

/// camelCase keys to the plan's snake_case (`lookIntensity` → `look_intensity`); `in`/`out` stay.
fn normalize_keys(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::Object(map) => {
            let entries: Vec<(String, serde_json::Value)> = std::mem::take(map).into_iter().collect();
            for (k, mut val) in entries {
                normalize_keys(&mut val);
                let mut snake = String::with_capacity(k.len() + 4);
                for ch in k.chars() {
                    if ch.is_ascii_uppercase() {
                        snake.push('_');
                        snake.push(ch.to_ascii_lowercase());
                    } else {
                        snake.push(ch);
                    }
                }
                let snake = match snake.as_str() {
                    "start" => "in".to_string(),
                    "end" => "out".to_string(),
                    "shot_id" => "shot".to_string(),
                    _ => snake,
                };
                map.insert(snake, val);
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(normalize_keys),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::find;

    #[test]
    fn json_is_found_inside_prose_and_code_fences() {
        let a = "Sure! Here is the plan:\n```json\n{\"segments\":[{\"shot\":\"c1s1\",\"in\":0,\"out\":1,\"caption\":\"a } brace\"}]}\n```\nEnjoy";
        let j = extract_json(a).unwrap_or_default();
        assert!(j.starts_with('{') && j.ends_with('}'));
        assert!(serde_json::from_str::<serde_json::Value>(j).is_ok());
    }

    #[test]
    fn camel_case_answers_parse_and_missing_fields_take_the_style() {
        let st = find("travel").map(|p| p.params).unwrap_or_else(|| panic!("travel"));
        let a = r#"{"segments":[{"shot":"c1s1","start":0.5,"end":2}],"lookIntensity":40,"music":null,"stickers":[{"segment":0,"sticker":"wow"}]}"#;
        let p = parse_plan(a, &st).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(p.segments[0].start, 0.5);
        assert_eq!(p.look, st.look);
        assert_eq!(p.look_intensity, 40.0);
        assert_eq!(p.stickers.len(), 1);
        assert!(parse_plan("no json here", &st).is_err());
    }

    #[test]
    fn a_compact_prompt_stays_small_for_long_footage() {
        let shots: Vec<crate::context::Shot> =
            (0..1000).map(|k| crate::context::Shot { id: format!("c1s{k}"), start: k as f64, end: k as f64 + 1.0, ..Default::default() }).collect();
        let ctx = VideoContext {
            clips: vec![crate::context::ClipContext { id: "c1".into(), name: "long".into(), seconds: 1000.0, shots, ..Default::default() }],
            ..Default::default()
        };
        let st = find("reels").map(|p| p.params).unwrap_or_else(|| panic!("reels"));
        let compact = user_prompt(&ctx, &st, "Reels", None, None, Budget::Compact);
        let full = user_prompt(&ctx, &st, "Reels", None, None, Budget::Full);
        assert!(compact.len() < full.len());
        assert!(compact.lines().filter(|l| l.starts_with(" c1s")).count() <= 30);
    }
}
