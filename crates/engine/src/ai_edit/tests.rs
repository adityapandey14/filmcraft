//! AI Auto Edit end to end with the built-in planner on generated footage (no network, no model).

use filmcraft_media::DemoScene;
use serde_json::{Value, json};

use crate::Session;
use crate::media_test_util::{make_movie, make_movie_with_black, session_with, tmp_dir};

fn two_clips(name: &str) -> (Session, Vec<u64>) {
    let dir = tmp_dir(name);
    let a = dir.join("a.mov");
    let b = dir.join("b.mov");
    make_movie(&a, DemoScene::OceanSunset, 160, 90, 96);
    make_movie(&b, DemoScene::CityNight, 160, 90, 96);
    let (s, items, _) = session_with(&[&a, &b]);
    (s, items.iter().map(|i| i.0).collect())
}

fn auto_edit(s: &mut Session, params: Value) -> Value {
    s.execute("ai.autoEdit", params).unwrap()
}

#[test]
fn auto_edit_builds_a_new_sequence_in_the_chosen_frame() {
    let (mut s, items) = two_clips("ai-edit-frame");
    let before = s.project.sequences().count();
    let r = auto_edit(&mut s, json!({"items": items, "style": "reels", "provider": "builtin", "transcribe": false, "wait": true}));
    assert!(s.project.sequences().count() > before, "{r}");
    let (w, h) = (r["width"].as_u64().unwrap(), r["height"].as_u64().unwrap());
    assert!(h > w, "reels should be vertical: {r}");
    assert!(r["pieces"].as_u64().unwrap() > 0, "{r}");
    let seq = s.active_sequence().unwrap();
    assert!(!seq.video_tracks[0].items.is_empty(), "{r}");
}

#[test]
fn music_goes_under_the_edit_only_when_asked() {
    let (mut s, items) = two_clips("ai-edit-music");
    let with = auto_edit(&mut s, json!({"items": items, "style": "travel", "provider": "builtin", "transcribe": false, "wait": true}));
    let music_tracks = |s: &Session| s.active_sequence().unwrap().audio_tracks.iter().skip(1).map(|t| t.items.len()).sum::<usize>();
    assert!(!with["music"].as_array().unwrap().is_empty(), "{with}");
    assert!(music_tracks(&s) > 0, "{with}");
    let without = auto_edit(&mut s, json!({"items": items, "style": "travel", "provider": "builtin", "transcribe": false, "music": false, "wait": true}));
    assert!(without["music"].as_array().unwrap().is_empty(), "{without}");
    assert_eq!(music_tracks(&s), 0, "{without}");
}

#[test]
fn a_bad_style_is_refused_without_touching_the_project() {
    let (mut s, items) = two_clips("ai-edit-bad");
    let before = s.project.sequences().count();
    assert!(s.execute("ai.autoEdit", json!({"items": items, "style": "no-such-style", "wait": true})).is_err());
    assert_eq!(s.project.sequences().count(), before);
}

#[test]
fn a_video_type_sets_the_frame_and_saves_an_upload_kit() {
    let (mut s, items) = two_clips("ai-edit-kit");
    let folder = tmp_dir("ai-edit-kit-out");
    let r = auto_edit(
        &mut s,
        json!({"items": items, "videoType": "travel vlog", "provider": "builtin", "transcribe": false, "title": "Goa trip", "kitFolder": folder.to_string_lossy(), "wait": true}),
    );
    let (w, h) = (r["width"].as_u64().unwrap(), r["height"].as_u64().unwrap());
    assert!(w > h, "a travel vlog is wide: {r}");
    let kit = &r["uploadKit"];
    let files: Vec<&str> = kit["files"].as_array().unwrap_or_else(|| panic!("no kit files: {r}")).iter().filter_map(Value::as_str).collect();
    for f in ["titles.txt", "description.txt", "tags.txt", "upload-guide.md", "kit.json"] {
        assert!(files.contains(&f) && folder.join(f).is_file(), "{f} missing: {kit}");
    }
    assert!(files.iter().any(|f| f.starts_with("thumbnail-")), "{kit}");
    let titles = std::fs::read_to_string(folder.join("titles.txt")).unwrap();
    assert!(titles.contains("Goa trip"), "{titles}");

    // the kit is written again for another type, with that type's drafts
    let again = s.execute("ai.uploadKit", json!({"videoType": "short"})).unwrap();
    assert_eq!(again["videoType"], "short");
    assert!(again["metadata"]["hashtags"].as_array().unwrap().iter().any(|h| h == "#Shorts"), "{again}");
}

#[test]
fn an_unknown_video_type_is_refused_and_the_kit_needs_an_edit_first() {
    let (mut s, items) = two_clips("ai-edit-kit-bad");
    assert!(s.execute("ai.uploadKit", json!({})).is_err());
    let before = s.project.sequences().count();
    assert!(s.execute("ai.autoEdit", json!({"items": items, "videoType": "no-such-type", "wait": true})).is_err());
    assert_eq!(s.project.sequences().count(), before);
}

#[test]
fn black_stretches_inside_a_clip_are_left_out_of_the_edit() {
    let dir = tmp_dir("ai-edit-black");
    let a = dir.join("takes.mov");
    // two takes with a second of black between them (frames 48 to 72 at 24 fps)
    make_movie_with_black(&a, DemoScene::OceanSunset, 160, 90, &[(0, 48), (72, 48)]);
    let (mut s, items, _) = session_with(&[&a]);
    let items: Vec<u64> = items.iter().map(|i| i.0).collect();
    let r = auto_edit(&mut s, json!({"items": items, "style": "documentary", "provider": "builtin", "transcribe": false, "music": false, "wait": true}));
    let edit = r["edit"].as_array().unwrap_or_else(|| panic!("no edit: {r}"));
    assert!(!edit.is_empty(), "{r}");
    for e in edit {
        let (from, to) = (e["in"].as_f64().unwrap(), e["out"].as_f64().unwrap());
        // nothing of the black second plays (a frame of slack at each edge)
        assert!(to <= 2.0 + 0.05 || from >= 3.0 - 0.05, "{e}");
    }
}

/// Two short clips and three photos, imported into a fresh session.
fn clips_and_photos(name: &str) -> (Session, Vec<u64>) {
    let dir = tmp_dir(name);
    let a = dir.join("a.mov");
    let b = dir.join("b.mov");
    make_movie(&a, DemoScene::OceanSunset, 160, 90, 96);
    make_movie(&b, DemoScene::CityNight, 160, 90, 96);
    let mut paths = vec![a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned()];
    for k in 0..3u32 {
        let p = dir.join(format!("photo{k}.png"));
        image::RgbImage::from_fn(300, 200, |x, y| image::Rgb([(x * 3 + k * 60) as u8, (y * 4) as u8, ((x + y) / 2) as u8])).save(&p).unwrap();
        paths.push(p.to_string_lossy().into_owned());
    }
    let mut s = Session::default();
    let r = s.execute("file.import", json!({"paths": paths})).unwrap();
    let items: Vec<u64> = r["items"].as_array().unwrap().iter().filter_map(Value::as_u64).collect();
    assert_eq!(items.len(), 5, "{r}");
    (s, items)
}

#[test]
fn vertical_videos_are_built_each_in_its_own_sequence_and_undone_in_one_step() {
    let (mut s, items) = clips_and_photos("ai-reels");
    let before = s.project.sequences().count();
    let r = s
        .execute(
            "ai.generateReels",
            json!({"items": items, "count": 3, "styles": ["beat_montage", "photo_story", "cinematic"], "transcribe": false, "wait": true}),
        )
        .unwrap();
    let videos = r["videos"].as_array().unwrap_or_else(|| panic!("{r}"));
    assert_eq!(videos.len(), 3, "{r}");
    assert_eq!(s.project.sequences().count(), before + 3, "{r}");
    for v in videos {
        let seq = s.project.sequence(filmcraft_project::ItemId(v["sequence"].as_u64().unwrap())).unwrap();
        assert!(seq.settings.height > seq.settings.width, "{v}");
        assert!(!seq.video_tracks[0].items.is_empty(), "{v}");
        assert!(seq.audio_tracks.iter().skip(1).any(|t| !t.items.is_empty()), "no music: {v}");
    }
    // the photos move: their Motion is animated
    let story = videos.iter().find(|v| v["style"] == "photo_story").unwrap();
    let seq = s.project.sequence(filmcraft_project::ItemId(story["sequence"].as_u64().unwrap())).unwrap();
    let animated = seq.video_tracks[0].items.iter().filter(|it| it.effect("motion").is_some_and(|m| m.params.values().any(|p| p.keyframes.len() >= 2))).count();
    assert!(animated >= 3, "{animated} animated photos: {story}");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(s.project.sequences().count(), before, "one undo takes all of them away");
}

#[test]
fn vertical_videos_refuse_a_bad_count_or_style_without_touching_the_project() {
    let (mut s, items) = clips_and_photos("ai-reels-bad");
    let before = s.project.sequences().count();
    assert!(s.execute("ai.generateReels", json!({"items": items, "count": 0, "wait": true})).is_err());
    assert!(s.execute("ai.generateReels", json!({"items": items, "styles": ["no-such-style"], "wait": true})).is_err());
    assert_eq!(s.project.sequences().count(), before);
}

#[test]
fn match_reference_edits_the_footage_in_the_references_shape_and_shots() {
    let dir = tmp_dir("ai-match-reference");
    let (a, b, reference) = (dir.join("a.mov"), dir.join("b.mov"), dir.join("reference.mov"));
    make_movie(&a, DemoScene::OceanSunset, 160, 90, 96);
    make_movie(&b, DemoScene::CityNight, 160, 90, 96);
    // a vertical reference: a second of one picture, black, then another second
    make_movie_with_black(&reference, DemoScene::Aurora, 90, 160, &[(0, 24), (36, 24)]);
    let (mut s, items, _) = session_with(&[&a, &b]);
    let items: Vec<u64> = items.iter().map(|i| i.0).collect();
    let r = s
        .execute("ai.matchReference", json!({"reference": reference.to_string_lossy(), "items": items, "transcribe": false, "wait": true}))
        .unwrap_or_else(|e| panic!("{e}"));
    let shots = r["reference"]["profile"]["shots"].as_array().map_or(0, Vec::len);
    assert!(shots >= 2, "the cut to black and back is found: {r}");
    let video = &r["videos"][0];
    assert_eq!(video["pieces"].as_u64(), Some(shots as u64), "one piece per reference shot: {r}");
    let seq = s.active_sequence().unwrap();
    assert!(seq.settings.height > seq.settings.width, "wide footage in the vertical reference's shape: {r}");
    // the reference itself is not cut into the video
    let reference_item = r["reference"]["item"].as_u64().unwrap();
    assert!(seq.video_tracks.iter().flat_map(|t| t.items.iter()).all(|c| c.item.0 != reference_item), "{r}");
}

#[test]
fn match_reference_wants_exactly_one_reference() {
    let (mut s, items) = two_clips("ai-match-reference-bad");
    let before = s.project.sequences().count();
    assert!(s.execute("ai.matchReference", json!({"items": items, "wait": true})).is_err());
    assert!(s.execute("ai.matchReference", json!({"items": items, "referenceItem": items[0], "url": "https://example.com/a.mp4", "wait": true})).is_err());
    assert_eq!(s.project.sequences().count(), before);
}
