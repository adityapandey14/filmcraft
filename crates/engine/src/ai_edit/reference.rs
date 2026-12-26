//! Sequence ▸ AI Auto Edit ▸ Match a Reference Video (`ai.matchReference`): edit the user's
//! footage the way a reference video is edited.
//!
//! The reference is a file, a video already in the project, or a link: a link straight to a video
//! file is downloaded; a page on a video site goes through the free yt-dlp tool when it is
//! installed. Nothing is signed in to, so a video a site shows only to signed-in viewers has to be
//! saved by the user and chosen as a file. The job measures the reference's editing
//! ([`filmcraft_ai_edit::reference`]: frame, shot lengths, joins, camera moves, colour), plans the
//! footage with it and builds the result in a new sequence the reference's shape, as one undo step.

use std::path::PathBuf;

use filmcraft_ai_edit::reels::ReelRequest;
use filmcraft_media::MediaKind;
use filmcraft_project::{ItemId, ItemKind};
use serde_json::{Value, json};

use super::reels::{ReelJob, RefJob, RefSound};
use super::{AutoRequest, launch, load_settings, provider_config};
use crate::commands::{CommandSpec, always, bad, bool_p, str_p};
use crate::{EngineError, Result, Session};

pub const CMD: &str = "ai.matchReference";
/// The command's name in messages and the undo list.
pub const TITLE: &str = "Match a Reference Video";
/// Most of the user's videos one match takes.
const MAX_VIDEOS: usize = 50;

pub(super) fn command() -> CommandSpec {
    CommandSpec {
        id: CMD,
        label: "Match a Reference Video…",
        menu: &["Sequence", "AI Auto Edit"],
        shortcut: None,
        params: r#"{"reference":path? (the video whose editing to copy),"url":str? (instead of `reference`: a link to it, either a video file or a page on a video site; pages need the free yt-dlp tool, and videos that need signing in can't be fetched: save them and pass the file),"referenceItem":itemId? (instead: a video already in the project),"paths":[path]? (your videos to edit: imported first),"items":[itemId]? (your videos already in the project; default: the selected project items, else every video in the project but the reference),"seconds":f64? (length; default the reference's, at most the footage's),"sound":"mine|reference|none"="mine" (your clips' own sound, the reference's sound under the whole video, or none),"title":str? (text over the opening),"transcribe":bool=false,"export":bool=false (also render an MP4),"exportFolder":path? (default: Matched Videos beside the project, else in FilmCraft's data folder),"scale":f64=1 (render size, 0.25 to 1),"wait":bool=false}"#,
        enabled: always,
        run: match_reference,
        journal: true,
        named: crate::commands::NamedKeys::NONE,
    }
}

fn is_video(s: &Session, i: ItemId) -> bool {
    s.project.resolve_media(i).is_some_and(|(_, m, _)| m.info.video.is_some() && matches!(m.info.kind, MediaKind::Movie | MediaKind::ImageSequence))
}

/// Import files and return their items, leaving the active sequence as it was.
fn import(s: &mut Session, paths: &[String]) -> Result<Vec<ItemId>> {
    let seq = s.state.active_sequence;
    let r = s.execute("file.import", json!({"paths": paths}))?;
    s.state.active_sequence = seq;
    Ok(r["items"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(ItemId).collect())
}

#[cfg(not(test))]
fn download_dir() -> Option<PathBuf> {
    crate::autosave::default_data_dir().map(|d| d.join("Reference Videos"))
}

/// Tests download to a scratch folder, never to the user's data directory.
#[cfg(test)]
fn download_dir() -> Option<PathBuf> {
    Some(std::env::temp_dir().join(format!("filmcraft-reference-test-{}", std::process::id())))
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch(url: &str) -> Result<PathBuf> {
    let dir = download_dir().ok_or_else(|| EngineError::Other("there is no data folder to save the reference video in".into()))?;
    filmcraft_ai_edit::native::fetch_video(url, &dir).map_err(EngineError::Other)
}

#[cfg(target_arch = "wasm32")]
fn fetch(_: &str) -> Result<PathBuf> {
    Err(EngineError::Other("the browser version can't fetch links: save the video and choose the file".into()))
}

fn match_reference(s: &mut Session, p: &Value) -> Result<Value> {
    if s.ai_jobs.iter().any(|j| s.jobs.iter().any(|x| x.id == j.job)) {
        return Err(EngineError::Other("an AI Auto Edit is already running; wait for it or stop it in the jobs list".into()));
    }
    // the reference
    let path = str_p(p, "reference").map(str::trim).filter(|x| !x.is_empty());
    let url = str_p(p, "url").map(str::trim).filter(|x| !x.is_empty());
    let given = p.get("referenceItem").and_then(Value::as_u64).map(ItemId);
    if [path.is_some(), url.is_some(), given.is_some()].iter().filter(|x| **x).count() != 1 {
        return Err(bad(CMD, "give the reference once: `reference` (a file), `url` (a link) or `referenceItem`"));
    }
    let (item, link) = if let Some(i) = given {
        (i, None)
    } else {
        let (file, link) = match (path, url) {
            (Some(f), _) => (crate::export_tools::expand_home(f), None),
            (None, Some(u)) => (fetch(u)?.to_string_lossy().into_owned(), Some(u.to_string())),
            (None, None) => return Err(bad(CMD, "give the reference")),
        };
        let items = import(s, std::slice::from_ref(&file))?;
        (*items.first().ok_or_else(|| EngineError::Other(format!("{file} could not be imported")))?, link)
    };
    if !is_video(s, item) {
        return Err(bad(CMD, "the reference is not a video"));
    }
    let name = s.project.item(item).map(|it| it.name.clone()).unwrap_or_default();
    let name = std::path::Path::new(&name).file_stem().map_or(name.clone(), |n| n.to_string_lossy().into_owned());
    // the footage
    let mut items: Vec<ItemId> = Vec::new();
    if let Some(paths) = p.get("paths") {
        let list: Vec<String> = paths
            .as_array()
            .ok_or_else(|| bad(CMD, "`paths` is a list of files"))?
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .map(crate::export_tools::expand_home)
            .collect();
        if !list.is_empty() {
            items.extend(import(s, &list)?);
        }
    }
    if let Some(list) = p.get("items") {
        for v in list.as_array().ok_or_else(|| bad(CMD, "`items` is a list of item ids"))? {
            items.push(ItemId(v.as_u64().ok_or_else(|| bad(CMD, "`items` is a list of item ids"))?));
        }
    }
    if items.is_empty() {
        items = s.state.project_selection.iter().copied().filter(|i| is_video(s, *i)).collect();
    }
    if items.is_empty() {
        let mut all: Vec<(u64, ItemId)> =
            s.project.items.values().filter(|it| matches!(it.kind, ItemKind::Media(_)) && is_video(s, it.id)).map(|it| (it.created, it.id)).collect();
        all.sort();
        items = all.into_iter().map(|x| x.1).collect();
    }
    let mut seen = std::collections::BTreeSet::new();
    items.retain(|i| *i != item && seen.insert(*i));
    if let Some(bad_item) = items.iter().find(|i| !is_video(s, **i)) {
        return Err(bad(CMD, format!("item {} is not a video", bad_item.0)));
    }
    if items.is_empty() {
        return Err(EngineError::Other("there are no videos of yours to edit: add some besides the reference".into()));
    }
    if items.len() > MAX_VIDEOS {
        return Err(bad(CMD, format!("one match takes at most {MAX_VIDEOS} videos; choose fewer")));
    }
    let seconds = p.get("seconds").and_then(Value::as_f64);
    if let Some(x) = seconds
        && !(1.0..=600.0).contains(&x)
    {
        return Err(bad(CMD, "`seconds` is 1 to 600"));
    }
    let sound = match str_p(p, "sound").unwrap_or("mine") {
        "mine" => RefSound::Mine,
        "reference" => RefSound::Reference,
        "none" => RefSound::None,
        other => return Err(bad(CMD, format!("`sound` is mine, reference or none, not `{other}`"))),
    };
    let title = str_p(p, "title").map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
    let wait = bool_p(p, "wait").unwrap_or(false) || cfg!(target_arch = "wasm32");
    let set = load_settings();
    let provider = filmcraft_ai_edit::providers::find("builtin").ok_or_else(|| EngineError::Other("the built-in planner is missing".into()))?;
    let config = provider_config(&provider, &set, None);
    let req = AutoRequest {
        items,
        style: "auto".into(),
        provider,
        config,
        notes: None,
        title: title.clone(),
        aspect: None,
        music: false,
        stickers: false,
        captions: Some(false),
        variation: 0,
        music_folder: None,
        sticker_folder: None,
        notes_out: Vec::new(),
        video_type: None,
        upload_kit: false,
        kit_folder: None,
        thumbnails: 0,
        reels: Some(ReelJob {
            photos: Vec::new(),
            request: ReelRequest { count: 1, styles: Vec::new(), seconds, title, music: false, variation: 0 },
            export: bool_p(p, "export").unwrap_or(false),
            export_folder: str_p(p, "exportFolder").map(str::trim).filter(|f| !f.is_empty()).map(str::to_string),
            scale: p.get("scale").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.25, 1.0),
            wait,
            reference: Some(RefJob { item, name, sound, link }),
        }),
    };
    launch(s, req, bool_p(p, "transcribe").unwrap_or(false), wait, TITLE)
}
