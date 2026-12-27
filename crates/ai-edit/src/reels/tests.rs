use super::*;
use crate::context::ClipContext;

/// `clips` clips of `shots` shots each, 3 s per shot, with motion rising along the batch.
fn footage(clips: usize, shots: usize) -> VideoContext {
    let mut ctx = VideoContext::default();
    for c in 0..clips {
        let shots: Vec<Shot> = (0..shots)
            .map(|k| Shot {
                id: format!("c{}s{}", c + 1, k + 1),
                clip: c,
                start: k as f64 * 3.0,
                end: k as f64 * 3.0 + 3.0,
                motion: ((c * 7 + k * 3) % 10) as f64 / 10.0,
                brightness: 0.5,
                colorfulness: ((c + k) % 5) as f64 / 5.0,
                ..Default::default()
            })
            .collect();
        ctx.clips.push(ClipContext {
            id: format!("c{}", c + 1),
            name: format!("clip {c}"),
            seconds: shots.len() as f64 * 3.0,
            width: 1920,
            height: 1080,
            fps: 30.0,
            shots,
            ..Default::default()
        });
    }
    ctx
}

fn photos(n: usize) -> Vec<Photo> {
    (0..n)
        .map(|k| Photo {
            name: format!("p{k}"),
            width: 3000,
            height: 2000,
            brightness: 0.5,
            colorfulness: 0.2 + 0.05 * k as f64,
            sharpness: 0.8,
            focus: (0.4, 0.5),
        })
        .collect()
}

fn request(count: usize, styles: &[&str]) -> ReelRequest {
    ReelRequest { count, styles: styles.iter().map(|s| (*s).to_string()).collect(), music: true, ..Default::default() }
}

#[test]
fn music_led_reels_cut_on_the_beat_of_their_music() {
    let ctx = footage(4, 6);
    let ph = photos(5);
    let focus = BTreeMap::new();
    let input = ReelInput { ctx: &ctx, photos: &ph, shots: &focus };
    let plans = plan_reels(&request(5, &["beat_montage", "fast_cuts", "highlights", "cinematic", "photo_story"]), &input);
    assert_eq!(plans.len(), 5);
    for p in &plans {
        let beat = 60.0 / p.music.as_ref().map(|m| m.bpm).unwrap_or(120.0);
        for t in p.starts().iter().chain(std::iter::once(&p.seconds())) {
            let beats = t / beat;
            assert!((beats - beats.round()).abs() < 1e-6, "{}: a cut at {t:.3} s is off the beat", p.name);
        }
        let bars = p.seconds() / (4.0 * beat);
        assert!((bars - bars.round()).abs() < 1e-6, "{} ends mid-bar", p.name);
    }
}

#[test]
fn pieces_stay_inside_their_shot() {
    let ctx = footage(3, 5);
    let ph = photos(2);
    let focus = BTreeMap::new();
    let input = ReelInput { ctx: &ctx, photos: &ph, shots: &focus };
    for p in plan_reels(&request(6, &[]), &input) {
        for x in &p.pieces {
            if let Source::Video { clip, start, end } = x.source {
                let inside = ctx.clips[clip].shots.iter().any(|s| start >= s.start - 1e-9 && end <= s.end + 1e-9);
                assert!(inside, "{}: {start:.2}..{end:.2} of clip {clip} crosses a cut", p.name);
                assert!((end - start - x.source_seconds()).abs() < 1e-6, "{}: source length and speed disagree", p.name);
            }
        }
    }
}

#[test]
fn a_second_reel_of_a_style_picks_other_moments() {
    let ctx = footage(4, 8);
    let focus = BTreeMap::new();
    let input = ReelInput { ctx: &ctx, photos: &[], shots: &focus };
    let plans = plan_reels(&request(2, &["beat_montage"]), &input);
    assert_eq!(plans.len(), 2);
    assert_ne!(plans[0].name, plans[1].name);
    let shots = |p: &ReelPlan| -> Vec<(usize, i64)> {
        p.pieces
            .iter()
            .filter_map(|x| match x.source {
                Source::Video { clip, start, .. } => Some((clip, (start / 3.0).floor() as i64)),
                Source::Photo { .. } => None,
            })
            .collect()
    };
    let (a, b) = (shots(&plans[0]), shots(&plans[1]));
    let shared = b.iter().filter(|s| a.contains(s)).count();
    assert!(shared * 2 < b.len(), "the second montage repeats {shared} of {} shots", b.len());
}

#[test]
fn a_photo_story_shows_every_photo_and_opens_on_the_best() {
    let ctx = footage(1, 2);
    let ph = photos(6);
    let focus = BTreeMap::new();
    let input = ReelInput { ctx: &ctx, photos: &ph, shots: &focus };
    let plans = plan_reels(&request(1, &["photo_story"]), &input);
    let p = &plans[0];
    let shown: Vec<usize> = p.pieces.iter().filter_map(|x| if let Source::Photo { photo } = x.source { Some(photo) } else { None }).collect();
    for k in 0..ph.len() {
        assert!(shown.contains(&k), "photo {k} is missing");
    }
    // the most colourful is the last one given
    assert_eq!(shown.first(), Some(&(ph.len() - 1)));
    assert!(p.pieces.iter().all(|x| x.from != x.to), "every photo moves");
}

#[test]
fn styles_that_need_photos_or_speech_are_left_out_without_them() {
    let ctx = footage(2, 4);
    let focus = BTreeMap::new();
    let input = ReelInput { ctx: &ctx, photos: &[], shots: &focus };
    let (list, notes) = pick_styles(&request(6, &[]), &input);
    assert!(list.iter().all(|s| s.id != "photo_story" && s.id != "story"));
    assert!(notes.is_empty());
    let (_, notes) = pick_styles(&request(1, &["story"]), &input);
    assert!(notes.iter().any(|n| n.contains("speech")));
}

#[test]
fn a_story_keeps_whole_sentences_and_opens_on_its_question() {
    let mut ctx = footage(2, 6);
    ctx.clips[0].sentences = vec![
        Sentence { start: 0.5, end: 3.0, text: "Today I went to the market.".into(), speaker: None },
        Sentence { start: 3.2, end: 6.0, text: "The bread there is amazing.".into(), speaker: None },
        Sentence { start: 6.3, end: 8.5, text: "Can you guess what I bought?".into(), speaker: None },
        Sentence { start: 9.0, end: 12.0, text: "Then we walked to the river.".into(), speaker: None },
    ];
    let focus = BTreeMap::new();
    let input = ReelInput { ctx: &ctx, photos: &[], shots: &focus };
    let plans = plan_reels(&request(1, &["story"]), &input);
    let p = &plans[0];
    assert!(p.captions);
    let lines: Vec<&Piece> = p.pieces.iter().filter(|x| x.sound).collect();
    assert!(matches!(lines[0].source, Source::Video { start, .. } if start < 6.3 && start > 3.0), "opens on the question");
    for x in &lines {
        let Source::Video { clip, start, end } = x.source else { continue };
        let s = ctx.clips[clip].sentences.iter().find(|s| s.start >= start - 1e-9 && s.end <= end + 1e-9);
        assert!(s.is_some(), "{start:.2}..{end:.2} cuts a sentence");
        let others = ctx.clips[clip].sentences.iter().filter(|s| s.end > start + 1e-9 && s.start < end - 1e-9).count();
        assert_eq!(others, 1, "{start:.2}..{end:.2} runs into the next sentence");
    }
}

#[test]
fn the_focus_follows_an_off_centre_subject() {
    let (w, h) = (64usize, 36usize);
    let mut img = vec![40u8; w * h * 4];
    for y in 10..26 {
        for x in 4..16 {
            let k = 4 * (y * w + x);
            img[k..k + 3].copy_from_slice(&[230, 160, 120]);
        }
    }
    let (fx, fy) = focus_point(&img, w, h, None);
    assert!(fx < 0.35, "focus {fx:.2} is not on the left subject");
    assert!((0.3..0.7).contains(&fy));
    let plain = vec![90u8; w * h * 4];
    let (px, py) = focus_point(&plain, w, h, None);
    assert!((px - 0.5).abs() < 0.1 && (py - 0.5).abs() < 0.1);
}

#[test]
fn framing_keeps_the_frame_covered() {
    for (sw, sh) in [(1920.0, 1080.0), (1080.0, 1920.0), (3000.0, 2000.0), (512.0, 512.0)] {
        for f in [Framing { x: 0.0, y: 0.0, zoom: 1.0 }, Framing { x: 1.0, y: 0.7, zoom: 1.2 }, Framing { x: 0.3, y: 1.0, zoom: 1.0 }] {
            let (scale, (px, py)) = motion_for(f, sw, sh, 1080.0, 1920.0);
            let (w, h) = (sw * scale / 100.0, sh * scale / 100.0);
            assert!(w >= 1080.0 - 1e-6 && h >= 1920.0 - 1e-6);
            assert!(px - w / 2.0 <= 1e-6 && px + w / 2.0 >= 1080.0 - 1e-6, "{sw}x{sh} {f:?} leaves a side uncovered");
            assert!(py - h / 2.0 <= 1e-6 && py + h / 2.0 >= 1920.0 - 1e-6, "{sw}x{sh} {f:?} leaves the top or bottom uncovered");
        }
    }
    // the subject moves the crop toward it
    let (_, (left, _)) = motion_for(Framing { x: 0.2, y: 0.5, zoom: 1.0 }, 1920.0, 1080.0, 1080.0, 1920.0);
    let (_, (right, _)) = motion_for(Framing { x: 0.8, y: 0.5, zoom: 1.0 }, 1920.0, 1080.0, 1080.0, 1920.0);
    assert!(left > right);
}

#[test]
fn a_blurred_photo_counts_as_less_sharp() {
    let (w, h) = (48usize, 48usize);
    let sharp: Vec<u8> = (0..w * h).flat_map(|k| if ((k % w) / 4 + (k / w) / 4) % 2 == 0 { [250, 250, 250, 255] } else { [10, 10, 10, 255] }).collect();
    let mut soft = sharp.clone();
    for _ in 0..4 {
        let prev = soft.clone();
        for y in 1..h - 1 {
            for x in 1..w - 1 {
                for c in 0..3 {
                    let at = |xx: usize, yy: usize| u32::from(prev[4 * (yy * w + xx) + c]);
                    soft[4 * (y * w + x) + c] = ((at(x - 1, y) + at(x + 1, y) + at(x, y - 1) + at(x, y + 1) + at(x, y) * 4) / 8) as u8;
                }
            }
        }
    }
    assert!(photo_stats(&sharp, w, h).2 > photo_stats(&soft, w, h).2);
}

#[test]
fn a_bare_picture_has_less_detail_and_alike_shots_have_close_signatures() {
    let (w, h) = (48usize, 32usize);
    let wall = vec![200u8; w * h * 4];
    let busy: Vec<u8> = (0..w * h)
        .flat_map(|k| {
            let v = ((k * 37) % 251) as u8;
            [v, v / 2, 255 - v, 255]
        })
        .collect();
    let (a, b) = (shot_look(&wall, w, h, None), shot_look(&busy, w, h, None));
    assert!(a.detail < b.detail);
    let mut wall2 = wall.clone();
    wall2[0] = 190;
    assert!(likeness(&a.signature, &shot_look(&wall2, w, h, None).signature) < likeness(&a.signature, &b.signature));
}

#[test]
fn a_reel_does_not_show_two_shots_that_look_alike_when_others_are_free() {
    let ctx = footage(2, 8);
    // clip 1 is eight angles of one close-up; clip 2 eight different pictures
    let mut shots = BTreeMap::new();
    for c in 0..2 {
        for k in 0..8 {
            let v = if c == 0 { 0.5 } else { k as f64 / 8.0 };
            shots.insert(format!("c{}s{}", c + 1, k + 1), ShotLook { focus: (0.5, 0.5), detail: 0.8, signature: vec![v; 18] });
        }
    }
    let input = ReelInput { ctx: &ctx, photos: &[], shots: &shots };
    let plans = plan_reels(&request(1, &["cinematic"]), &input);
    let alike = plans[0].pieces.iter().filter(|x| matches!(x.source, Source::Video { clip: 0, .. })).count();
    assert!(alike <= 1, "{alike} pieces of the same close-up");
}

#[test]
fn with_only_a_few_photos_no_photo_shows_twice_in_a_reel() {
    let ctx = VideoContext::default();
    let ph = photos(6);
    let shots = BTreeMap::new();
    let input = ReelInput { ctx: &ctx, photos: &ph, shots: &shots };
    let plans = plan_reels(&request(3, &["beat_montage", "fast_cuts", "cinematic"]), &input);
    assert_eq!(plans.len(), 3);
    for p in &plans {
        let mut shown: Vec<usize> = p.pieces.iter().filter_map(|x| if let Source::Photo { photo } = x.source { Some(photo) } else { None }).collect();
        let n = shown.len();
        shown.sort_unstable();
        shown.dedup();
        assert_eq!(shown.len(), n, "{} repeats a photo", p.name);
    }
}

#[test]
fn a_second_photo_story_opens_on_another_photo() {
    let ctx = VideoContext::default();
    let ph = photos(6);
    let shots = BTreeMap::new();
    let input = ReelInput { ctx: &ctx, photos: &ph, shots: &shots };
    let plans = plan_reels(&request(2, &["photo_story"]), &input);
    assert_ne!(plans[0].pieces[0].source, plans[1].pieces[0].source);
}

#[test]
fn a_wide_picture_turned_a_quarter_fills_a_tall_frame_without_a_crop() {
    let f = Framing { x: 0.5, y: 0.5, zoom: 1.0 };
    let (flat, _) = motion_for(f, 1920.0, 1080.0, 1080.0, 1920.0);
    let (turned, (px, py)) = motion_for_rolled(f, 90.0, 1920.0, 1080.0, 1080.0, 1920.0);
    assert!(turned < flat * 0.6, "turned {turned} vs flat {flat}");
    assert!((px - 540.0).abs() < 1.0 && (py - 960.0).abs() < 1.0);
    // the framing point turns with the picture: a subject at the top of the source ends up at the right
    let (_, (right, _)) = motion_for_rolled(Framing { x: 0.5, y: 0.1, zoom: 1.4 }, 90.0, 1920.0, 1080.0, 1080.0, 1920.0);
    assert!(right < 540.0, "the crop moves toward the subject, so the picture shifts left: {right}");
}
