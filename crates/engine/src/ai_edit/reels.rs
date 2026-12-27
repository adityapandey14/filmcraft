//! Sequence ▸ AI Auto Edit ▸ Generate Vertical Videos (`ai.generateReels`): several short 9:16
//! videos of different kinds from one batch of videos and photos.
//!
//! It runs as an AI Auto Edit job: the clips are transcribed when they have speech and no
//! transcript, analysed for shots, movement, colour and sound, and the photos measured; then
//! [`filmcraft_ai_edit::reels`] plans every video (style, pieces on the beat, framing on the subject,
//! camera moves, transitions, text, music) and each becomes its own sequence, all in one undo step
//! ("Generate Vertical Videos"). With `export` each sequence is also rendered to an MP4.

use std::collections::BTreeMap;
use std::path::PathBuf;

use filmcraft_ai_edit::context::VideoContext;
use filmcraft_ai_edit::reels::{self as plan, Framing, Photo, ReelInput, ReelPlan, ReelRequest, Source};
use filmcraft_media::MediaKind;
use filmcraft_project::{ClipId, ItemId, ItemKind};
use filmcraft_time::Tick;
use serde_json::{Value, json};

use super::{ANALYSIS_WIDTH, AutoRequest, Work, clip_ids, launch, load_settings, lock, music_dir, provider_config, split_clips, stopped, ticks, write_music};
use crate::commands::{CommandSpec, always, bad, bool_p, str_p, u64_p};
use crate::{EngineError, Result, Session};

pub const CMD: &str = "ai.generateReels";
/// Most videos and photos one batch takes.
const MAX_MEDIA: usize = 80;
/// Frame rate of the videos made.
const FPS: f64 = 30.0;
/// Width photos are measured at.
const PHOTO_WIDTH: f64 = 400.0;

pub(super) fn command() -> CommandSpec {
    CommandSpec {
        id: CMD,
        label: "Generate Vertical Videos…",
        menu: &["Sequence", "AI Auto Edit"],
        shortcut: None,
        params: r#"{"paths":[path]? (import these videos and photos first and use them),"items":[itemId]? (videos and photos already in the project; default: the selected project items, else every video and photo in the project),"count":n=5 (1 to 12),"styles":["highlights|beat_montage|photo_story|story|fast_cuts|cinematic"]|"a,b"? (default: every style the material suits, in turn),"seconds":f64? (length of each video; default: each style's own),"title":str? (text over the opening),"music":bool=true,"variation":n=0 (other picks and music for the same material),"transcribe":bool=true,"export":bool=false (also render each video to an MP4),"exportFolder":path? (default: Vertical Videos beside the project, else in FilmCraft's data folder),"scale":f64=1 (render size, 0.25 to 1),"wait":bool=false}"#,
        enabled: always,
        run: generate,
        journal: true,
        named: crate::commands::NamedKeys::NONE,
    }
}

/// `ai.reelStyles`: the kinds of vertical video, for the dialog and for agents.
pub(super) fn list_styles(_: &mut Session, _: &Value) -> Result<Value> {
    let styles: Vec<Value> = plan::styles()
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "description": s.description,
                "seconds": s.seconds,
                "music": s.mood,
                "bpm": filmcraft_ai_edit::music::bpm(s.mood),
                "needs": match s.order {
                    plan::Order::Photos => "photos",
                    plan::Order::Story => "speech",
                    plan::Order::Best => "videos",
                    _ => "videos or photos",
                },
            })
        })
        .collect();
    Ok(json!({"styles": styles, "maxCount": plan::MAX_REELS, "frame": [plan::WIDTH, plan::HEIGHT]}))
}

/// What `ai.generateReels` was asked for, beside the request it shares with an auto edit.
#[derive(Clone, Debug)]
pub struct ReelJob {
    pub photos: Vec<ItemId>,
    pub request: ReelRequest,
    pub export: bool,
    pub export_folder: Option<String>,
    pub scale: f64,
    /// The command waits for the result (renders wait too).
    pub wait: bool,
    /// One video edited like a reference video (`ai.matchReference`) instead of a batch.
    pub reference: Option<RefJob>,
}

/// The reference of `ai.matchReference`.
#[derive(Clone, Debug)]
pub struct RefJob {
    /// The reference video, imported into the project.
    pub item: ItemId,
    pub name: String,
    pub sound: RefSound,
    /// The link it came from, if any.
    pub link: Option<String>,
}

/// The sound under a matched video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefSound {
    /// The clips' own sound.
    Mine,
    /// The reference's sound, under the whole video.
    Reference,
    None,
}

impl ReelJob {
    /// What the command is called in messages and in the undo list.
    pub fn title(&self) -> &'static str {
        if self.reference.is_some() { super::reference::TITLE } else { "Generate Vertical Videos" }
    }

    /// The command's id, for error toasts.
    pub fn command(&self) -> &'static str {
        if self.reference.is_some() { super::reference::CMD } else { CMD }
    }
}

fn is_video(s: &Session, i: ItemId) -> bool {
    s.project.resolve_media(i).is_some_and(|(_, m, _)| m.info.video.is_some() && matches!(m.info.kind, MediaKind::Movie | MediaKind::ImageSequence))
}

fn is_photo(s: &Session, i: ItemId) -> bool {
    s.project.resolve_media(i).is_some_and(|(_, m, _)| m.info.video.is_some() && m.info.kind == MediaKind::Still)
}

fn generate(s: &mut Session, p: &Value) -> Result<Value> {
    if s.ai_jobs.iter().any(|j| s.jobs.iter().any(|x| x.id == j.job)) {
        return Err(EngineError::Other("an AI Auto Edit is already running; wait for it or stop it in the jobs list".into()));
    }
    let mut items: Vec<ItemId> = Vec::new();
    if let Some(paths) = p.get("paths") {
        let list: Vec<String> = paths
            .as_array()
            .ok_or_else(|| bad(CMD, "`paths` is a list of files"))?
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .map(str::to_string)
            .collect();
        if !list.is_empty() {
            let seq = s.state.active_sequence;
            let r = s.execute("file.import", json!({"paths": list}))?;
            s.state.active_sequence = seq;
            items.extend(r["items"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(ItemId));
        }
    }
    if let Some(list) = p.get("items") {
        let a = list.as_array().ok_or_else(|| bad(CMD, "`items` is a list of item ids"))?;
        for v in a {
            let id = ItemId(v.as_u64().ok_or_else(|| bad(CMD, "`items` is a list of item ids"))?);
            if !is_video(s, id) && !is_photo(s, id) {
                return Err(bad(CMD, format!("item {} is not a video or a photo", id.0)));
            }
            items.push(id);
        }
    }
    if items.is_empty() {
        items = s.state.project_selection.iter().copied().filter(|i| is_video(s, *i) || is_photo(s, *i)).collect();
    }
    if items.is_empty() {
        let mut all: Vec<(u64, ItemId)> = s
            .project
            .items
            .values()
            .filter(|it| matches!(it.kind, ItemKind::Media(_)) && (is_video(s, it.id) || is_photo(s, it.id)))
            .map(|it| (it.created, it.id))
            .collect();
        all.sort();
        items = all.into_iter().map(|x| x.1).collect();
    }
    let mut seen = std::collections::BTreeSet::new();
    items.retain(|i| seen.insert(*i));
    let (videos, photos): (Vec<ItemId>, Vec<ItemId>) = items.iter().copied().filter(|i| is_video(s, *i) || is_photo(s, *i)).partition(|i| is_video(s, *i));
    if videos.is_empty() && photos.is_empty() {
        return Err(EngineError::Other("there are no videos or photos to use: add some first".into()));
    }
    if videos.len() + photos.len() > MAX_MEDIA {
        return Err(bad(CMD, format!("one batch takes at most {MAX_MEDIA} videos and photos; choose fewer")));
    }
    let styles: Vec<String> = match p.get("styles") {
        Some(Value::String(x)) => x.split([',', ' ', '+']).map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect(),
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        Some(Value::Null) | None => Vec::new(),
        Some(_) => return Err(bad(CMD, "`styles` is a list of style ids (see ai.reelStyles)")),
    };
    for st in &styles {
        if plan::find_style(st).is_none() {
            return Err(bad(CMD, format!("unknown style `{st}` (see ai.reelStyles)")));
        }
    }
    let seconds = p.get("seconds").and_then(Value::as_f64);
    if let Some(x) = seconds
        && !(plan::MIN_SECONDS..=plan::MAX_SECONDS).contains(&x)
    {
        return Err(bad(CMD, format!("`seconds` is {} to {} s", plan::MIN_SECONDS, plan::MAX_SECONDS)));
    }
    let count = u64_p(p, "count").unwrap_or(5);
    if count == 0 || count as usize > plan::MAX_REELS {
        return Err(bad(CMD, format!("`count` is 1 to {}", plan::MAX_REELS)));
    }
    let title = str_p(p, "title").map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    let set = load_settings();
    let provider = filmcraft_ai_edit::providers::find("builtin").ok_or_else(|| EngineError::Other("the built-in planner is missing".into()))?;
    let config = provider_config(&provider, &set, None);
    let req = AutoRequest {
        items: videos,
        style: "auto".into(),
        provider,
        config,
        notes: None,
        title: title.clone(),
        aspect: Some(filmcraft_ai_edit::styles::Aspect::Vertical),
        music: bool_p(p, "music").unwrap_or(true),
        stickers: false,
        captions: None,
        variation: u64_p(p, "variation").unwrap_or(0),
        music_folder: None,
        sticker_folder: None,
        notes_out: Vec::new(),
        video_type: None,
        upload_kit: false,
        kit_folder: None,
        thumbnails: 0,
        reels: Some(ReelJob {
            photos,
            request: ReelRequest {
                count: count as usize,
                styles,
                seconds,
                title,
                music: bool_p(p, "music").unwrap_or(true),
                variation: u64_p(p, "variation").unwrap_or(0),
            },
            export: bool_p(p, "export").unwrap_or(false),
            export_folder: str_p(p, "exportFolder").map(str::trim).filter(|f| !f.is_empty()).map(str::to_string),
            scale: p.get("scale").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.25, 1.0),
            wait: bool_p(p, "wait").unwrap_or(false) || cfg!(target_arch = "wasm32"),
            reference: None,
        }),
    };
    let wait = bool_p(p, "wait").unwrap_or(false) || cfg!(target_arch = "wasm32");
    launch(s, req, bool_p(p, "transcribe").unwrap_or(true), wait, "Generate Vertical Videos")
}

// ---------------------------------------------------------------------------------------------
// Analysis and planning (on the job's thread)

/// A photo to measure.
pub struct PhotoWork {
    name: String,
    src: filmcraft_media::SharedSource,
    width: u32,
    height: u32,
}

pub(super) fn photo_work(s: &Session, job: &ReelJob) -> Vec<PhotoWork> {
    job.photos
        .iter()
        .filter_map(|i| {
            let (_, m, _) = s.project.resolve_media(*i)?;
            let v = m.info.video.clone()?;
            let src = s.source(*i)?;
            let name = s.project.item(*i).map(|it| it.name.clone()).unwrap_or_default();
            Some(PhotoWork { name, src, width: v.width, height: v.height })
        })
        .collect()
}

/// The reference video of a match, to analyse.
pub struct ReferenceWork {
    src: filmcraft_media::SharedSource,
    /// Start in the media and length, seconds.
    offset: f64,
    seconds: f64,
    width: u32,
    height: u32,
}

pub(super) fn reference_work(s: &Session, job: &ReelJob) -> Option<ReferenceWork> {
    let r = job.reference.as_ref()?;
    let (_, m, range) = s.project.resolve_media(r.item)?;
    let v = m.info.video.clone()?;
    let src = s.source(r.item)?;
    let (offset, seconds) = match range {
        Some(x) => (x.start.seconds(), x.duration.seconds()),
        None => (0.0, m.info.duration.seconds()),
    };
    Some(ReferenceWork { src, offset, seconds, width: v.width, height: v.height })
}

/// The plans, and what the build needs beside them.
pub struct PlannedReels {
    pub ctx: VideoContext,
    pub photos: Vec<Photo>,
    pub plans: Vec<ReelPlan>,
    /// Generated music per plan.
    pub music: Vec<Option<PathBuf>>,
    pub warnings: Vec<String>,
    /// How the reference of a match is edited.
    pub profile: Option<filmcraft_ai_edit::reference::StyleProfile>,
}

fn frame_at(src: &filmcraft_media::SharedSource, t: f64, scale: f32) -> Option<(Vec<u8>, usize, usize)> {
    let f = src.video_frame(filmcraft_media::FrameRequest { time: Tick::from_seconds_f64(t.max(0.0)), scale }).ok()?;
    Some((f.to_rgba8().to_vec(), f.width as usize, f.height as usize))
}

/// What a vertical-video job looks at beside the clips.
pub struct Extras {
    pub photos: Vec<PhotoWork>,
    /// The reference of a match.
    pub reference: Option<ReferenceWork>,
}

pub(super) fn plan_job(
    job: &ReelJob,
    mut ctx: VideoContext,
    work: &[(Work, f64)],
    extras: Extras,
    mut warnings: Vec<String>,
    prog: &filmcraft_export::Progress,
    done: &mut u64,
) -> std::result::Result<PlannedReels, String> {
    use std::sync::atomic::Ordering;
    let Extras { photos, reference } = extras;
    if job.reference.is_some() {
        return plan_reference(job, ctx, work, reference, warnings, prog, done);
    }
    // short pieces show every cut the few-frames-a-second analysis missed: look again, closer
    *lock(&prog.status) = "Looking for cuts inside the shots…".into();
    split_hidden_cuts(&mut ctx, work, prog)?;
    // where the subject of each shot is: the middle frame and one a moment later, for what moves
    *lock(&prog.status) = "Finding the subject of each shot…".into();
    let mut looks = BTreeMap::new();
    for (w, offset) in work {
        let Some(clip) = ctx.clips.iter().find(|c| c.id == format!("c{}", w.index + 1)) else { continue };
        let scale = (ANALYSIS_WIDTH / f64::from(w.width.max(1))).min(1.0) as f32;
        for sh in &clip.shots {
            if stopped(prog) {
                return Err("Stopped: nothing was changed".into());
            }
            let mid = (sh.start + sh.end) / 2.0;
            let Some((a, fw, fh)) = frame_at(&w.src, mid + offset, scale) else { continue };
            let b = frame_at(&w.src, (mid + 0.2).min(sh.end - 0.02) + offset, scale).filter(|(_, x, y)| *x == fw && *y == fh);
            looks.insert(sh.id.clone(), plan::shot_look(&a, fw, fh, b.as_ref().map(|x| x.0.as_slice())));
        }
    }
    let mut measured = Vec::new();
    for (k, p) in photos.iter().enumerate() {
        if stopped(prog) {
            return Err("Stopped: nothing was changed".into());
        }
        *lock(&prog.status) = format!("Looking at photo {} of {}…", k + 1, photos.len());
        let scale = (PHOTO_WIDTH / f64::from(p.width.max(1))).min(1.0) as f32;
        let Some((rgba, w, h)) = frame_at(&p.src, 0.0, scale) else {
            warnings.push(format!("{}: the photo could not be read; it was left out", p.name));
            measured.push(Photo { name: p.name.clone(), ..Default::default() });
            continue;
        };
        let (brightness, colorfulness, sharpness) = plan::photo_stats(&rgba, w, h);
        measured.push(Photo {
            name: p.name.clone(),
            width: p.width,
            height: p.height,
            brightness,
            colorfulness,
            sharpness,
            focus: plan::focus_point(&rgba, w, h, None),
        });
        *done += 1;
        prog.done.store(*done, Ordering::Relaxed);
    }
    *lock(&prog.status) = "Planning the videos…".into();
    let input = ReelInput { ctx: &ctx, photos: &measured, shots: &looks };
    let (styles, notes) = plan::pick_styles(&job.request, &input);
    warnings.extend(notes);
    if styles.is_empty() {
        return Err("there is not enough material for any kind of vertical video: add a video clip or at least two photos".into());
    }
    let plans = plan::plan_reels(&job.request, &input);
    if plans.is_empty() {
        return Err("no video could be planned from this material".into());
    }

    // the music of each video, long enough from where it starts
    let mut music = Vec::new();
    let dir = music_dir();
    for (k, p) in plans.iter().enumerate() {
        let Some(m) = &p.music else {
            music.push(None);
            continue;
        };
        let Some(dir) = dir.as_ref() else {
            warnings.push("No data folder for generated music: the videos have no music".into());
            music.push(None);
            continue;
        };
        *lock(&prog.status) = format!("Making the music for video {} of {}…", k + 1, plans.len());
        match write_music(dir, &m.mood, m.offset + p.seconds() + 0.1, m.seed) {
            Ok(path) => music.push(Some(path)),
            Err(e) => {
                warnings.push(e);
                music.push(None);
            }
        }
    }
    *done += 10;
    prog.done.store(*done, Ordering::Relaxed);
    Ok(PlannedReels { ctx, photos: measured, plans, music, warnings, profile: None })
}

/// Most frames of a reference looked at.
const REFERENCE_FRAMES: f64 = 1500.0;

/// `ai.matchReference`: measure how the reference is edited, then plan the footage the same way.
fn plan_reference(
    job: &ReelJob,
    mut ctx: VideoContext,
    work: &[(Work, f64)],
    reference: Option<ReferenceWork>,
    warnings: Vec<String>,
    prog: &filmcraft_export::Progress,
    done: &mut u64,
) -> std::result::Result<PlannedReels, String> {
    use filmcraft_ai_edit::reference::{self as rf, Colour, MatchInput, MatchRequest, ReferenceAnalyser};
    use std::sync::atomic::Ordering;
    let rj = job.reference.as_ref().ok_or("there is no reference video")?;
    let r = reference.ok_or("the reference video could not be opened")?;
    *lock(&prog.status) = "Studying how the reference is edited…".into();
    // ten frames a second finds every cut and camera move; a long reference is looked at less often
    let rate = (REFERENCE_FRAMES / r.seconds.max(0.1)).clamp(2.0, 10.0);
    let scale = (ANALYSIS_WIDTH / f64::from(r.width.max(1))).min(1.0) as f32;
    let mut analyser = ReferenceAnalyser::new();
    let n = (r.seconds * rate).floor().max(1.0) as usize;
    for k in 0..=n {
        if stopped(prog) {
            return Err("Stopped: nothing was changed".into());
        }
        let t = (k as f64 / rate).min((r.seconds - 0.02).max(0.0));
        if let Some((rgba, w, h)) = frame_at(&r.src, t + r.offset, scale) {
            analyser.push(t, &rgba, w, h);
        }
    }
    if analyser.frames() < 2 {
        return Err("FilmCraft can't read the pictures of the reference video".into());
    }
    let profile = analyser.finish(r.width, r.height, r.seconds);
    *done += 5;
    prog.done.store(*done, Ordering::Relaxed);
    *lock(&prog.status) = "Looking for cuts inside the shots…".into();
    split_hidden_cuts(&mut ctx, work, prog)?;
    // where the subject is through each shot of the footage, and the footage's own colour
    *lock(&prog.status) = "Following the subject of each shot…".into();
    let mut looks = BTreeMap::new();
    let mut tracks: BTreeMap<String, Vec<(f64, (f64, f64))>> = BTreeMap::new();
    let mut stats = Vec::new();
    for (w, offset) in work {
        let Some(clip) = ctx.clips.iter().find(|c| c.id == format!("c{}", w.index + 1)) else { continue };
        let scale = (ANALYSIS_WIDTH / f64::from(w.width.max(1))).min(1.0) as f32;
        for sh in &clip.shots {
            if stopped(prog) {
                return Err("Stopped: nothing was changed".into());
            }
            let mut track = Vec::new();
            for share in [0.08, 0.36, 0.64, 0.92] {
                let t = sh.start + (sh.end - sh.start) * share;
                let Some((a, fw, fh)) = frame_at(&w.src, t + offset, scale) else { continue };
                let b = frame_at(&w.src, (t + 0.2).min(sh.end - 0.02) + offset, scale).filter(|(_, x, y)| *x == fw && *y == fh);
                let next = b.as_ref().map(|x| x.0.as_slice());
                track.push((t, plan::focus_point(&a, fw, fh, next)));
                stats.push(rf::frame_stats(t, &a, fw, fh));
                if share == 0.36 {
                    looks.insert(sh.id.clone(), plan::shot_look(&a, fw, fh, next));
                }
            }
            tracks.insert(sh.id.clone(), track);
        }
    }
    // each clip measured like the reference: its own fast moves (to line up with the reference's)
    // and which way is up
    *lock(&prog.status) = "Measuring the camera moves in your videos…".into();
    let mut footage = vec![rf::StyleProfile::default(); work.iter().map(|(w, _)| w.index + 1).max().unwrap_or(0)];
    for (w, offset) in work {
        let scale = (ANALYSIS_WIDTH / f64::from(w.width.max(1))).min(1.0) as f32;
        let mut a = ReferenceAnalyser::new();
        let n = (w.seconds * 10.0).floor().max(1.0) as usize;
        for k in 0..=n.min(REFERENCE_FRAMES as usize) {
            if stopped(prog) {
                return Err("Stopped: nothing was changed".into());
            }
            let t = (k as f64 / 10.0).min((w.seconds - 0.02).max(0.0));
            if let Some((rgba, fw, fh)) = frame_at(&w.src, t + offset, scale) {
                a.push(t, &rgba, fw, fh);
            }
        }
        footage[w.index] = a.finish(w.width, w.height, w.seconds);
    }
    *lock(&prog.status) = "Planning the video…".into();
    let input = MatchInput { ctx: &ctx, shots: &looks, tracks: &tracks, colour: Colour::of(&stats), footage: &footage };
    let req = MatchRequest { seconds: job.request.seconds, keep_sound: rj.sound == RefSound::Mine, reference_name: rj.name.clone() };
    let mut planned = rf::plan_match(&profile, &input, &req).ok_or("there is no usable footage: the clips need at least a quarter of a second of picture")?;
    if let Some(t) = &job.request.title {
        planned.texts.push(filmcraft_ai_edit::reels::TextCard { text: t.clone(), at: 0.0, seconds: planned.seconds().min(3.0) });
    }
    *done += 10;
    prog.done.store(*done, Ordering::Relaxed);
    Ok(PlannedReels { ctx, photos: Vec::new(), plans: vec![planned], music: vec![None], warnings, profile: Some(profile) })
}

/// Times of the cuts inside `start..end` of a clip, from frames 1/10 s apart: a frame much more
/// different from the one before than the others are.
fn cuts_inside(w: &Work, offset: f64, start: f64, end: f64) -> Vec<f64> {
    let scale = (ANALYSIS_WIDTH / f64::from(w.width.max(1))).min(1.0) as f32;
    let n = ((end - start) * 10.0).ceil().max(2.0) as usize;
    let mut prev: Option<Vec<u8>> = None;
    let mut diffs: Vec<(f64, f64)> = Vec::new();
    for k in 0..=n {
        let t = start + (end - start) * k as f64 / n as f64;
        let Some((rgba, _, _)) = frame_at(&w.src, t + offset, scale) else { continue };
        if let Some(p) = &prev
            && p.len() == rgba.len()
        {
            let d = p.iter().zip(&rgba).step_by(4).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / (rgba.len() / 4).max(1) as f64 / 255.0;
            diffs.push((t, d));
        }
        prev = Some(rgba);
    }
    let mut sorted: Vec<f64> = diffs.iter().map(|d| d.1).collect();
    sorted.sort_by(f64::total_cmp);
    let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    diffs.into_iter().filter(|(_, d)| *d > 0.1 && *d > 3.0 * median.max(0.01)).map(|(t, _)| t - 0.05).collect()
}

/// The shot analysis looks at a few frames a second and can miss a cut; a piece with a cut inside
/// would show two shots off the beat. Every shot is looked at again at ten frames a second and
/// split at the cuts found, so no piece crosses one.
fn split_hidden_cuts(ctx: &mut VideoContext, work: &[(Work, f64)], prog: &filmcraft_export::Progress) -> std::result::Result<(), String> {
    for (w, offset) in work {
        let Some(clip) = ctx.clips.iter_mut().find(|c| c.id == format!("c{}", w.index + 1)) else { continue };
        let mut shots = Vec::with_capacity(clip.shots.len());
        for sh in &clip.shots {
            if stopped(prog) {
                return Err("Stopped: nothing was changed".into());
            }
            let cuts: Vec<f64> = cuts_inside(w, *offset, sh.start, sh.end).into_iter().filter(|t| *t > sh.start + 0.2 && *t < sh.end - 0.2).collect();
            if cuts.is_empty() {
                shots.push(sh.clone());
                continue;
            }
            let mut a = sh.start;
            for (k, b) in cuts.iter().copied().chain(std::iter::once(sh.end)).enumerate() {
                let mut part = sh.clone();
                part.id = format!("{}{}", sh.id, (b'a' + k.min(25) as u8) as char);
                part.start = a;
                part.end = b;
                shots.push(part);
                a = b;
            }
        }
        clip.shots = shots;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Building (on the UI thread, from `poll`)

/// Build every planned video, report it, and render the ones asked for.
pub(super) fn finish(s: &mut Session, job: u64, req: &AutoRequest, planned: &PlannedReels) {
    let Some(rj) = req.reels.as_ref() else { return };
    let title = rj.title();
    let before = s.state.active_sequence;
    let built = s.edit_group(title, |s| {
        let mut out = Vec::new();
        for (k, p) in planned.plans.iter().enumerate() {
            match build_one(s, req, rj, planned, k) {
                Ok(v) => out.push(v),
                Err(e) => out.push(json!({"name": p.name, "error": e.to_string()})),
            }
        }
        if out.iter().all(|v| v.get("error").is_some()) {
            return Err(EngineError::Other(out.first().and_then(|v| v["error"].as_str()).unwrap_or("nothing could be built").to_string()));
        }
        Ok(out)
    });
    let mut videos = match built {
        Ok(v) => v,
        Err(e) => {
            s.error_toast(rj.command(), format!("{title}: {e}"));
            if let Some(j) = s.jobs.iter().find(|j| j.id == job) {
                *lock(&j.result) = Some(Err(e.to_string()));
            }
            s.state.active_sequence = before;
            return;
        }
    };
    let made = videos.iter().filter(|v| v.get("sequence").is_some()).count();
    if rj.export {
        let folder = export_folder(s, rj);
        match folder {
            Some(dir) => {
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    s.error_toast(rj.command(), format!("{title}: {}: {e}", dir.display()));
                } else {
                    for v in &mut videos {
                        let Some(seq) = v["sequence"].as_u64() else { continue };
                        let name = safe_file_name(v["name"].as_str().unwrap_or("video"));
                        let path = unique(&dir, &name);
                        s.state.active_sequence = Some(ItemId(seq));
                        // vertical videos are watched with the sound off as often as on: their captions go into the picture
                        let burn = v["captions"].as_bool().unwrap_or(false);
                        match s.execute(
                            "file.exportMedia",
                            json!({"path": path.to_string_lossy(), "format": "h264", "scale": rj.scale, "burnCaptions": burn, "wait": rj.wait}),
                        ) {
                            Ok(r) => v["export"] = json!({"path": path.to_string_lossy(), "job": r.get("job")}),
                            Err(e) => v["export"] = json!({"error": e.to_string()}),
                        }
                    }
                    s.toast(format!("The videos are being saved in {}", dir.display()));
                }
            }
            None => s.error_toast(rj.command(), format!("{title}: no folder to save the videos in")),
        }
    }
    if let Some(first) = videos.iter().find_map(|v| v["sequence"].as_u64()) {
        s.state.active_sequence = Some(ItemId(first));
        s.set_playhead(Tick::ZERO);
    }
    if rj.reference.is_some() {
        s.toast(format!("{title}: the matched video is in its own sequence"));
    } else {
        s.toast(format!("{title}: {made} video(s) made, each in its own sequence"));
    }
    let mut last = json!({
        "command": rj.command(),
        "videos": videos,
        "photos": planned.photos.len(),
        "clips": planned.ctx.clips.len(),
        "warnings": planned.warnings,
    });
    if let (Some(r), Some(profile)) = (&rj.reference, &planned.profile) {
        last["reference"] = json!({"item": r.item.0, "name": r.name, "link": r.link, "profile": profile, "summary": profile.describe()});
    }
    s.ai_last = Some(last);
}

fn export_folder(s: &Session, rj: &ReelJob) -> Option<PathBuf> {
    if let Some(f) = &rj.export_folder {
        return Some(PathBuf::from(crate::export_tools::expand_home(f)));
    }
    let name = if rj.reference.is_some() { "Matched Videos" } else { "Vertical Videos" };
    let beside = s.path.as_deref().and_then(|p| std::path::Path::new(p).parent()).map(|d| d.join(name));
    beside.or_else(|| crate::autosave::default_data_dir().map(|d| d.join(name)))
}

fn safe_file_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' { c } else { '_' }).collect();
    let n = n.trim().to_string();
    if n.is_empty() { "video".into() } else { n }
}

fn unique(dir: &std::path::Path, name: &str) -> PathBuf {
    let mut p = dir.join(format!("{name}.mp4"));
    let mut k = 2;
    while p.exists() {
        p = dir.join(format!("{name} ({k}).mp4"));
        k += 1;
    }
    p
}

/// One placed piece.
struct Placed {
    piece: usize,
    video: ClipId,
    audio: Vec<ClipId>,
    start: Tick,
    end: Tick,
    /// Display size of the source.
    size: (f64, f64),
}

fn snap(seconds: f64) -> Tick {
    Tick::from_seconds_f64((seconds * FPS).round() / FPS)
}

fn build_one(s: &mut Session, req: &AutoRequest, rj: &ReelJob, planned: &PlannedReels, k: usize) -> Result<Value> {
    let p = &planned.plans[k];
    let (fw, fh) = p.frame();
    s.execute("file.newSequence", json!({"name": p.name, "width": fw, "height": fh, "fps": FPS, "video": 3, "audio": 3}))?;
    let seq = s.state.active_sequence.ok_or(EngineError::NoSequence)?;
    let mut warnings: Vec<String> = Vec::new();
    let starts = p.starts();
    let total = p.seconds();
    let mut placed: Vec<Placed> = Vec::new();
    for (i, x) in p.pieces.iter().enumerate() {
        let at = snap(starts[i]);
        let next = snap(starts.get(i + 1).copied().unwrap_or(total));
        if next <= at {
            continue;
        }
        let r = match &x.source {
            Source::Video { clip, start, end } => {
                let Some(item) = req.items.get(*clip).copied() else { continue };
                let has_audio = x.sound && planned.ctx.clips.get(*clip).is_some_and(|c| c.has_audio);
                // a slowed or sped-up piece takes its source length; a normal one exactly its slot
                let dur = if (x.speed - 100.0).abs() > 0.5 { ticks((end - start) + 1.0 / FPS) } else { (next - at).0 };
                let mut q = json!({"item": item, "track": "V1", "time": at.0, "sourceIn": {"seconds": start}, "duration": dur});
                if has_audio {
                    q["audioTrack"] = json!("A1");
                } else {
                    q["audio"] = json!(false);
                }
                s.execute("timeline.place", q)
            }
            Source::Photo { photo } => {
                let Some(item) = rj.photos.get(*photo).copied() else { continue };
                s.execute("timeline.place", json!({"item": item, "track": "V1", "time": at.0, "duration": (next - at).0, "audio": false}))
            }
        };
        let r = match r {
            Ok(r) => r,
            Err(e) => {
                warnings.push(format!("piece {} was left out: {e}", i + 1));
                continue;
            }
        };
        let (v, a) = split_clips(s, &clip_ids(&r));
        let Some(vc) = v.first().copied() else { continue };
        if (x.speed - 100.0).abs() > 0.5 {
            let mut all = vec![vc];
            all.extend(a.iter().copied());
            // slow motion makes frames in between from the movement, so it plays smoothly
            let interpolation = if x.speed < 100.0 { "opticalFlow" } else { "frameSampling" };
            if let Err(e) =
                s.execute("clip.speedDuration", json!({"clips": all, "speed": x.speed, "ripple": false, "maintainPitch": true, "interpolation": interpolation}))
            {
                warnings.push(format!("piece {}: speed {:.0}% not applied: {e}", i + 1, x.speed));
            }
        }
        let size = match &x.source {
            Source::Video { clip, .. } => planned.ctx.clips.get(*clip).map(|c| (f64::from(c.width), f64::from(c.height))),
            Source::Photo { photo } => planned.photos.get(*photo).map(|ph| (f64::from(ph.width), f64::from(ph.height))),
        }
        .unwrap_or((f64::from(fw), f64::from(fh)));
        placed.push(Placed { piece: i, video: vc, audio: a, start: at, end: next, size });
    }
    if placed.is_empty() {
        return Err(EngineError::Other(warnings.first().cloned().unwrap_or_else(|| "no piece could be placed".into())));
    }
    // a sped-up piece that ended a frame early would leave black: the next piece starts where it ends
    let gaps = fill_gaps(s, &placed);
    if gaps > 0 {
        warnings.push(format!("{gaps} piece(s) were stretched by a frame to close a gap"));
    }
    frame_pieces(s, p, &placed, &mut warnings);
    let transitions = add_transitions(s, p, &placed);
    add_look(s, p, &placed, &mut warnings);
    let captions = p.captions && add_captions(s, &mut warnings);
    add_texts(s, p, &mut warnings);
    let mut music = add_music(s, p, planned.music.get(k).and_then(Option::as_ref), seq, total, &mut warnings);
    if let Some(r) = rj.reference.as_ref().filter(|r| r.sound == RefSound::Reference) {
        music = add_reference_sound(s, r, total, &mut warnings);
    }
    set_footage_level(s, p, &placed);
    s.state.selection.clear();
    s.state.active_sequence = Some(seq);
    let photos = p.pieces.iter().filter(|x| matches!(x.source, Source::Photo { .. })).count();
    Ok(json!({
        "sequence": seq.0,
        "name": p.name,
        "style": p.style,
        "seconds": total,
        "pieces": placed.len(),
        "photos": photos,
        "transitions": transitions,
        "captions": captions,
        "music": music,
        "texts": p.texts.iter().map(|t| t.text.clone()).collect::<Vec<_>>(),
        "notes": p.notes,
        "warnings": warnings,
        "plan": p.pieces,
    }))
}

/// Pull a piece's start back to the end of the one before it when a speed change left a gap.
fn fill_gaps(s: &mut Session, placed: &[Placed]) -> usize {
    let mut n = 0;
    for w in placed.windows(2) {
        let end = s.active_sequence().and_then(|q| q.find_item(w[0].video)).map(|(_, it)| it.end());
        let Some(end) = end else { continue };
        if end < w[1].start {
            let gap = w[1].start - end;
            if s.execute("timeline.trim", json!({"clip": w[0].video.0, "edge": "out", "delta": gap.0})).is_ok() {
                n += 1;
            }
        }
    }
    n
}

/// Motion: scale and position that keep the subject in the 9:16 frame, animated from the piece's
/// first framing to its last.
fn frame_pieces(s: &mut Session, p: &ReelPlan, placed: &[Placed], warnings: &mut Vec<String>) {
    let (fw, fh) = p.frame();
    let (fw, fh) = (f64::from(fw), f64::from(fh));
    for pl in placed {
        let x = &p.pieces[pl.piece];
        let (sw, sh) = pl.size;
        let fit_to_frame = s.active_sequence().and_then(|q| q.find_item(pl.video)).is_some_and(|(_, it)| it.scale_to_frame);
        // Scale to Frame Size already fits the source in the frame; Motion's scale goes on top
        let base = if fit_to_frame { (fw / sw).min(fh / sh) * 100.0 } else { 100.0 };
        let rolls = x.roll != (0.0, 0.0);
        let set = |s: &mut Session, f: Framing, roll: f64, at: Option<Tick>| -> std::result::Result<(), String> {
            let (scale, (px, py)) = plan::motion_for_rolled(f, roll, sw, sh, fw, fh);
            let mut params = vec![("scale", json!(scale / base * 100.0)), ("position", json!([px, py]))];
            if rolls {
                params.push(("rotation", json!(roll)));
            }
            for (param, value) in params {
                let mut q = json!({"clip": pl.video.0, "effect": "motion", "param": param, "value": value});
                if let Some(t) = at {
                    q["keyframe"] = json!(true);
                    q["time"] = json!(t.0);
                    q["interp"] = json!("linear");
                }
                s.execute("effects.setParam", q).map_err(|e| e.to_string())?;
            }
            Ok(())
        };
        let end = s.active_sequence().and_then(|q| q.find_item(pl.video)).map(|(_, it)| it.end()).unwrap_or(pl.end);
        let r = if x.from == x.to && x.roll.0 == x.roll.1 {
            set(s, x.from, x.roll.0, None)
        } else {
            set(s, x.from, x.roll.0, Some(pl.start)).and_then(|()| set(s, x.to, x.roll.1, Some(end - Tick::from_seconds_f64(1.0 / FPS))))
        };
        if let Err(e) = r {
            warnings.push(format!("piece {}: framing not set: {e}", pl.piece + 1));
        }
    }
}

fn add_transitions(s: &mut Session, p: &ReelPlan, placed: &[Placed]) -> usize {
    let frames = p.transition_frames.clamp(2, 30);
    let mut n = 0;
    for pl in placed.iter().skip(1) {
        let Some(t) = p.pieces[pl.piece].transition.as_deref().filter(|t| *t != "cut") else { continue };
        let ok = ["center", "start"].iter().any(|align| {
            s.execute("sequence.applyVideoTransition", json!({"clip": pl.video.0, "effect": t, "frames": frames, "edge": "in", "align": align})).is_ok()
        });
        if ok {
            n += 1;
        }
    }
    n
}

fn add_look(s: &mut Session, p: &ReelPlan, placed: &[Placed], warnings: &mut Vec<String>) {
    let grade = p.look != "None" || (p.saturation - 100.0).abs() > 1.0 || p.contrast.abs() > 1.0 || p.vignette > 0.01 || p.grade.is_some();
    if !grade {
        return;
    }
    let clips: Vec<u64> = placed.iter().map(|x| x.video.0).collect();
    if let Err(e) = s.execute("effects.apply", json!({"clips": clips, "effect": "lumetri"})) {
        warnings.push(format!("the colour look was not applied: {e}"));
        return;
    }
    let mut params: Vec<(&str, Value)> = Vec::new();
    if p.look != "None" {
        params.push(("look", json!(p.look)));
        params.push(("look_intensity", json!(p.look_intensity.clamp(0.0, 200.0))));
    }
    params.push(("saturation", json!(p.saturation.clamp(0.0, 200.0))));
    params.push(("contrast", json!(p.contrast.clamp(-100.0, 100.0))));
    if p.vignette > 0.01 {
        params.push(("vignette_amount", json!(-(p.vignette.clamp(0.0, 1.0) * 2.5))));
    }
    if let Some(g) = &p.grade {
        params.push(("exposure", json!(g.exposure.clamp(-3.0, 3.0))));
        params.push(("temperature", json!(g.temperature.clamp(-100.0, 100.0))));
        params.push(("tint", json!(g.tint.clamp(-100.0, 100.0))));
    }
    for c in &clips {
        for (param, value) in &params {
            if let Err(e) = s.execute("effects.setParam", json!({"clip": c, "effect": "lumetri", "param": param, "value": value})) {
                warnings.push(format!("colour: {param} not set: {e}"));
                return;
            }
        }
    }
}

fn add_captions(s: &mut Session, warnings: &mut Vec<String>) -> bool {
    if crate::transcript::sequence_words(s).is_empty() {
        warnings.push("No captions: the clips have no transcript".into());
        return false;
    }
    match s.execute("transcript.createCaptions", json!({"maxChars": 16, "lines": 1, "maxSeconds": 2.5})) {
        Ok(_) => {
            // big, bold, outlined words above where the apps put their buttons and the description
            let style = json!({"track": "C1", "fontStyle": "Bold", "size": 52.0, "background": false, "outline": 5.0, "outlineColor": "#000000", "anchor": "bottom", "margin": 0.27});
            if let Err(e) = s.execute("captions.setStyle", style) {
                warnings.push(format!("caption style not set: {e}"));
            }
            true
        }
        Err(e) => {
            warnings.push(format!("captions were not made: {e}"));
            false
        }
    }
}

/// Text over the opening: bold, outlined, high in the frame, clear of where apps put their buttons.
fn add_texts(s: &mut Session, p: &ReelPlan, warnings: &mut Vec<String>) {
    let (fw, fh) = p.frame();
    let (fw, fh) = (f64::from(fw), f64::from(fh));
    let unit = fw.min(fh);
    for t in &p.texts {
        let pos = [fw / 2.0, fh * 0.24];
        let at = snap(t.at);
        match s.execute("graphics.newText", json!({"text": t.text, "time": at.0, "seconds": t.seconds, "size": (unit * 0.08).round(), "position": pos})) {
            Ok(v) => {
                let props = json!({"font_style": "Bold", "align": "center", "fill_color": "#ffffff", "stroke": true, "stroke_width": (unit * 0.009).round().max(3.0), "shadow": true, "position": pos});
                let _ = s.execute("graphics.set", json!({"clip": v["clip"], "props": props, "time": at.0}));
            }
            Err(e) => warnings.push(format!("text not added: {e}")),
        }
    }
}

/// The video's music on A2, from where its beat grid starts, as long as the video.
fn add_music(s: &mut Session, p: &ReelPlan, path: Option<&PathBuf>, seq: ItemId, total: f64, warnings: &mut Vec<String>) -> Value {
    let (Some(m), Some(path)) = (&p.music, path) else { return Value::Null };
    let item = match s.execute("file.import", json!({"paths": [path.to_string_lossy()]})) {
        Ok(v) => v["items"].as_array().and_then(|a| a.first()).and_then(Value::as_u64),
        Err(e) => {
            warnings.push(format!("music: {e}"));
            None
        }
    };
    s.state.active_sequence = Some(seq);
    let Some(item) = item else { return Value::Null };
    let span = snap(total);
    let r = s.execute("timeline.place", json!({"item": item, "track": "A2", "time": 0, "sourceIn": {"seconds": m.offset}, "duration": span.0}));
    match r {
        Ok(v) => {
            let clips = clip_ids(&v);
            let _ = s.execute("clip.audioGain", json!({"clips": clips, "mode": "set", "db": m.db.clamp(-40.0, 0.0)}));
            let _ = s.execute("essentialSound.setType", json!({"clips": clips, "type": "music"}));
            json!({"mood": m.mood, "bpm": m.bpm, "source": "generated by FilmCraft (original, free to use)", "file": path.file_name().map(|n| n.to_string_lossy().into_owned())})
        }
        Err(e) => {
            warnings.push(format!("music not placed: {e}"));
            Value::Null
        }
    }
}

/// The reference's own sound under the whole matched video, on A2.
fn add_reference_sound(s: &mut Session, r: &RefJob, total: f64, warnings: &mut Vec<String>) -> Value {
    if !s.project.source_streams(r.item).1 {
        warnings.push("the reference video has no sound to use".into());
        return Value::Null;
    }
    match s.execute("timeline.place", json!({"item": r.item.0, "track": "A2", "time": 0, "duration": snap(total).0})) {
        Ok(v) => {
            let _ = s.execute("essentialSound.setType", json!({"clips": clip_ids(&v), "type": "music"}));
            json!({"source": "the reference video's sound", "name": r.name})
        }
        Err(e) => {
            warnings.push(format!("the reference's sound was not placed: {e}"));
            Value::Null
        }
    }
}

/// The footage's own sound at the plan's level (speech stays as it is).
fn set_footage_level(s: &mut Session, p: &ReelPlan, placed: &[Placed]) {
    let clips: Vec<u64> = placed.iter().flat_map(|x| x.audio.iter().map(|c| c.0)).collect();
    if clips.is_empty() {
        return;
    }
    if p.captions {
        let _ = s.execute("essentialSound.setType", json!({"clips": clips, "type": "dialogue"}));
    }
    if p.footage_db.abs() > 0.5 {
        let _ = s.execute("clip.audioGain", json!({"clips": clips, "mode": "set", "db": p.footage_db.clamp(-60.0, 12.0)}));
    }
}
