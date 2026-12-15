//! The built-in planner: an edit plan from the footage analysis and the style alone, with no model
//! and no network. It is what "Built-in (no AI model)" uses, the draft a model starts from, and the
//! fallback when a model's answer can't be used.
//!
//! The same footage, style and variation always give the same plan.

use crate::context::{Sentence, Shot, VideoContext};
use crate::plan::{EditPlan, MusicCue, STICKERS, Segment, StickerCue, closest_mood};
use crate::styles::StyleParams;

/// Small deterministic generator (xorshift64*), so plans repeat exactly.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    /// Uniform in 0..1.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn hash(s: &str) -> u64 {
    // FNV-1a
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// A candidate piece before selection.
#[derive(Clone, Debug)]
struct Piece {
    shot: String,
    clip: usize,
    start: f64,
    end: f64,
    score: f64,
    motion: f64,
    speech: Option<String>,
}

fn shot_score(s: &Shot, style: &StyleParams) -> f64 {
    let mut score = 1.0 - (s.motion - style.energy).abs();
    score += s.colorfulness * 0.3;
    if s.brightness < 0.12 || s.brightness > 0.93 {
        score -= 0.5;
    }
    if style.keep_speech {
        score += s.speech_ratio;
    }
    score
}

/// The spoken passages of a shot, joined while they are close and shorter than `max`.
fn passages(sentences: &[Sentence], shot: &Shot, max: f64) -> Vec<(f64, f64, String)> {
    let mut out: Vec<(f64, f64, String)> = Vec::new();
    for s in sentences.iter().filter(|s| s.end > shot.start && s.start < shot.end) {
        let (a, b) = (s.start.max(shot.start), s.end.min(shot.end));
        if let Some(last) = out.last_mut()
            && a - last.1 < 0.6
            && b - last.0 <= max
        {
            last.1 = b;
            last.2.push(' ');
            last.2.push_str(s.text.trim());
            continue;
        }
        out.push((a, b, s.text.trim().to_string()));
    }
    // a little air around speech, inside the shot
    out.into_iter().map(|(a, b, t)| ((a - 0.12).max(shot.start), (b + 0.2).min(shot.end), t)).collect()
}

fn candidates(ctx: &VideoContext, style: &StyleParams) -> Vec<Piece> {
    let len = style.shot_seconds.clamp(style.min_shot_seconds, style.max_shot_seconds).max(0.3);
    let mut out = Vec::new();
    for clip in &ctx.clips {
        for shot in &clip.shots {
            let score = shot_score(shot, style);
            let speech_pieces = if style.keep_speech { passages(&clip.sentences, shot, style.max_shot_seconds.max(len)) } else { Vec::new() };
            if !speech_pieces.is_empty() {
                for (a, b, text) in speech_pieces {
                    out.push(Piece { shot: shot.id.clone(), clip: shot.clip, start: a, end: b, score: score + 0.5, motion: shot.motion, speech: Some(text) });
                }
                continue;
            }
            let dur = shot.seconds();
            if dur < style.min_shot_seconds.min(0.5) {
                continue;
            }
            // long shots give several pieces, spread over the shot
            let n = ((dur / (len * 2.5)).floor() as usize + 1).min(12);
            let slot = dur / n as f64;
            for k in 0..n {
                let piece = len.min(slot);
                let mid = shot.start + slot * (k as f64 + 0.5);
                let a = (mid - piece / 2.0).max(shot.start);
                let b = (a + piece).min(shot.end);
                // what is said during the piece, so speed changes leave speech alone and stickers can follow the words
                let said: Vec<&str> = clip.sentences.iter().filter(|s| s.end > a && s.start < b).map(|s| s.text.trim()).collect();
                let speech = (!said.is_empty()).then(|| said.join(" "));
                // later pieces of one shot score a little lower, so variety wins ties
                out.push(Piece { shot: shot.id.clone(), clip: shot.clip, start: a, end: b, score: score - 0.08 * k as f64, motion: shot.motion, speech });
            }
        }
    }
    out
}

/// Words that suggest a sticker, and the sticker.
const STICKER_WORDS: &[(&[&str], &str)] = &[
    (&["haha", "lol", "funny", "joke", "hilarious", "laugh"], "lol"),
    (&["wow", "amazing", "incredible", "unbelievable", "insane"], "wow"),
    (&["oh my god", "omg", "oh my gosh"], "omg"),
    (&["bruh", "seriously", "really?"], "bruh"),
    (&["wait", "watch this", "look at this"], "wait"),
    (&["no way", "nope", "never"], "nope"),
    (&["fail", "oops", "mistake", "fell"], "fail"),
    (&["fire", "lit", "hot"], "fire"),
    (&["crazy", "mind", "blew"], "mindblown"),
    (&["cute", "adorable", "baby", "puppy", "kitten"], "cute"),
    (&["fact", "true", "exactly", "truth"], "facts"),
    (&["love", "beautiful"], "love"),
    (&["twist", "plot", "suddenly"], "plottwist"),
];

fn sticker_for(text: &str) -> Option<&'static str> {
    let t = text.to_lowercase();
    STICKER_WORDS.iter().find(|(words, _)| words.iter().any(|w| t.contains(w))).map(|(_, s)| *s)
}

/// Words of the speech that set the music's mood (counted over all speech).
fn topic_mood(ctx: &VideoContext) -> Option<&'static str> {
    let words: Vec<String> =
        ctx.clips.iter().flat_map(|c| c.sentences.iter()).flat_map(|s| s.text.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>()).collect();
    if words.len() < 20 {
        return None;
    }
    let mut tally: Vec<(&'static str, usize)> = Vec::new();
    for w in &words {
        let m = closest_mood(w);
        // closest_mood falls back to chill for unknown words: count only real hits
        let hit = m != "chill" || ["calm", "relax", "chill", "lofi", "soft", "ambient"].iter().any(|k| w.contains(k));
        if hit {
            match tally.iter_mut().find(|(t, _)| *t == m) {
                Some(e) => e.1 += 1,
                None => tally.push((m, 1)),
            }
        }
    }
    tally.sort_by_key(|t| std::cmp::Reverse(t.1));
    tally.first().filter(|(_, n)| *n >= 3).map(|(m, _)| *m)
}

/// Make a plan. `variation` changes the random choices (0 is the default plan); `title` is text
/// for the opening hook.
pub fn plan(ctx: &VideoContext, style: &StyleParams, variation: u64, title: Option<&str>) -> EditPlan {
    let ids: String = ctx.clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join("|");
    let mut rng =
        Rng::new(hash(&ids) ^ hash(&format!("{:.3}{:.3}{}", style.shot_seconds, style.energy, style.look)) ^ variation.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    let mut pieces = candidates(ctx, style);
    let target = if style.keep_speech && style.target_seconds >= ctx.total_seconds() { f64::INFINITY } else { style.target_seconds.max(3.0) };

    // choose the strongest pieces until the target length, at most two per shot on the first pass
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    order.sort_by(|a, b| pieces[*b].score.total_cmp(&pieces[*a].score));
    let mut chosen: Vec<usize> = Vec::new();
    let mut length = 0.0;
    for pass in 0..2 {
        for &i in &order {
            if length >= target {
                break;
            }
            if chosen.contains(&i) {
                continue;
            }
            let per_shot = chosen.iter().filter(|c| pieces[**c].shot == pieces[i].shot).count();
            if pass == 0 && per_shot >= 2 && pieces[i].speech.is_none() {
                continue;
            }
            length += pieces[i].end - pieces[i].start;
            chosen.push(i);
        }
    }
    if chosen.is_empty() && !pieces.is_empty() {
        chosen.push(order[0]);
    }
    // order: recorded order for story-led styles, strongest first for the others
    let chrono = style.chronological >= 0.5;
    if chrono {
        chosen.sort_by(|a, b| (pieces[*a].clip, pieces[*a].start).partial_cmp(&(pieces[*b].clip, pieces[*b].start)).unwrap_or(std::cmp::Ordering::Equal));
    } else {
        chosen.sort_by(|a, b| pieces[*b].score.total_cmp(&pieces[*a].score));
        // mix the strong middle a little so it isn't a ranking; the hook stays first
        for k in (2..chosen.len()).rev() {
            let j = 1 + (rng.next() as usize % k);
            chosen.swap(k, j);
        }
    }
    if style.hook_first && chrono && chosen.len() > 2 {
        // open on the strongest piece that has no speech (or any, for speech-led edits)
        let best = (0..chosen.len())
            .filter(|&k| style.keep_speech || pieces[chosen[k]].speech.is_none())
            .max_by(|a, b| pieces[chosen[*a]].score.total_cmp(&pieces[chosen[*b]].score));
        if let Some(k) = best {
            let hook = chosen.remove(k);
            chosen.insert(0, hook);
        }
    }

    let pick_transition = |rng: &mut Rng| -> Option<String> {
        let list: Vec<&(String, f64)> = style.transitions.iter().filter(|(t, _)| t != "cut").collect();
        let total: f64 = list.iter().map(|(_, w)| w).sum();
        if total <= 0.0 {
            return None;
        }
        let mut r = rng.unit() * total;
        for (t, w) in &list {
            if r < *w {
                return Some(t.clone());
            }
            r -= w;
        }
        list.last().map(|(t, _)| t.clone())
    };

    let mut segments = Vec::new();
    let mut zoomed_last = false;
    for (k, &i) in chosen.iter().enumerate() {
        let p = &mut pieces[i];
        let mut speed = 100.0;
        if p.speech.is_none() {
            let r = rng.unit();
            if r < style.slow_rate && p.motion >= 0.25 {
                speed = style.slow_speed;
                // slow motion shows less of the shot for about the same time on screen
                let keep = ((p.end - p.start) * speed / 100.0).max(crate::plan::MIN_SEGMENT_SECONDS * 2.0);
                p.end = (p.start + keep).min(p.end);
            } else if r < style.slow_rate + style.fast_rate && p.motion < 0.6 {
                speed = style.fast_speed;
            }
        }
        let transition = if k > 0 && rng.unit() < style.transition_rate { pick_transition(&mut rng) } else { None };
        // speech-led styles alternate punch-ins, so cuts between sentences don't jump
        let zoom = if style.keep_speech && p.speech.is_some() {
            zoomed_last = !zoomed_last && rng.unit() < style.zoom_rate * 1.6;
            if zoomed_last { style.zoom_scale } else { 100.0 }
        } else if rng.unit() < style.zoom_rate {
            style.zoom_scale
        } else {
            100.0
        };
        let caption = (k == 0 && style.hook_title).then(|| title.map(str::to_string)).flatten();
        segments.push(Segment { shot: p.shot.clone(), clip: p.clip, start: p.start, end: p.end, speed, transition, zoom, caption });
    }

    let mut plan = EditPlan {
        title: title.map(str::to_string),
        aspect: style.aspect,
        look: style.look.clone(),
        look_intensity: style.look_intensity,
        vignette: style.vignette,
        saturation: style.saturation,
        contrast: style.contrast,
        captions: style.captions && ctx.clips.iter().any(|c| !c.sentences.is_empty()),
        transition_frames: style.transition_frames.round().clamp(2.0, 60.0) as u32,
        segments,
        music: Vec::new(),
        stickers: Vec::new(),
        notes: None,
    };
    let speech: Vec<Option<String>> = chosen.iter().map(|&i| pieces[i].speech.clone()).collect();
    plan.music = music_cues(ctx, style, &plan, &speech);
    plan.stickers = sticker_cues(style, &plan, &speech, &pieces, &chosen, &mut rng);
    plan.notes = Some(explain(style, &plan));
    plan
}

/// Where music goes: under everything for montage styles, else only over runs without speech
/// that last a few seconds. The mood follows what is being talked about when the speech says
/// enough, else the style's own mood.
fn music_cues(ctx: &VideoContext, style: &StyleParams, plan: &EditPlan, speech: &[Option<String>]) -> Vec<MusicCue> {
    if style.music_coverage < 0.15 || plan.segments.is_empty() {
        return Vec::new();
    }
    let mood = topic_mood(ctx).unwrap_or(style.music_mood.as_str()).to_string();
    let any_speech = speech.iter().any(Option::is_some);
    let track = ctx.music.iter().find(|m| m.moods.contains(&mood)).or(ctx.music.first()).map(|m| m.id.clone());
    if style.music_coverage >= 0.75 || !any_speech {
        let reason = if any_speech {
            "the style plays music under the whole edit; it gets quieter while someone speaks"
        } else {
            "no one speaks, so music carries the edit"
        };
        let volume = if any_speech { style.music_db.min(-16.0) } else { style.music_db };
        return vec![MusicCue { from: 0, to: plan.segments.len() - 1, mood, track, volume_db: volume, duck: any_speech, reason: Some(reason.into()) }];
    }
    // runs of pieces with no speech, at least 4 s long
    let mut cues = Vec::new();
    let mut k = 0;
    while k < plan.segments.len() {
        if speech[k].is_some() {
            k += 1;
            continue;
        }
        let from = k;
        let mut secs = 0.0;
        while k < plan.segments.len() && speech[k].is_none() {
            secs += plan.segments[k].edit_seconds();
            k += 1;
        }
        if secs >= 4.0 {
            cues.push(MusicCue {
                from,
                to: k - 1,
                mood: mood.clone(),
                track: track.clone(),
                volume_db: style.music_db.max(-14.0),
                duck: false,
                reason: Some(format!("{secs:.0} s without speech: music fills the gap")),
            });
        }
    }
    cues
}

/// Stickers where a spoken line or a big moment calls for one, about `sticker_rate` per piece.
fn sticker_cues(style: &StyleParams, plan: &EditPlan, speech: &[Option<String>], pieces: &[Piece], chosen: &[usize], rng: &mut Rng) -> Vec<StickerCue> {
    if style.sticker_rate <= 0.0 {
        return Vec::new();
    }
    let budget = ((plan.segments.len() as f64 * style.sticker_rate).round() as usize).max(1);
    let corners = ["top-right", "top-left", "bottom-right", "bottom-left"];
    let mut out: Vec<StickerCue> = Vec::new();
    // spoken triggers first
    for (k, s) in speech.iter().enumerate() {
        if out.len() >= budget {
            break;
        }
        if let Some(id) = s.as_deref().and_then(sticker_for)
            && out.last().is_none_or(|l| k > l.segment + 1)
        {
            let len = plan.segments[k].edit_seconds();
            out.push(StickerCue {
                segment: k,
                offset: (len * 0.4).min((len - 1.0).max(0.0)),
                seconds: 1.5f64.min(len.max(0.8)),
                sticker: id.into(),
                text: None,
                position: corners[out.len() % corners.len()].into(),
                reason: Some(format!("the line \"{}\" calls for it", short(s.as_deref().unwrap_or_default()))),
            });
        }
    }
    // then the biggest moments of action, for styles that like energy
    if out.len() < budget && style.energy >= 0.6 {
        let mut moments: Vec<usize> = (0..chosen.len()).filter(|&k| speech[k].is_none() && pieces[chosen[k]].motion >= 0.6).collect();
        moments.sort_by(|a, b| pieces[chosen[*b]].motion.total_cmp(&pieces[chosen[*a]].motion));
        for k in moments {
            if out.len() >= budget {
                break;
            }
            if out.iter().any(|o| o.segment.abs_diff(k) < 3) {
                continue;
            }
            let id = ["wow", "epic", "fire", "mindblown"][(rng.next() % 4) as usize];
            let len = plan.segments[k].edit_seconds();
            out.push(StickerCue {
                segment: k,
                offset: 0.0,
                seconds: 1.2f64.min(len.max(0.6)),
                sticker: id.into(),
                text: None,
                position: corners[out.len() % corners.len()].into(),
                reason: Some("one of the fastest moments of the footage".into()),
            });
        }
    }
    out.sort_by_key(|o| o.segment);
    debug_assert!(out.iter().all(|o| STICKERS.iter().any(|(s, _, _)| *s == o.sticker)));
    out
}

fn short(s: &str) -> String {
    let words: Vec<&str> = s.split_whitespace().take(8).collect();
    let mut t = words.join(" ");
    if s.split_whitespace().count() > 8 {
        t.push('…');
    }
    t
}

fn explain(style: &StyleParams, plan: &EditPlan) -> String {
    let transitions = plan.segments.iter().filter(|s| s.transition.is_some()).count();
    let slow = plan.segments.iter().filter(|s| s.speed < 100.0).count();
    let fast = plan.segments.iter().filter(|s| s.speed > 100.0).count();
    let zooms = plan.segments.iter().filter(|s| s.zoom > 100.0).count();
    format!(
        "{} pieces, {:.0} s, {} frame; {} transitions, {} slow-motion and {} sped-up pieces, {} punch-ins; look {}; {} music cue(s); {} sticker(s){}",
        plan.segments.len(),
        plan.edit_seconds(),
        style.aspect.label(),
        transitions,
        slow,
        fast,
        zooms,
        plan.look,
        plan.music.len(),
        plan.stickers.len(),
        if plan.captions { "; captions from the speech" } else { "" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::ClipContext;
    use crate::styles::{find, mix, parse_mix};

    fn footage(speech: bool) -> VideoContext {
        let mut clips = Vec::new();
        for c in 0..3 {
            let shots = (0..6)
                .map(|s| Shot {
                    id: format!("c{}s{}", c + 1, s + 1),
                    clip: c,
                    start: s as f64 * 5.0,
                    end: s as f64 * 5.0 + 5.0,
                    motion: ((c * 6 + s) % 7) as f64 / 7.0,
                    brightness: 0.5,
                    colorfulness: 0.5,
                    speech_ratio: if speech { 0.8 } else { 0.0 },
                    ..Default::default()
                })
                .collect();
            let sentences = if speech {
                (0..12)
                    .map(|k| Sentence { start: k as f64 * 2.5, end: k as f64 * 2.5 + 1.8, text: format!("sentence {k} that was really funny haha") })
                    .collect()
            } else {
                Vec::new()
            };
            clips.push(ClipContext {
                id: format!("c{}", c + 1),
                name: format!("clip{c}.mov"),
                seconds: 30.0,
                width: 1920,
                height: 1080,
                fps: 30.0,
                has_audio: true,
                shots,
                sentences,
            });
        }
        VideoContext { clips, ..Default::default() }
    }

    fn style(spec: &str) -> StyleParams {
        mix(&parse_mix(spec).unwrap_or_default()).unwrap_or_else(|| panic!("{spec}"))
    }

    #[test]
    fn plans_are_valid_and_near_the_target_length() {
        let ctx = footage(false);
        for p in crate::styles::presets() {
            let st = p.params.clone();
            let mut plan = plan(&ctx, &st, 0, Some("Title"));
            let notes = plan.validate(&ctx, &st);
            assert!(notes.is_ok(), "{}: {notes:?}", p.id);
            assert!(!plan.segments.is_empty(), "{}", p.id);
            if st.target_seconds < ctx.total_seconds() / 2.0 {
                assert!(plan.edit_seconds() < st.target_seconds * 2.0, "{}: {} s", p.id, plan.edit_seconds());
            }
        }
    }

    #[test]
    fn the_same_input_gives_the_same_plan_and_a_variation_changes_it() {
        let ctx = footage(false);
        let st = style("reels");
        assert_eq!(plan(&ctx, &st, 0, None), plan(&ctx, &st, 0, None));
        assert_ne!(plan(&ctx, &st, 0, None), plan(&ctx, &st, 1, None));
    }

    #[test]
    fn fast_styles_cut_shorter_than_slow_ones() {
        let ctx = footage(false);
        let avg = |p: &EditPlan| p.edit_seconds() / p.segments.len() as f64;
        let reels = plan(&ctx, &style("reels"), 0, None);
        let wedding = plan(&ctx, &style("wedding"), 0, None);
        assert!(avg(&reels) < avg(&wedding));
        assert!(wedding.segments.iter().filter(|s| s.transition.is_some()).count() > reels.segments.iter().filter(|s| s.transition.is_some()).count() / 2);
    }

    #[test]
    fn speech_led_edits_keep_whole_sentences_and_speech_is_never_sped_up() {
        let ctx = footage(true);
        let st = style("podcast");
        let p = plan(&ctx, &st, 0, None);
        assert!(p.segments.iter().all(|s| (s.speed - 100.0).abs() < 1e-9));
        // every piece covers a whole sentence (start before it, end after it)
        for s in &p.segments {
            let clip = &ctx.clips[s.clip];
            assert!(clip.sentences.iter().any(|x| s.start <= x.start + 1e-9 && s.end >= x.end - 1e-9), "{s:?}");
        }
    }

    #[test]
    fn music_goes_under_montages_and_only_into_quiet_gaps_of_talk() {
        let montage = plan(&footage(false), &style("travel"), 0, None);
        assert_eq!(montage.music.len(), 1);
        assert_eq!((montage.music[0].from, montage.music[0].to), (0, montage.segments.len() - 1));
        let talk = plan(&footage(true), &style("podcast"), 0, None);
        assert!(talk.music.is_empty(), "every piece of this podcast has speech: no music gap");
        let wedding = plan(&footage(false), &style("wedding"), 0, None);
        assert_eq!(wedding.music.first().map(|m| m.mood.as_str()), Some("romantic"));
    }

    #[test]
    fn stickers_follow_funny_lines_in_meme_styles_and_stay_out_of_wedding_films() {
        let reels = plan(&footage(true), &style("reels"), 0, None);
        assert!(reels.stickers.iter().any(|s| s.sticker == "lol"), "{:?}", reels.stickers);
        let wedding = plan(&footage(true), &style("wedding"), 0, None);
        assert!(wedding.stickers.is_empty());
        assert!(find("wedding").is_some());
    }
}
