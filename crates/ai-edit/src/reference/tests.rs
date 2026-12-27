use super::*;
use crate::context::{ClipContext, Shot};

const W: usize = 96;
const H: usize = 160;

/// A textured picture: `kind` picks the pattern and colour, so two kinds look like two shots.
fn pattern(kind: u32, x: f64, y: f64) -> [u8; 3] {
    let k = f64::from(kind);
    let v = 0.5 + 0.22 * (x * (0.21 + 0.07 * k)).sin() + 0.18 * (y * (0.17 + 0.05 * k) + x * 0.04).cos() + 0.1 * ((x + 2.0 * y) * 0.09 * (1.0 + k)).sin();
    let v = v.clamp(0.0, 1.0);
    let (r, g, b) = if kind.is_multiple_of(2) { (v, v * 0.8, v * 0.5) } else { (v * 0.4, v * 0.7, v) };
    [(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8]
}

/// A frame of `kind` seen through a camera move: the picture scaled, turned (degrees, clockwise)
/// and shifted (pixels) about the centre.
fn frame(kind: u32, scale: f64, roll: f64, dx: f64, dy: f64) -> Vec<u8> {
    let (cx, cy) = ((W as f64 - 1.0) / 2.0, (H as f64 - 1.0) / 2.0);
    let (s, c) = roll.to_radians().sin_cos();
    let mut out = Vec::with_capacity(W * H * 4);
    for y in 0..H {
        for x in 0..W {
            // where this output pixel was in the unmoved picture
            let (px, py) = (x as f64 - cx - dx, y as f64 - cy - dy);
            let (ux, uy) = ((c * px + s * py) / scale, (-s * px + c * py) / scale);
            let p = pattern(kind, ux + cx, uy + cy);
            out.extend_from_slice(&[p[0], p[1], p[2], 255]);
        }
    }
    out
}

fn mix(a: &[u8], b: &[u8], k: f64) -> Vec<u8> {
    a.iter().zip(b).map(|(x, y)| (f64::from(*x) * (1.0 - k) + f64::from(*y) * k).round() as u8).collect()
}

fn profile(frames: &[Vec<u8>]) -> StyleProfile {
    let mut a = ReferenceAnalyser::new();
    for (i, f) in frames.iter().enumerate() {
        a.push(i as f64 / 10.0, f, W, H);
    }
    a.finish(1080, 1920, frames.len() as f64 / 10.0)
}

#[test]
fn camera_moves_are_measured_in_the_right_direction() {
    let base = Gray::from_rgba(&frame(0, 1.0, 0.0, 0.0, 0.0), W, H);
    let push = motion_between(&base, &Gray::from_rgba(&frame(0, 1.06, 0.0, 0.0, 0.0), W, H));
    let pull = motion_between(&base, &Gray::from_rgba(&frame(0, 0.94, 0.0, 0.0, 0.0), W, H));
    let turn = motion_between(&base, &Gray::from_rgba(&frame(0, 1.0, 5.0, 0.0, 0.0), W, H));
    let pan = motion_between(&base, &Gray::from_rgba(&frame(0, 1.0, 0.0, 8.0, 0.0), W, H));
    assert!(push.scale > 1.02, "push in read as {push:?}");
    assert!(pull.scale < 0.98, "pull out read as {pull:?}");
    assert!(turn.roll > 2.0, "a clockwise turn read as {turn:?}");
    assert!(pan.dx > 0.03 && pan.roll.abs() < 2.0, "a pan right read as {pan:?}");
    // the same picture moved leaves less behind than a different picture
    let other = motion_between(&base, &Gray::from_rgba(&frame(1, 1.0, 0.0, 0.0, 0.0), W, H));
    assert!(push.residual < other.residual && turn.residual < other.residual);
}

#[test]
fn cuts_split_the_reference_into_shots_and_moves_stay_with_their_shot() {
    // 1 s pushing in on one picture, then a cut to 1.5 s turning on another
    let mut frames: Vec<Vec<u8>> = (0..10).map(|i| frame(0, 1.0 + 0.01 * i as f64, 0.0, 0.0, 0.0)).collect();
    frames.extend((0..15).map(|i| frame(1, 1.05, i as f64 * 0.8, 0.0, 0.0)));
    let p = profile(&frames);
    assert_eq!(p.shots.len(), 2, "{:?}", p.describe());
    assert!((p.shots[0].end - 1.0).abs() < 0.11, "the cut is at {:.2} s", p.shots[0].end);
    assert!(p.shots[0].zoom > 1.04 && p.shots[0].roll.abs() < 3.0, "first shot: {:?}", p.shots[0]);
    assert!(p.shots[1].roll > 6.0 && (p.shots[1].zoom - 1.0).abs() < 0.04, "second shot: {:?}", p.shots[1]);
    assert_eq!(p.shots[1].join, Join::Cut);
}

#[test]
fn flashes_and_dissolves_are_told_from_cuts() {
    let (a, b) = (frame(0, 1.0, 0.0, 0.0, 0.0), frame(1, 1.0, 0.0, 0.0, 0.0));
    let white = vec![255u8; W * H * 4];
    let mut flash = vec![a.clone(); 8];
    flash.push(white);
    flash.extend(vec![b.clone(); 8]);
    let p = profile(&flash);
    assert_eq!(p.shots.len(), 2, "{:?}", p.describe());
    assert_eq!(p.shots[1].join, Join::Flash);
    // the white frame doesn't brighten the colour the footage is matched to
    assert!(p.colour.luma < 0.8);

    let mut dissolve = vec![a.clone(); 8];
    dissolve.extend((1..=6).map(|k| mix(&a, &b, f64::from(k) / 7.0)));
    dissolve.extend(vec![b; 8]);
    let p = profile(&dissolve);
    assert_eq!(p.shots.len(), 2, "{:?}", p.describe());
    assert_eq!(p.shots[1].join, Join::Dissolve);
    assert!(p.shots[1].join_frames > 0);
}

fn footage(shots: &[(f64, f64)]) -> VideoContext {
    let mut ctx = VideoContext::default();
    let shots: Vec<Shot> = shots
        .iter()
        .enumerate()
        .map(|(k, (a, b))| Shot { id: format!("c1s{}", k + 1), clip: 0, start: *a, end: *b, brightness: 0.5, ..Default::default() })
        .collect();
    let seconds = shots.last().map_or(0.0, |s| s.end);
    ctx.clips.push(ClipContext {
        id: "c1".into(),
        name: "mine".into(),
        seconds,
        width: 1920,
        height: 1080,
        fps: 30.0,
        has_audio: true,
        shots,
        ..Default::default()
    });
    ctx
}

fn three_shot_reference() -> StyleProfile {
    StyleProfile {
        width: 1080,
        height: 1920,
        seconds: 6.0,
        shots: vec![
            RefShot { start: 0.0, end: 1.0, zoom: 1.2, ..Default::default() },
            RefShot { start: 1.0, end: 3.0, join: Join::Flash, join_frames: 6, zoom: 1.0, roll: 12.0, ..Default::default() },
            RefShot { start: 3.0, end: 6.0, join: Join::Dissolve, join_frames: 10, zoom: 0.8, ..Default::default() },
        ],
        colour: Colour { luma: 0.6, contrast: 0.25, saturation: 0.5, warmth: -0.2, tint: 0.0 },
        sample_rate: 10.0,
        ..Default::default()
    }
}

#[test]
fn the_plan_follows_the_reference_shot_by_shot() {
    let reference = three_shot_reference();
    let ctx = footage(&[(0.0, 12.0)]);
    let (looks, tracks) = (BTreeMap::new(), BTreeMap::new());
    let input = MatchInput {
        ctx: &ctx,
        shots: &looks,
        tracks: &tracks,
        footage: &[],
        colour: Colour { luma: 0.5, contrast: 0.2, saturation: 0.3, warmth: 0.05, tint: 0.0 },
    };
    let plan = plan_match(&reference, &input, &MatchRequest { keep_sound: true, ..Default::default() }).expect("a plan");
    assert_eq!(plan.pieces.len(), 3);
    assert!((plan.seconds() - 6.0).abs() < 1e-6, "the video is as long as the reference");
    // the rhythm: each piece as much longer than the one before as its shot is
    assert!(plan.pieces[0].seconds < plan.pieces[1].seconds && plan.pieces[1].seconds < plan.pieces[2].seconds);
    // recorded order
    let starts: Vec<f64> = plan.pieces.iter().filter_map(|p| if let Source::Video { start, .. } = p.source { Some(start) } else { None }).collect();
    assert!(starts.windows(2).all(|w| w[0] < w[1]), "{starts:?}");
    // the moves and joins of each shot
    assert!(plan.pieces[0].to.zoom > plan.pieces[0].from.zoom, "push in");
    assert!(plan.pieces[2].to.zoom < plan.pieces[2].from.zoom, "pull out");
    assert!(plan.pieces[1].roll.1 > plan.pieces[1].roll.0, "roll");
    assert!(plan.pieces[1].from.zoom > 1.0, "a turned picture is enlarged to keep the frame covered");
    assert_eq!(plan.pieces[0].transition, None);
    assert_eq!(plan.pieces[1].transition.as_deref(), Join::Flash.effect());
    assert_eq!(plan.pieces[2].transition.as_deref(), Join::Dissolve.effect());
    assert_eq!(plan.frame(), (1080, 1920));
    // colour: the reference is cooler, brighter and more saturated
    let g = plan.grade.expect("a grade");
    assert!(g.temperature < 0.0 && g.exposure > 0.0 && plan.saturation > 100.0, "{g:?} sat {}", plan.saturation);
}

#[test]
fn more_shots_than_the_reference_has_each_piece_on_its_own_shot() {
    let reference = three_shot_reference();
    let ctx = footage(&[(0.0, 4.0), (4.0, 8.0), (8.0, 12.0), (12.0, 16.0), (16.0, 20.0), (20.0, 24.0)]);
    let (looks, tracks) = (BTreeMap::new(), BTreeMap::new());
    let input = MatchInput { ctx: &ctx, shots: &looks, tracks: &tracks, footage: &[], colour: Colour::default() };
    let plan = plan_match(&reference, &input, &MatchRequest::default()).expect("a plan");
    let shot_of = |t: f64| ctx.clips[0].shots.iter().position(|s| t >= s.start && t < s.end);
    let used: Vec<Option<usize>> = plan.pieces.iter().map(|p| if let Source::Video { start, .. } = p.source { shot_of(start) } else { None }).collect();
    assert!(used.windows(2).all(|w| w[0] < w[1]), "pieces share a shot: {used:?}");
    for p in &plan.pieces {
        if let Source::Video { start, end, .. } = p.source {
            assert!(ctx.clips[0].shots.iter().any(|s| start >= s.start - 1e-9 && end <= s.end + 1e-9), "a piece crosses a cut");
        }
    }
}

#[test]
fn short_footage_or_reference_sets_a_sensible_length() {
    let reference = three_shot_reference();
    let ctx = footage(&[(0.0, 4.0)]);
    let (looks, tracks) = (BTreeMap::new(), BTreeMap::new());
    let input = MatchInput { ctx: &ctx, shots: &looks, tracks: &tracks, footage: &[], colour: Colour::default() };
    let plan = plan_match(&reference, &input, &MatchRequest::default()).expect("a plan");
    assert!(plan.seconds() <= 4.0 + 1e-6, "no longer than the footage");
    assert!(plan.notes.iter().any(|n| n.contains("shorter")));
    // a reference of a few frames lends its look but not its length
    let tiny = StyleProfile { seconds: 0.8, shots: vec![RefShot { start: 0.0, end: 0.8, zoom: 1.0, ..Default::default() }], ..three_shot_reference() };
    let plan = plan_match(&tiny, &input, &MatchRequest::default()).expect("a plan");
    assert!(plan.seconds() > 3.0);
}

#[test]
fn a_fast_pull_out_is_a_move_not_a_cut() {
    // a second still, a pull out to half the size in three frames, then still again
    let mut frames: Vec<Vec<u8>> = (0..10).map(|_| frame(0, 1.6, 0.0, 0.0, 0.0)).collect();
    frames.extend([1.3, 1.05, 0.85].iter().map(|z| frame(0, *z, 0.0, 0.0, 0.0)));
    frames.extend((0..10).map(|_| frame(0, 0.8, 0.0, 0.0, 0.0)));
    let p = profile(&frames);
    assert_eq!(p.shots.len(), 1, "{:?}", p.describe());
    assert_eq!(p.moves.len(), 1, "{:?}", p.describe());
    let m = p.moves[0];
    assert!(m.zoom < 0.75 && m.start > 0.8 && m.end < 1.5, "{m:?}");
}

#[test]
fn a_sideways_picture_is_told_by_where_the_sky_is() {
    // texture with a smooth bright blue band down the right edge: the top of the world is there
    let sideways = |kind: u32| -> Vec<u8> {
        let mut f = frame(kind, 1.0, 0.0, 0.0, 0.0);
        for y in 0..H {
            for x in W * 4 / 5..W {
                let k = 4 * (y * W + x);
                f[k..k + 3].copy_from_slice(&[150, 200, 250]);
            }
        }
        f
    };
    let p = profile(&(0..12).map(|i| sideways(i % 2)).collect::<Vec<_>>());
    assert!((p.orientation - 90.0).abs() < 1e-9, "{:?}", p.describe());
    let upright = profile(&(0..12).map(|i| frame(i % 2, 1.0, 0.0, 0.0, 0.0)).collect::<Vec<_>>());
    assert_eq!(upright.orientation, 0.0);
}

#[test]
fn the_footages_own_fast_move_lands_where_the_references_does() {
    // the reference holds 3 s, pulls out fast for half a second, holds 2.5 s, filmed sideways
    let reference = StyleProfile {
        width: 1080,
        height: 1920,
        seconds: 6.0,
        shots: vec![RefShot { start: 0.0, end: 6.0, zoom: 0.4, ..Default::default() }],
        moves: vec![Move { start: 3.0, end: 3.5, zoom: 0.4 }],
        orientation: 90.0,
        ..Default::default()
    };
    // the footage pulls back slowly between 1.5 s and 2.5 s, upright
    let ctx = footage(&[(0.0, 8.0)]);
    let mine = vec![StyleProfile { seconds: 8.0, moves: vec![Move { start: 1.5, end: 2.5, zoom: 0.5 }], ..Default::default() }];
    let (looks, tracks) = (BTreeMap::new(), BTreeMap::new());
    let input = MatchInput { ctx: &ctx, shots: &looks, tracks: &tracks, footage: &mine, colour: Colour::default() };
    let plan = plan_match(&reference, &input, &MatchRequest::default()).expect("a plan");
    assert_eq!(plan.pieces.len(), 3, "before, during and after the move");
    let starts = plan.starts();
    assert!((starts[1] - 3.0).abs() < 1e-6, "the move starts when the reference's does: {starts:?}");
    let Source::Video { start, end, .. } = plan.pieces[1].source else { panic!("a video piece") };
    assert!(start <= 1.5 + 1e-6 && end >= 2.5 - 1e-6, "the footage's own move plays in it");
    assert!(plan.pieces[1].speed > 150.0, "and faster, like the reference's: {}", plan.pieces[1].speed);
    assert!(plan.pieces.iter().all(|p| p.roll == (90.0, 90.0)), "turned the way the reference is");
}
