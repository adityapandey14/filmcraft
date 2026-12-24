//! The built-in planner: an edit plan from the footage analysis and the style alone, with no model
//! and no network. It is what "Built-in (no AI model)" uses, the draft a model starts from, and the
//! fallback when a model's answer can't be used.
//!
//! The same footage, style and variation always give the same plan.

use crate::context::{ClipContext, Sentence, Shot, VideoContext};
use crate::plan::{EditPlan, MusicCue, STICKERS, Segment, SongCue, StickerCue, closest_mood};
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

/// A candidate piece before selection. A spoken passage that crosses picture changes becomes one
/// piece per shot, all with the same `unit`: the parts stay together and in order, with no
/// transition and no change of punch-in between them, so a sentence is never cut.
#[derive(Clone, Debug)]
struct Piece {
    shot: String,
    clip: usize,
    start: f64,
    end: f64,
    score: f64,
    motion: f64,
    speech: Option<String>,
    unit: usize,
    /// Sound level of its shot.
    loud: f64,
    /// Its words mark it as the opening line ([`StyleParams::hook_words`]).
    hooked: bool,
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
    // in lively styles the loud moments without talk are the big ones (a goal, a crash, a combo)
    score += 0.5 * style.energy * s.loudness * (1.0 - s.speech_ratio);
    score
}

/// The spoken passages of a clip, joined while they are close and shorter than `max`, with a
/// little air around them; they may cross picture changes.
fn passages(sentences: &[Sentence], clip_seconds: f64, max: f64) -> Vec<(f64, f64, String)> {
    let mut out: Vec<(f64, f64, String)> = Vec::new();
    for s in sentences {
        let (a, b) = (s.start.max(0.0), s.end.min(clip_seconds.max(s.end)));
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
    let limit = if clip_seconds > 0.0 { clip_seconds } else { f64::INFINITY };
    let n = out.len();
    let starts: Vec<f64> = out.iter().map(|p| p.0).collect();
    let ends: Vec<f64> = out.iter().map(|p| p.1).collect();
    out.into_iter()
        .enumerate()
        .map(|(k, (a, b, t))| {
            // air before and after, never into the neighbouring passage
            let lo = if k > 0 { (ends[k - 1] + starts[k]) / 2.0 } else { 0.0 };
            let hi = if k + 1 < n { (ends[k] + starts[k + 1]) / 2.0 } else { limit };
            ((a - 0.12).max(lo), (b + 0.2).min(hi), t)
        })
        .collect()
}

/// Share of a clip's length that is speech.
fn speech_share(clip: &ClipContext) -> f64 {
    if clip.seconds <= 0.0 {
        return 0.0;
    }
    clip.sentences.iter().map(|s| (s.end - s.start).max(0.0)).sum::<f64>() / clip.seconds
}

fn candidates(ctx: &VideoContext, style: &StyleParams) -> Vec<Piece> {
    let len = style.shot_seconds.clamp(style.min_shot_seconds, style.max_shot_seconds).max(0.3);
    let mut out = Vec::new();
    let mut unit = 0;
    for clip in &ctx.clips {
        let spoken = if style.keep_speech { passages(&clip.sentences, clip.seconds, style.max_shot_seconds.max(len)) } else { Vec::new() };
        // someone talking to the camera: the stretches where they don't speak are dead air
        let talk_clip = style.keep_speech && speech_share(clip) >= 0.5;
        for (a, b, text) in &spoken {
            let parts: Vec<&Shot> = clip.shots.iter().filter(|s| s.end > *a && s.start < *b).collect();
            // a line with a reaction in it ("wow", "no way", a question) is a stronger moment
            let punch = if sticker_for(text).is_some() { 0.3 } else { 0.0 } + if text.contains(['?', '!']) { 0.15 } else { 0.0 };
            let hooked = has_any(text, &style.hook_words);
            let unit_score = parts.iter().map(|s| shot_score(s, style)).fold(f64::MIN, f64::max) + 0.5 + punch + if hooked { 0.6 } else { 0.0 };
            let mut first = true;
            for (k, sh) in parts.iter().enumerate() {
                let (pa, pb) = (a.max(sh.start), b.min(sh.end));
                // a sliver of air before the first word or after the last is left off (not one with a word in it)
                let sliver = pb - pa < crate::plan::MIN_SEGMENT_SECONDS * 1.5;
                let air = !clip.sentences.iter().any(|x| x.end > pa && x.start < pb);
                if sliver && air && (k == 0 || k + 1 == parts.len()) && parts.len() > 1 {
                    continue;
                }
                let speech = Some(if first { text.clone() } else { String::new() });
                first = false;
                out.push(Piece {
                    shot: sh.id.clone(),
                    clip: sh.clip,
                    start: pa,
                    end: pb,
                    score: unit_score,
                    motion: sh.motion,
                    speech,
                    unit,
                    loud: sh.loudness,
                    hooked,
                });
            }
            unit += 1;
        }
        for shot in &clip.shots {
            // the parts of the shot nobody speaks in
            let mut free: Vec<(f64, f64)> = vec![(shot.start, shot.end)];
            for (a, b, _) in spoken.iter().filter(|(a, b, _)| *b > shot.start && *a < shot.end) {
                free = free.into_iter().flat_map(|(x, y)| [(x, y.min(a - 0.3)), (x.max(b + 0.3), y)]).filter(|(x, y)| y > x).collect();
            }
            let speaks = spoken.iter().any(|(a, b, _)| *b > shot.start && *a < shot.end);
            if talk_clip {
                continue;
            }
            let score = shot_score(shot, style);
            for (fa, fb) in free {
                let dur = fb - fa;
                // between two passages only a real stretch of action counts, not a breath
                if dur < style.min_shot_seconds.min(0.5) || (speaks && dur < len.max(3.0)) {
                    continue;
                }
                // long stretches give several pieces, spread over them
                let n = ((dur / (len * 2.5)).floor() as usize + 1).min(12);
                let slot = dur / n as f64;
                for k in 0..n {
                    let piece = len.min(slot);
                    let mid = fa + slot * (k as f64 + 0.5);
                    let a = (mid - piece / 2.0).max(fa);
                    let b = (a + piece).min(fb);
                    // what is said during the piece, so speed changes leave speech alone and stickers can follow the words
                    let said: Vec<&str> = clip.sentences.iter().filter(|s| s.end > a && s.start < b).map(|s| s.text.trim()).collect();
                    let speech = (!said.is_empty()).then(|| said.join(" "));
                    // later pieces of one shot score a little lower, so variety wins ties
                    out.push(Piece {
                        shot: shot.id.clone(),
                        clip: shot.clip,
                        start: a,
                        end: b,
                        score: score - 0.08 * k as f64,
                        motion: shot.motion,
                        speech,
                        unit,
                        loud: shot.loudness,
                        hooked: false,
                    });
                    unit += 1;
                }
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
    (&["no way", "nope"], "nope"),
    (&["fail", "oops", "mistake", "fell"], "fail"),
    (&["fire", "lit", "on fire"], "fire"),
    (&["crazy", "mind blown", "blew my mind"], "mindblown"),
    (&["cute", "adorable", "baby", "puppy", "kitten"], "cute"),
    (&["fact", "true", "exactly", "truth"], "facts"),
    (&["love", "beautiful"], "love"),
    (&["twist", "plot", "suddenly"], "plottwist"),
];

/// Whether `text` says one of `triggers`: whole words or phrases, so "hot" is not in "shot" and
/// "mind" is not in "remind"; a trigger with punctuation ("really?") is matched as written.
fn says<S: AsRef<str>>(text: &str, triggers: &[S]) -> bool {
    let t = text.to_lowercase();
    let words = format!(" {} ", t.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    triggers
        .iter()
        .map(AsRef::as_ref)
        .any(|w| if w.chars().all(|c| c.is_alphanumeric() || c == ' ') { words.contains(&format!(" {w} ")) } else { t.contains(w) })
}

fn has_any(text: &str, words: &[String]) -> bool {
    !words.is_empty() && says(text, words)
}

fn sticker_for(text: &str) -> Option<&'static str> {
    STICKER_WORDS.iter().find(|(triggers, _)| says(text, triggers)).map(|(_, s)| *s)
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

fn unit_len(pieces: &[Piece], u: &[usize]) -> f64 {
    u.iter().map(|&i| pieces[i].end - pieces[i].start).sum()
}

fn spoken(pieces: &[Piece], u: &[usize]) -> bool {
    u.first().is_some_and(|&i| pieces[i].speech.is_some())
}

fn first_of(pieces: &[Piece], u: &[usize]) -> (usize, f64) {
    u.first().map(|&i| (pieces[i].clip, pieces[i].start)).unwrap_or((0, 0.0))
}

/// The strongest units until the target length, at most two per shot on the first pass.
fn strongest_units(pieces: &[Piece], units: &[Vec<usize>], target: f64) -> Vec<usize> {
    let mut order: Vec<usize> = (0..units.len()).collect();
    order.sort_by(|a, b| pieces[units[*b][0]].score.total_cmp(&pieces[units[*a][0]].score));
    let mut chosen: Vec<usize> = Vec::new();
    let mut length = 0.0;
    for pass in 0..2 {
        for &u in &order {
            if length >= target {
                break;
            }
            if chosen.contains(&u) {
                continue;
            }
            let shot = &pieces[units[u][0]].shot;
            let per_shot = chosen.iter().filter(|c| pieces[units[**c][0]].shot == *shot).count();
            if pass == 0 && per_shot >= 2 && !spoken(pieces, &units[u]) {
                continue;
            }
            length += unit_len(pieces, &units[u]);
            chosen.push(u);
        }
    }
    if chosen.is_empty()
        && let Some(&u) = order.first()
    {
        chosen.push(u);
    }
    chosen
}

/// A cold open: the strongest moments, up to `seconds`, once more at the start (talk when the
/// edit is mostly talk). The opening plays copies, so the moments stay in their place too.
fn cold_open(pieces: &mut Vec<Piece>, units: &mut Vec<Vec<usize>>, chosen: Vec<usize>, seconds: f64) -> Vec<usize> {
    let total: f64 = chosen.iter().map(|u| unit_len(pieces, &units[*u])).sum();
    let talk: f64 = chosen.iter().filter(|u| spoken(pieces, &units[**u])).map(|u| unit_len(pieces, &units[*u])).sum();
    let want_talk = talk >= total * 0.3;
    let hooked = |u: &usize| units[*u].first().is_some_and(|&i| pieces[i].hooked);
    // the line the type opens on (the result, the reveal), else the strongest moments
    let mut best: Vec<usize> = chosen.iter().copied().filter(hooked).collect();
    if best.is_empty() {
        best = chosen.iter().copied().filter(|u| spoken(pieces, &units[*u]) == want_talk).collect();
    }
    if best.is_empty() {
        best = chosen.clone();
    }
    best.sort_by(|a, b| pieces[units[*b][0]].score.total_cmp(&pieces[units[*a][0]].score));
    // nothing to tease when the strongest moment opens the edit anyway
    if best.first() == chosen.first() {
        return chosen;
    }
    let mut teaser = Vec::new();
    let mut secs = 0.0;
    for u in best {
        let l = unit_len(pieces, &units[u]);
        if !teaser.is_empty() && secs + l > seconds {
            continue;
        }
        secs += l;
        teaser.push(u);
        if secs >= seconds * 0.8 {
            break;
        }
    }
    let mut out = Vec::new();
    for u in teaser {
        let id = units.len();
        let parts: Vec<usize> = units[u]
            .iter()
            .map(|&i| {
                let mut p = pieces[i].clone();
                p.unit = id;
                pieces.push(p);
                pieces.len() - 1
            })
            .collect();
        units.push(parts);
        out.push(id);
    }
    out.extend(chosen);
    out
}

/// One continuous stretch of talk: the run of consecutive spoken units of one clip, with no long
/// silence between them, that scores highest within `target` seconds.
fn best_moment(pieces: &[Piece], units: &[Vec<usize>], target: f64) -> Vec<usize> {
    let talk: Vec<usize> = (0..units.len()).filter(|&u| units[u].first().is_some_and(|&i| pieces[i].speech.is_some())).collect();
    let len = |u: usize| units[u].iter().map(|&i| pieces[i].end - pieces[i].start).sum::<f64>();
    let start = |u: usize| units[u].first().map(|&i| pieces[i].start).unwrap_or(0.0);
    let end = |u: usize| units[u].last().map(|&i| pieces[i].end).unwrap_or(0.0);
    let clip = |u: usize| units[u].first().map(|&i| pieces[i].clip).unwrap_or(0);
    let score = |u: usize| units[u].first().map(|&i| pieces[i].score).unwrap_or(0.0);
    let mut best: (f64, Vec<usize>) = (f64::MIN, Vec::new());
    for a in 0..talk.len() {
        let mut run = vec![talk[a]];
        let mut secs = len(talk[a]);
        let mut value = score(talk[a]) * secs;
        loop {
            if value > best.0 {
                best = (value, run.clone());
            }
            let Some(&next) = talk.get(a + run.len()) else { break };
            let last = run[run.len() - 1];
            if clip(next) != clip(last) || start(next) - end(last) > 7.0 || secs + len(next) > target {
                break;
            }
            secs += len(next);
            value += score(next) * len(next);
            run.push(next);
        }
    }
    best.1
}

/// Footage without speech (clips nobody talks in) spread between the spoken units, so it covers
/// the cuts between sentences instead of waiting at the end. Units stay in their own order.
fn interleave_broll(ctx: &VideoContext, pieces: &[Piece], units: &[Vec<usize>], chosen: Vec<usize>) -> Vec<usize> {
    let broll_clip = |u: usize| units[u].first().map(|&i| pieces[i].clip).and_then(|c| ctx.clips.get(c)).is_some_and(|c| c.sentences.is_empty());
    let (broll, main): (Vec<usize>, Vec<usize>) = chosen.iter().partition(|u| broll_clip(**u));
    if broll.is_empty() || main.len() < 2 || !main.iter().any(|u| units[*u].first().is_some_and(|&i| pieces[i].speech.is_some())) {
        return chosen;
    }
    let mut out = Vec::with_capacity(chosen.len());
    let n = broll.len();
    for (k, m) in main.iter().enumerate() {
        out.push(*m);
        // the b-roll units whose even share of the gaps falls after this unit (none before the first)
        for (j, b) in broll.iter().enumerate() {
            let after = ((j + 1) * main.len() / (n + 1)).clamp(1, main.len());
            if after == k + 1 {
                out.push(*b);
            }
        }
    }
    out
}

/// A transition from the style's mix (none for a plain cut).
fn pick_transition(style: &StyleParams, rng: &mut Rng) -> Option<String> {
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
}

/// The clip whose sound is the song of a music video: the longest clip with sound, nobody talking
/// in it and something loud in it.
fn song_clip(ctx: &VideoContext) -> Option<usize> {
    ctx.clips
        .iter()
        .enumerate()
        .filter(|(_, c)| c.has_audio && c.sentences.is_empty() && c.seconds >= 10.0 && c.shots.iter().any(|s| s.loudness > 0.15))
        .max_by(|a, b| a.1.seconds.total_cmp(&b.1.seconds))
        .map(|(k, _)| k)
}

/// A music video on the footage's own song: the song plays whole, without a cut, and the pictures
/// change on its beats, every few beats (a longer hold now and then), from the strongest shots of
/// all the clips, each used as little as possible.
fn song_plan(ctx: &VideoContext, style: &StyleParams, song: usize, rng: &mut Rng, title: Option<&str>) -> EditPlan {
    let clip = &ctx.clips[song];
    let length = clip.seconds.min(style.target_seconds.max(10.0));
    let mut beats: Vec<f64> = clip.beats.iter().copied().filter(|b| *b > 0.05 && *b < length - 0.05).collect();
    let on_beat = beats.len() >= 8;
    let period = if on_beat { (beats[beats.len() - 1] - beats[0]) / (beats.len() - 1) as f64 } else { 0.5 };
    if !on_beat {
        beats = (1..).map(|k| k as f64 * period).take_while(|t| *t < length - 0.05).collect();
    }
    // whole beats per picture, never so short that the plan runs out of pieces
    let shortest = style.shot_seconds.max(style.min_shot_seconds).max(length / (crate::plan::MAX_SEGMENTS as f64 * 0.8));
    let step = (shortest / period.max(0.05)).round().max(1.0) as usize;
    let mut cuts = vec![0.0];
    let mut k = 0usize;
    loop {
        k += if cuts.len() == 1 || rng.unit() < 0.25 { step * 2 } else { step };
        let Some(&t) = beats.get(k.saturating_sub(1)) else { break };
        cuts.push(t);
    }
    if cuts.last().is_some_and(|t| length - t < 0.4) {
        cuts.pop();
    }
    cuts.push(length);
    // the shots pictures can come from: nobody talking, long enough to show something
    let shots: Vec<&Shot> = ctx.shots().filter(|s| s.speech_ratio < 0.3 && s.seconds() >= 0.3).collect();
    let mut used = vec![0.0f64; shots.len()];
    let mut times = vec![0usize; shots.len()];
    let mut last: Option<usize> = None;
    let mut segments: Vec<Segment> = Vec::new();
    for w in cuts.windows(2) {
        let d = w[1] - w[0];
        let pick = (0..shots.len())
            .filter(|&i| Some(i) != last && shots[i].seconds() >= d * 0.5)
            .max_by(|a, b| {
                let v = |i: usize| shot_score(shots[i], style) + 0.4 * shots[i].loudness - 0.5 * times[i] as f64;
                v(*a).total_cmp(&v(*b))
            })
            .or(last);
        let Some(i) = pick else { break };
        let sh = shots[i];
        let mut speed = if rng.unit() < style.slow_rate && sh.motion >= 0.25 { style.slow_speed } else { 100.0 };
        let mut src = d * speed / 100.0;
        if src > sh.seconds() {
            // a short shot fills its beats in slow motion
            speed = (sh.seconds() / d * 100.0).max(10.0);
            src = sh.seconds();
        }
        // carry on through the shot where it was left, from the top when it runs out
        let room = (sh.seconds() - src).max(0.0);
        let start = sh.start + if room > 0.0 { used[i] % (room + 1e-9) } else { 0.0 };
        used[i] += src;
        times[i] += 1;
        last = Some(i);
        let transition = if !segments.is_empty() && rng.unit() < style.transition_rate * 0.5 { pick_transition(style, rng) } else { None };
        let zoom = if rng.unit() < style.zoom_rate { style.zoom_scale } else { 100.0 };
        let caption = (segments.is_empty() && style.hook_title).then(|| title.map(str::to_string)).flatten();
        segments.push(Segment { shot: sh.id.clone(), clip: sh.clip, start, end: start + src, speed, transition, zoom, caption });
    }
    let mut plan = EditPlan {
        title: title.map(str::to_string),
        aspect: style.aspect,
        look: style.look.clone(),
        look_intensity: style.look_intensity,
        vignette: style.vignette,
        saturation: style.saturation,
        contrast: style.contrast,
        captions: false,
        transition_frames: style.transition_frames.round().clamp(2.0, 60.0) as u32,
        segments,
        music: Vec::new(),
        stickers: Vec::new(),
        notes: None,
        song: Some(SongCue {
            clip: song,
            start: 0.0,
            end: length,
            reason: Some(if on_beat {
                format!("the song of {} plays whole; pictures change on its beats ({:.0} BPM)", clip.name, 60.0 / period)
            } else {
                format!("the song of {} plays whole; no steady beat found, so pictures change every half second or so", clip.name)
            }),
        }),
    };
    plan.notes = Some(explain(style, &plan));
    plan
}

/// Make a plan. `variation` changes the random choices (0 is the default plan); `title` is text
/// for the opening hook.
pub fn plan(ctx: &VideoContext, style: &StyleParams, variation: u64, title: Option<&str>) -> EditPlan {
    let ids: String = ctx.clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join("|");
    let mut rng =
        Rng::new(hash(&ids) ^ hash(&format!("{:.3}{:.3}{}", style.shot_seconds, style.energy, style.look)) ^ variation.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    if style.keep_song
        && let Some(song) = song_clip(ctx)
    {
        return song_plan(ctx, style, song, &mut rng, title);
    }
    let mut pieces = candidates(ctx, style);
    let target =
        if style.keep_speech && !style.one_moment && style.target_seconds >= ctx.total_seconds() { f64::INFINITY } else { style.target_seconds.max(3.0) };
    // the pieces of each unit, in recorded order
    let mut units: Vec<Vec<usize>> = Vec::new();
    for (i, p) in pieces.iter().enumerate() {
        if units.len() <= p.unit {
            units.resize(p.unit + 1, Vec::new());
        }
        units[p.unit].push(i);
    }
    units.retain(|u| !u.is_empty());
    let mut chosen_units = if style.one_moment && units.iter().any(|u| spoken(&pieces, u)) {
        // the opening line is played again inside the moment: leave room for it
        best_moment(&pieces, &units, (target - style.teaser_seconds).max(3.0))
    } else {
        strongest_units(&pieces, &units, target)
    };
    // order: recorded order for story-led styles, strongest first for the others
    let chrono = style.chronological >= 0.5 || style.one_moment;
    if chrono {
        chosen_units.sort_by(|a, b| first_of(&pieces, &units[*a]).partial_cmp(&first_of(&pieces, &units[*b])).unwrap_or(std::cmp::Ordering::Equal));
        if style.keep_speech {
            chosen_units = interleave_broll(ctx, &pieces, &units, chosen_units);
        }
    } else {
        chosen_units.sort_by(|a, b| pieces[units[*b][0]].score.total_cmp(&pieces[units[*a][0]].score));
        // mix the strong middle a little so it isn't a ranking; the hook stays first
        for k in (2..chosen_units.len()).rev() {
            let j = 1 + (rng.next() as usize % k);
            chosen_units.swap(k, j);
        }
    }
    if style.teaser_seconds > 0.0 && chosen_units.len() > 2 {
        chosen_units = cold_open(&mut pieces, &mut units, chosen_units, style.teaser_seconds);
    } else if style.hook_first && chrono && !style.one_moment && chosen_units.len() > 2 {
        // open on the strongest unit: talk only when the edit is led by talk (a travel film with
        // a few spoken tips still opens on its pictures)
        let total: f64 = chosen_units.iter().map(|u| unit_len(&pieces, &units[*u])).sum();
        let talk: f64 = chosen_units.iter().filter(|u| spoken(&pieces, &units[**u])).map(|u| unit_len(&pieces, &units[*u])).sum();
        let talk_led = style.keep_speech && talk >= total * 0.3;
        let hooked = (0..chosen_units.len()).find(|&k| units[chosen_units[k]].first().is_some_and(|&i| pieces[i].hooked));
        let best = hooked.or_else(|| {
            (0..chosen_units.len())
                .filter(|&k| talk_led || !spoken(&pieces, &units[chosen_units[k]]))
                .max_by(|a, b| pieces[units[chosen_units[*a]][0]].score.total_cmp(&pieces[units[chosen_units[*b]][0]].score))
        });
        if let Some(k) = best {
            let hook = chosen_units.remove(k);
            chosen_units.insert(0, hook);
        }
    }
    let mut chosen: Vec<usize> = Vec::new();
    let mut first_in_unit: Vec<bool> = Vec::new();
    for u in &chosen_units {
        for (k, &i) in units[*u].iter().enumerate() {
            chosen.push(i);
            first_in_unit.push(k == 0);
        }
    }

    let pick_transition = |rng: &mut Rng| pick_transition(style, rng);

    let mut segments: Vec<Segment> = Vec::new();
    let mut zoomed_last = false;
    for (k, &i) in chosen.iter().enumerate() {
        if !first_in_unit[k] {
            // the next part of the same passage: a straight continuation
            let p = &pieces[i];
            let zoom = segments.last().map(|s| s.zoom).unwrap_or(100.0);
            segments.push(Segment { shot: p.shot.clone(), clip: p.clip, start: p.start, end: p.end, speed: 100.0, transition: None, zoom, caption: None });
            continue;
        }
        let p = &mut pieces[i];
        let mut speed = 100.0;
        if p.speech.is_none() {
            let r = rng.unit();
            if r < style.slow_rate && (p.motion >= 0.25 || p.loud >= 0.6) {
                speed = style.slow_speed;
                // slow motion shows less of the shot for about the same time on screen
                let keep = ((p.end - p.start) * speed / 100.0).max(crate::plan::MIN_SEGMENT_SECONDS * 2.0);
                p.end = (p.start + keep).min(p.end);
            } else if r >= style.slow_rate && r < style.slow_rate + style.fast_rate && p.motion < 0.6 {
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
        song: None,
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
    if cues.len() > 2 {
        // talk and pictures take turns all through: one bed under everything, quieter under the voice
        return vec![MusicCue {
            from: 0,
            to: plan.segments.len() - 1,
            mood,
            track,
            volume_db: style.music_db.min(-16.0),
            duck: true,
            reason: Some("talk and pictures take turns all through, so music runs under the whole edit and gets quieter while someone speaks".into()),
        }];
    }
    cues
}

/// Stickers where a spoken line or a big moment calls for one, about `sticker_rate` per piece.
fn sticker_cues(style: &StyleParams, plan: &EditPlan, speech: &[Option<String>], pieces: &[Piece], chosen: &[usize], rng: &mut Rng) -> Vec<StickerCue> {
    if style.sticker_rate <= 0.0 {
        return Vec::new();
    }
    let budget = ((plan.segments.len() as f64 * style.sticker_rate).round() as usize).max(1);
    let starts = plan.segment_starts();
    let corners = ["top-right", "top-left", "bottom-right", "bottom-left"];
    let mut out: Vec<StickerCue> = Vec::new();
    // spoken triggers first
    for (k, s) in speech.iter().enumerate() {
        if out.len() >= budget {
            break;
        }
        if let Some(id) = s.as_deref().and_then(sticker_for)
            && out.last().is_none_or(|l| k > l.segment + 1)
            && !out.iter().any(|o| o.sticker == id && starts[k] - starts[o.segment] < 15.0)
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
                beats: Vec::new(),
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
    /// A person talking to the camera (clip 1, the camera angle changes every 2 s, in the middle of
    /// sentences of 3 s with 2 s silences between them) and a clip nobody talks in (clip 2).
    fn talk_and_broll() -> VideoContext {
        let talk_shots = (0..30)
            .map(|s| Shot {
                id: format!("c1s{}", s + 1),
                clip: 0,
                start: s as f64 * 2.0,
                end: s as f64 * 2.0 + 2.0,
                motion: 0.15,
                brightness: 0.5,
                colorfulness: 0.4,
                speech_ratio: 0.6,
                ..Default::default()
            })
            .collect();
        // line 8 is the one with a reaction in it
        let text = |k: usize| if k == 8 { "no way, that is huge!".to_string() } else { format!("line {k} about the market") };
        let sentences = (0..12).map(|k| Sentence { start: 0.5 + k as f64 * 5.0, end: 3.5 + k as f64 * 5.0, text: text(k) }).collect();
        let broll_shots = (0..8)
            .map(|s| Shot {
                id: format!("c2s{}", s + 1),
                clip: 1,
                start: s as f64 * 4.0,
                end: s as f64 * 4.0 + 4.0,
                motion: 0.5,
                brightness: 0.5,
                colorfulness: 0.6,
                ..Default::default()
            })
            .collect();
        let clip = |id: &str, name: &str, seconds: f64, shots, sentences| ClipContext {
            id: id.into(),
            name: name.into(),
            seconds,
            width: 1920,
            height: 1080,
            fps: 30.0,
            has_audio: true,
            shots,
            sentences,
            beats: Vec::new(),
        };
        VideoContext {
            clips: vec![clip("c1", "talk.mov", 60.0, talk_shots, sentences), clip("c2", "street.mov", 32.0, broll_shots, Vec::new())],
            ..Default::default()
        }
    }

    fn typed(id: &str) -> StyleParams {
        crate::video_types::find(id).and_then(|t| t.style_params()).unwrap_or_else(|| panic!("{id}"))
    }

    /// Spoken pieces of clip 1, merged where one runs straight on from the last (one passage).
    fn passages_of(p: &EditPlan) -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = Vec::new();
        for s in p.segments.iter().filter(|s| s.clip == 0) {
            match out.last_mut() {
                Some(l) if (s.start - l.1).abs() < 1e-6 => l.1 = s.end,
                _ => out.push((s.start, s.end)),
            }
        }
        out
    }

    #[test]
    fn a_sentence_across_a_camera_change_stays_whole_with_no_transition_or_zoom_change_inside() {
        let ctx = talk_and_broll();
        for id in ["vlog", "review", "event_film", "ride_vlog"] {
            let p = plan(&ctx, &typed(id), 0, None);
            let runs = passages_of(&p);
            for x in &ctx.clips[0].sentences {
                assert!(
                    runs.iter().any(|r| r.0 <= x.start + 1e-6 && r.1 >= x.end - 1e-6) || runs.iter().all(|r| r.1 <= x.start || r.0 >= x.end),
                    "{id}: {x:?} cut in {runs:?}"
                );
            }
            for w in p.segments.windows(2) {
                if w[1].clip == w[0].clip && (w[1].start - w[0].end).abs() < 1e-6 && w[1].clip == 0 {
                    assert!(w[1].transition.is_none() && (w[1].zoom - w[0].zoom).abs() < 1e-9, "{id}: {:?}", w[1]);
                }
            }
        }
    }

    #[test]
    fn silences_of_a_talking_clip_are_left_out_and_b_roll_covers_the_talk() {
        let ctx = talk_and_broll();
        let p = plan(&ctx, &typed("vlog"), 0, None);
        let said = &ctx.clips[0].sentences;
        for s in p.segments.iter().filter(|s| s.clip == 0) {
            assert!(said.iter().any(|x| x.end > s.start && x.start < s.end), "dead air kept: {s:?}");
        }
        let last_talk = p.segments.iter().rposition(|s| s.clip == 0).unwrap_or(0);
        let first_broll = p.segments.iter().position(|s| s.clip == 1).unwrap_or(usize::MAX);
        assert!(first_broll < last_talk, "b-roll waits until the talk is over");
    }

    #[test]
    fn a_podcast_opens_cold_on_a_moment_it_plays_again_later() {
        let ctx = talk_and_broll();
        let p = plan(&ctx, &typed("podcast"), 0, None);
        let open = &p.segments[0];
        let line = &ctx.clips[0].sentences[8];
        assert!(line.start >= open.start && line.start < open.end, "{open:?}");
        assert!(p.segments[1..].iter().any(|s| s.clip == open.clip && s.start <= open.start + 1e-6 && s.end >= open.end - 1e-6), "{open:?}");
        let without = plan(&ctx, &style("podcast"), 0, None);
        assert!(p.edit_seconds() > without.edit_seconds());
    }

    #[test]
    fn a_podcast_clip_is_one_continuous_stretch_of_talk() {
        let ctx = talk_and_broll();
        let mut st = typed("podcast_clips");
        st.target_seconds = 20.0;
        let p = plan(&ctx, &st, 0, None);
        let mut runs = passages_of(&p);
        // an opening line replayed from inside the moment is not part of the stretch
        if runs.len() > 1 && runs[1..].iter().any(|r| r.0 <= runs[0].0 + 1e-6 && r.1 >= runs[0].1 - 1e-6) {
            runs.remove(0);
        }
        assert!(runs.len() >= 2);
        for w in runs.windows(2) {
            assert!(w[1].0 > w[0].1 && w[1].0 - w[0].1 < 7.0, "{runs:?}");
        }
        assert!(p.edit_seconds() <= st.target_seconds + 1e-6);
    }

    #[test]
    fn stickers_match_whole_words() {
        assert_eq!(sticker_for("it stayed cold in a hot car"), None);
        assert_eq!(sticker_for("that was a great shot, remind me"), None);
        assert_eq!(sticker_for("this is lit"), Some("fire"));
        assert_eq!(sticker_for("Haha, no"), Some("lol"));
    }
    /// A song clip (sound, nobody talking, a beat every half second) and a second clip of pictures.
    fn song_and_pictures() -> VideoContext {
        let shots = |c: usize, n: usize, len: f64| -> Vec<Shot> {
            (0..n)
                .map(|s| Shot {
                    id: format!("c{}s{}", c + 1, s + 1),
                    clip: c,
                    start: s as f64 * len,
                    end: (s + 1) as f64 * len,
                    motion: 0.2 + 0.1 * (s % 5) as f64,
                    brightness: 0.5,
                    colorfulness: 0.5,
                    loudness: if c == 0 { 0.6 } else { 0.0 },
                    ..Default::default()
                })
                .collect()
        };
        let song = ClipContext {
            id: "c1".into(),
            name: "song.mov".into(),
            seconds: 60.0,
            has_audio: true,
            shots: shots(0, 10, 6.0),
            beats: (1..120).map(|k| k as f64 * 0.5).collect(),
            ..Default::default()
        };
        let pictures = ClipContext { id: "c2".into(), name: "street.mov".into(), seconds: 30.0, shots: shots(1, 6, 5.0), ..Default::default() };
        VideoContext { clips: vec![song, pictures], ..Default::default() }
    }

    #[test]
    fn a_music_video_keeps_the_song_whole_and_cuts_the_pictures_on_its_beats() {
        let ctx = song_and_pictures();
        let mut p = plan(&ctx, &typed("music_video"), 0, None);
        assert!(p.validate(&ctx, &typed("music_video")).is_ok());
        let song = p.song.clone().unwrap_or_else(|| panic!("no song"));
        assert_eq!(song.clip, 0);
        assert!(song.end - song.start >= ctx.clips[0].seconds - 1e-6, "{song:?}");
        assert!((p.edit_seconds() - (song.end - song.start)).abs() < 0.01, "{} s of pictures", p.edit_seconds());
        assert!(p.music.is_empty() && p.stickers.is_empty());
        assert!(p.segments.iter().any(|s| s.clip == 1), "the other clip's pictures are used too");
        let beats = &ctx.clips[0].beats;
        for t in &p.segment_starts()[1..] {
            assert!(beats.iter().any(|b| (b - t).abs() < 0.01), "cut at {t} s is off the beat");
        }
    }

    #[test]
    fn gaming_highlights_are_never_sped_up_and_slow_down_loud_moments() {
        let mut ctx = song_and_pictures();
        ctx.clips[0].beats.clear();
        let p = plan(&ctx, &typed("gaming"), 0, None);
        assert!(p.song.is_none());
        assert!(p.segments.iter().all(|s| s.speed <= 100.0 + 1e-9), "{:?}", p.segments.iter().map(|s| s.speed).collect::<Vec<_>>());
        assert!(p.segments.iter().any(|s| s.speed < 100.0));
    }

    #[test]
    fn a_tutorial_opens_on_its_finished_result() {
        let mut ctx = talk_and_broll();
        ctx.clips[0].sentences[5].text = "here is the finished result".into();
        let p = plan(&ctx, &typed("tutorial"), 0, None);
        let line = &ctx.clips[0].sentences[5];
        let open = &p.segments[0];
        assert!(open.clip == 0 && line.start < open.end && line.end > open.start, "{open:?}");
    }
}
