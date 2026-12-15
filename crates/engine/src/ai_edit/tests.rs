//! AI Auto Edit end to end with the built-in planner on generated footage (no network, no model).

use filmcraft_media::DemoScene;
use serde_json::{Value, json};

use crate::Session;
use crate::media_test_util::{make_movie, session_with, tmp_dir};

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
