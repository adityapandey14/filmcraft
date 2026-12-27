//! Match a Reference: edit the user's footage the way a reference video is edited.
//!
//! The engine decodes the reference a few times a second and feeds the frames to a
//! [`ReferenceAnalyser`], which measures what makes up the edit, its fingerprint:
//!
//! - the frame shape and length, and which way the picture is turned (a phone held sideways);
//! - where the cuts are, so the length of every shot and the rhythm of the cutting;
//! - how each cut is made: a plain cut, a dissolve, a flash of white or a whip pan;
//! - how the camera moves inside each shot: pushing in or pulling out, rolling, panning, and the
//!   fast moves (a quick pull out to reveal the place);
//! - the colour: brightness, contrast, saturation, warm or cool, green or magenta.
//!
//! [`plan_match`] then plans the user's footage with that fingerprint: as many pieces as the
//! reference has shots, each as long as its shot (scaled to the length asked for), in recorded
//! order, framed on the subject and turned the way the reference is, with the same camera moves,
//! the same transitions and a colour grade that moves the footage's own colour toward the
//! reference's. Where the reference makes a fast move and the footage has one too (the same
//! clips are measured the same way), the footage's move is put where the reference's is and
//! played as fast, with the stretches before and after timed to match: a speed ramp. The plan is
//! a [`ReelPlan`], so the engine builds it as it builds a vertical video.
//!
//! What it does not do yet, and says so in the plan's notes: read words on the picture and hear
//! the reference's sound (cuts follow the picture, not the beat).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::context::VideoContext;
use crate::reels::{Framing, Piece, ReelPlan, ShotLook, Source};

/// Width of the grey pictures the camera move is measured on.
const MOTION_WIDTH: usize = 48;
/// Shortest piece the plan makes, seconds.
const MIN_PIECE: f64 = 0.25;
/// Shortest reference the plan takes its length from, seconds; a shorter one (a few frames) only
/// lends its look and moves.
pub const MIN_REFERENCE_SECONDS: f64 = 3.0;

/// How one frame looks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameStats {
    /// Time in the video, seconds.
    pub t: f64,
    /// Average brightness, 0..1.
    pub luma: f64,
    /// Spread of the brightness (its standard deviation), 0..0.5.
    pub contrast: f64,
    /// Average saturation, 0..1.
    pub saturation: f64,
    /// Red minus blue, -1 (cold blue) .. 1 (warm orange).
    pub warmth: f64,
    /// Green minus the mean of red and blue, -1 (magenta) .. 1 (green).
    pub tint: f64,
    /// Average colour of a 3 × 3 grid, 0..1 per channel, to find cuts.
    pub signature: Vec<f64>,
    /// How much the band along each edge (top, right, bottom, left) looks like open sky: bright,
    /// blue and smooth. Tells which way is up in a picture filmed sideways.
    #[serde(default)]
    pub sky: [f64; 4],
}

/// Measure one RGBA frame.
pub fn frame_stats(t: f64, rgba: &[u8], w: usize, h: usize) -> FrameStats {
    let n = w * h;
    if n == 0 || rgba.len() < n * 4 {
        return FrameStats { t, ..Default::default() };
    }
    let (mut sum, mut sq, mut sat, mut warm, mut tint) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut signature = vec![0.0; 27];
    let mut counts = [0usize; 9];
    for y in 0..h {
        for x in 0..w {
            let k = 4 * (y * w + x);
            let (r, g, b) = (f64::from(rgba[k]) / 255.0, f64::from(rgba[k + 1]) / 255.0, f64::from(rgba[k + 2]) / 255.0);
            let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            sum += l;
            sq += l * l;
            let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
            if mx > 0.0 {
                sat += (mx - mn) / mx;
            }
            warm += r - b;
            tint += g - (r + b) / 2.0;
            let cell = (y * 3 / h).min(2) * 3 + (x * 3 / w).min(2);
            signature[cell * 3] += r;
            signature[cell * 3 + 1] += g;
            signature[cell * 3 + 2] += b;
            counts[cell] += 1;
        }
    }
    let nf = n as f64;
    for (cell, c) in counts.iter().enumerate() {
        for v in &mut signature[cell * 3..cell * 3 + 3] {
            *v /= (*c).max(1) as f64;
        }
    }
    let luma = sum / nf;
    let sky = sky_bands(rgba, w, h);
    FrameStats { t, luma, contrast: (sq / nf - luma * luma).max(0.0).sqrt(), saturation: sat / nf, warmth: warm / nf, tint: tint / nf, signature, sky }
}

/// [`FrameStats::sky`]: brightness plus blueness minus texture in the outer fifth along each edge.
fn sky_bands(rgba: &[u8], w: usize, h: usize) -> [f64; 4] {
    if w < 5 || h < 5 {
        return [0.0; 4];
    }
    let luma = |x: usize, y: usize| {
        let k = 4 * (y * w + x);
        (0.2126 * f64::from(rgba[k]) + 0.7152 * f64::from(rgba[k + 1]) + 0.0722 * f64::from(rgba[k + 2])) / 255.0
    };
    let (bw, bh) = ((w / 5).max(1), (h / 5).max(1));
    // top, right, bottom, left
    let bands = [(0, w, 0, bh), (w - bw, w, 0, h), (0, w, h - bh, h), (0, bw, 0, h)];
    let mut out = [0.0; 4];
    for (i, (x0, x1, y0, y1)) in bands.into_iter().enumerate() {
        let (mut l, mut blue, mut tex, mut n) = (0.0, 0.0, 0.0, 0.0);
        for y in (y0..y1.saturating_sub(1)).step_by(2) {
            for x in (x0..x1.saturating_sub(1)).step_by(2) {
                let k = 4 * (y * w + x);
                let v = luma(x, y);
                l += v;
                blue += (f64::from(rgba[k + 2]) - f64::from(rgba[k])) / 255.0;
                tex += (v - luma(x + 1, y)).abs() + (v - luma(x, y + 1)).abs();
                n += 1.0;
            }
        }
        if n > 0.0 {
            out[i] = l / n + 1.5 * blue / n - 6.0 * tex / n;
        }
    }
    out
}

/// A small grey copy of a frame, for measuring the camera move.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<f32>,
}

impl Gray {
    /// Shrink an RGBA frame to [`MOTION_WIDTH`] across (box filter), keeping its shape.
    pub fn from_rgba(rgba: &[u8], w: usize, h: usize) -> Self {
        if w == 0 || h == 0 || rgba.len() < w * h * 4 {
            return Self::default();
        }
        let gw = MOTION_WIDTH.min(w);
        let gh = ((h as f64 * gw as f64 / w as f64).round() as usize).max(1);
        let mut px = vec![0.0f32; gw * gh];
        let mut counts = vec![0u32; gw * gh];
        for y in 0..h {
            let gy = (y * gh / h).min(gh - 1);
            for x in 0..w {
                let gx = (x * gw / w).min(gw - 1);
                let k = 4 * (y * w + x);
                let l = 0.299 * f32::from(rgba[k]) + 0.587 * f32::from(rgba[k + 1]) + 0.114 * f32::from(rgba[k + 2]);
                px[gy * gw + gx] += l / 255.0;
                counts[gy * gw + gx] += 1;
            }
        }
        for (v, c) in px.iter_mut().zip(&counts) {
            *v /= (*c).max(1) as f32;
        }
        Self { w: gw, h: gh, px }
    }

    fn at(&self, x: f32, y: f32) -> Option<f32> {
        if x < 0.0 || y < 0.0 || x > (self.w - 1) as f32 || y > (self.h - 1) as f32 {
            return None;
        }
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let p = |xx: usize, yy: usize| self.px[yy * self.w + xx];
        let top = p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx;
        let bottom = p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx;
        Some(top * (1.0 - fy) + bottom * fy)
    }
}

/// How the picture moved from one frame to the next: what was at `p` in the first frame is at
/// `centre + scale · rotate(roll) · (p − centre) + shift` in the second.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    /// Above 1: the picture grows (the camera pushes in); below 1: it pulls out.
    pub scale: f64,
    /// Turn of the picture, degrees, clockwise on screen.
    pub roll: f64,
    /// Shift as a share of the frame's width and height.
    pub dx: f64,
    pub dy: f64,
    /// What is left different after the move is taken out, 0 (the same picture moved) to 1: high
    /// across a cut or a dissolve.
    pub residual: f64,
}

fn warp_cost(a: &Gray, b: &Gray, scale: f32, roll_deg: f32, dx: f32, dy: f32) -> f32 {
    let (cx, cy) = ((a.w as f32 - 1.0) / 2.0, (a.h as f32 - 1.0) / 2.0);
    let (s, c) = roll_deg.to_radians().sin_cos();
    let (mut sum, mut n) = (0.0f32, 0u32);
    let margin = 2;
    for y in (margin..a.h.saturating_sub(margin)).step_by(2) {
        for x in (margin..a.w.saturating_sub(margin)).step_by(2) {
            let (px, py) = (x as f32 - cx, y as f32 - cy);
            let qx = cx + scale * (c * px - s * py) + dx;
            let qy = cy + scale * (s * px + c * py) + dy;
            if let Some(v) = b.at(qx, qy) {
                sum += (a.px[y * a.w + x] - v).abs();
                n += 1;
            }
        }
    }
    // a guess that pushes most of the picture out of the frame is no guess
    let full = ((a.w.saturating_sub(2 * margin) / 2) * (a.h.saturating_sub(2 * margin) / 2)).max(1) as u32;
    if n * 3 < full { f32::MAX } else { sum / n as f32 }
}

/// Measure the camera move between two frames of one size: a coarse search for the shift, then
/// for the scale and the roll, then a finer look around the best guess.
pub fn motion_between(a: &Gray, b: &Gray) -> Motion {
    if a.w != b.w || a.h != b.h || a.w < 8 || a.h < 8 {
        return Motion { scale: 1.0, residual: 1.0, ..Default::default() };
    }
    let reach = (a.w.min(a.h) / 6) as i32;
    let (mut best, mut bs, mut br, mut bx, mut by) = (f32::MAX, 1.0f32, 0.0f32, 0.0f32, 0.0f32);
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let c = warp_cost(a, b, 1.0, 0.0, dx as f32, dy as f32);
            if c < best {
                (best, bx, by) = (c, dx as f32, dy as f32);
            }
        }
    }
    // a fast push or pull (a lens switch, a jump back) changes the size by much more than a few
    // per cent between two frames: a coarse look over half to twice the size first
    let mut coarse = 1.0f32;
    for sc in [0.5f32, 0.58, 0.66, 0.75, 0.83, 0.91, 1.1, 1.2, 1.33, 1.5, 1.7, 2.0] {
        for ri in (-10..=10).step_by(5) {
            let c = warp_cost(a, b, sc, ri as f32, bx * sc, by * sc);
            if c < best * 0.85 {
                (best, coarse, br) = (c, sc, ri as f32);
            }
        }
    }
    if coarse != 1.0 {
        bs = coarse;
        (bx, by) = (bx * coarse, by * coarse);
    }
    let (c0, r0c) = (bs, if coarse != 1.0 { br } else { 0.0 });
    for si in -5..=5 {
        for ri in -10..=10 {
            let (sc, ro) = (c0 * (1.0 + si as f32 * 0.02), if coarse != 1.0 { r0c + ri as f32 * 0.5 } else { ri as f32 });
            let c = warp_cost(a, b, sc, ro, bx, by);
            if c < best {
                (best, bs, br) = (c, sc, ro);
            }
        }
    }
    let (s0, r0, x0, y0) = (bs, br, bx, by);
    for si in -2..=2 {
        for ri in -2..=2 {
            for dy in -2..=2 {
                for dx in -2..=2 {
                    let (sc, ro, xx, yy) = (s0 + si as f32 * 0.005, r0 + ri as f32 * 0.25, x0 + dx as f32 * 0.5, y0 + dy as f32 * 0.5);
                    let c = warp_cost(a, b, sc, ro, xx, yy);
                    if c < best {
                        (best, bs, br, bx, by) = (c, sc, ro, xx, yy);
                    }
                }
            }
        }
    }
    Motion {
        scale: f64::from(bs),
        roll: f64::from(br),
        dx: f64::from(bx) / a.w as f64,
        dy: f64::from(by) / a.h as f64,
        residual: if best == f32::MAX { 1.0 } else { f64::from(best).min(1.0) },
    }
}

/// How a shot of the reference begins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Join {
    /// The first shot, or a plain cut.
    #[default]
    Cut,
    /// One picture fades into the next.
    Dissolve,
    /// A flash of white between the two.
    Flash,
    /// A fast sideways blur from one to the next.
    Whip,
}

impl Join {
    /// The transition effect that makes it (`None`: a cut).
    pub fn effect(self) -> Option<&'static str> {
        match self {
            Join::Cut => None,
            Join::Dissolve => Some("cross_dissolve"),
            Join::Flash => Some("dip_to_white"),
            Join::Whip => Some("whip"),
        }
    }
}

/// One shot of the reference.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RefShot {
    pub start: f64,
    pub end: f64,
    pub join: Join,
    /// Frames the transition into it takes (0 for a cut).
    pub join_frames: u32,
    /// How much the picture grew over the shot (1: no push or pull).
    pub zoom: f64,
    /// How far it turned, degrees, clockwise.
    pub roll: f64,
    /// How far it moved, shares of the frame.
    pub pan: (f64, f64),
}

impl RefShot {
    pub fn seconds(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}

/// The colour of a video, averaged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Colour {
    pub luma: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub warmth: f64,
    pub tint: f64,
}

impl Colour {
    /// The average of some frames (none: a mid grey).
    pub fn of(frames: &[FrameStats]) -> Self {
        if frames.is_empty() {
            return Self { luma: 0.5, contrast: 0.2, saturation: 0.3, ..Default::default() };
        }
        let n = frames.len() as f64;
        let avg = |f: fn(&FrameStats) -> f64| frames.iter().map(f).sum::<f64>() / n;
        Self { luma: avg(|f| f.luma), contrast: avg(|f| f.contrast), saturation: avg(|f| f.saturation), warmth: avg(|f| f.warmth), tint: avg(|f| f.tint) }
    }
}

/// The editing fingerprint of a reference video.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StyleProfile {
    pub width: u32,
    pub height: u32,
    pub seconds: f64,
    pub shots: Vec<RefShot>,
    pub colour: Colour,
    /// Frames a second the reference was looked at.
    pub sample_rate: f64,
    /// Which way the picture is turned, degrees clockwise: 0 upright, 90 filmed with the top of
    /// the world at the right, -90 at the left, 180 upside down (judged from where the sky is).
    #[serde(default)]
    pub orientation: f64,
    /// Fast camera moves inside the shots (a quick pull out, a jump in), in time order.
    #[serde(default)]
    pub moves: Vec<Move>,
}

/// A fast camera move.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Move {
    pub start: f64,
    pub end: f64,
    /// How much the picture grew over it (below 1: the camera pulled out).
    pub zoom: f64,
}

impl Move {
    pub fn seconds(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}

impl StyleProfile {
    /// Cuts a second.
    pub fn pace(&self) -> f64 {
        if self.seconds <= 0.0 { 0.0 } else { self.shots.len().saturating_sub(1) as f64 / self.seconds }
    }

    /// The frame to make: the reference's shape, 1080 on the short side.
    pub fn frame(&self) -> (u32, u32) {
        frame_for(self.width, self.height)
    }

    /// A few plain words on the fingerprint, for the result and the notes.
    pub fn describe(&self) -> Vec<String> {
        let mut out = vec![format!("{} × {}, {:.1} s, {} shot(s) ({:.1} cuts a second)", self.width, self.height, self.seconds, self.shots.len(), self.pace())];
        let joins: Vec<&str> = self
            .shots
            .iter()
            .skip(1)
            .map(|s| match s.join {
                Join::Cut => "cut",
                Join::Dissolve => "dissolve",
                Join::Flash => "flash",
                Join::Whip => "whip",
            })
            .collect();
        if !joins.is_empty() {
            out.push(format!("joins: {}", joins.join(", ")));
        }
        for (k, s) in self.shots.iter().enumerate() {
            let mut moves = Vec::new();
            if s.zoom > 1.03 {
                moves.push(format!("pushes in {:.0}%", (s.zoom - 1.0) * 100.0));
            } else if s.zoom < 0.97 {
                moves.push(format!("pulls out {:.0}%", (1.0 - s.zoom) * 100.0));
            }
            if s.roll.abs() > 2.0 {
                moves.push(format!("rolls {:.0}°", s.roll));
            }
            if s.pan.0.abs() > 0.08 || s.pan.1.abs() > 0.08 {
                moves.push("pans".into());
            }
            if !moves.is_empty() {
                out.push(format!("shot {} ({:.1} s): {}", k + 1, s.seconds(), moves.join(", ")));
            }
        }
        if self.orientation != 0.0 {
            out.push(format!("filmed turned {:.0}°", self.orientation));
        }
        for m in &self.moves {
            let what = if m.zoom < 1.0 { format!("pulls out {:.0}%", (1.0 - m.zoom) * 100.0) } else { format!("pushes in {:.0}%", (m.zoom - 1.0) * 100.0) };
            out.push(format!("fast move {:.2}–{:.2} s: {what}", m.start, m.end));
        }
        let c = &self.colour;
        let temp = if c.warmth < -0.08 {
            "cool"
        } else if c.warmth > 0.08 {
            "warm"
        } else {
            "neutral"
        };
        out.push(format!("colour: {temp}, brightness {:.0}%, saturation {:.0}%, contrast {:.0}%", c.luma * 100.0, c.saturation * 100.0, c.contrast * 200.0));
        out
    }
}

/// The frame for a shape, 1080 on the short side, rounded to even numbers. A shape within 3% of
/// a common one (9:16, 16:9, 1:1, 4:5, 4:3, 3:4) becomes that one: a reference saved by a phone
/// or a site is often a few pixels off.
pub fn frame_for(width: u32, height: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (1080, 1920);
    }
    let ratio = f64::from(width) / f64::from(height);
    for (w, h) in [(1080, 1920), (1920, 1080), (1080, 1080), (1080, 1350), (1440, 1080), (1080, 1440)] {
        let r = f64::from(w) / f64::from(h);
        if (ratio / r - 1.0).abs() < 0.03 {
            return (w, h);
        }
    }
    let even = |x: f64| ((x / 2.0).round() * 2.0).clamp(2.0, 4096.0) as u32;
    if ratio <= 1.0 { (1080, even(1080.0 / ratio)) } else { (even(1080.0 * ratio), 1080) }
}

/// Collects the frames of a reference, in order, and makes its [`StyleProfile`].
#[derive(Clone, Debug, Default)]
pub struct ReferenceAnalyser {
    frames: Vec<FrameStats>,
    motions: Vec<Motion>,
    last: Option<Gray>,
}

impl ReferenceAnalyser {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add the next frame (RGBA), taken at `t` seconds.
    pub fn push(&mut self, t: f64, rgba: &[u8], w: usize, h: usize) {
        let g = Gray::from_rgba(rgba, w, h);
        if let Some(prev) = &self.last {
            self.motions.push(motion_between(prev, &g));
        }
        self.frames.push(frame_stats(t, rgba, w, h));
        self.last = Some(g);
    }

    pub fn frames(&self) -> usize {
        self.frames.len()
    }

    /// The fingerprint of what was pushed; `width` × `height` and `seconds` are the reference's.
    pub fn finish(&self, width: u32, height: u32, seconds: f64) -> StyleProfile {
        profile_of(&self.frames, &self.motions, width, height, seconds)
    }
}

fn signature_distance(a: &FrameStats, b: &FrameStats) -> f64 {
    if a.signature.len() != b.signature.len() || a.signature.is_empty() {
        return 0.0;
    }
    a.signature.iter().zip(&b.signature).map(|(x, y)| (x - y).abs()).sum::<f64>() / a.signature.len() as f64
}

/// The fingerprint from measured frames and the moves between them (`motions[i]` is from frame
/// `i` to `i + 1`).
pub fn profile_of(frames: &[FrameStats], motions: &[Motion], width: u32, height: u32, seconds: f64) -> StyleProfile {
    let n = frames.len();
    let seconds = if seconds > 0.0 { seconds } else { frames.last().map_or(0.0, |f| f.t) };
    let rate = if n > 1 && seconds > 0.0 { (n - 1) as f64 / (frames[n - 1].t - frames[0].t).max(1e-3) } else { 0.0 };
    let step = if rate > 0.0 { 1.0 / rate } else { 0.0 };
    // a change between two frames: how different they look, and what is left once the camera
    // move is taken out
    let diffs: Vec<f64> = (1..n).map(|i| signature_distance(&frames[i - 1], &frames[i])).collect();
    let resid: Vec<f64> = (0..n.saturating_sub(1)).map(|i| motions.get(i).map_or(0.0, |m| m.residual)).collect();
    let mut sorted = resid.clone();
    sorted.sort_by(f64::total_cmp);
    let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    let cut_level = (3.5 * median).max(0.09);
    let soft_level = (1.8 * median).max(0.02);
    // a flash: a frame much brighter than both neighbours
    let mut flashes = vec![false; n];
    for i in 1..n.saturating_sub(1) {
        let (a, b, c) = (frames[i - 1].luma, frames[i].luma, frames[i + 1].luma);
        if b - a > 0.22 && b - c > 0.15 {
            flashes[i] = true;
        }
    }
    // joins at change k (between frame k and k + 1)
    let mut joins: Vec<(usize, Join, u32)> = Vec::new();
    let mut k = 0;
    while k < resid.len() {
        if flashes.get(k + 1).copied().unwrap_or(false) {
            joins.push((k + 1, Join::Flash, 6));
            k += 2;
            continue;
        }
        if resid[k] >= cut_level && diffs.get(k).copied().unwrap_or(0.0) > 0.03 {
            let fast = |m: Option<&Motion>| m.is_some_and(|m| m.dx.abs() > 0.12 || m.dy.abs() > 0.12);
            let whip = fast(k.checked_sub(1).and_then(|j| motions.get(j))) || fast(motions.get(k + 1));
            joins.push((k, if whip { Join::Whip } else { Join::Cut }, if whip { 6 } else { 0 }));
            k += 1;
            continue;
        }
        // a run of soft changes that adds up to a new picture: a dissolve
        if resid[k] >= soft_level {
            let mut e = k;
            while e + 1 < resid.len() && resid[e + 1] >= soft_level && resid[e + 1] < cut_level && e - k < 12 {
                e += 1;
            }
            if e > k {
                let total = signature_distance(&frames[k], &frames[e + 1]);
                let each = diffs[k..=e].iter().copied().fold(0.0, f64::max);
                // halfway through a dissolve the picture is the two pictures mixed
                let mid = &frames[(k + e + 2) / 2];
                let blend: Vec<f64> = frames[k].signature.iter().zip(&frames[e + 1].signature).map(|(a, b)| (a + b) / 2.0).collect();
                let off = FrameStats { signature: blend, ..Default::default() };
                if total > 0.08 && total > 1.6 * each && signature_distance(mid, &off) < 0.35 * total {
                    let frames_long = (((e - k + 1) as f64 * step) * 30.0).round().clamp(4.0, 30.0) as u32;
                    joins.push(((k + e) / 2, Join::Dissolve, frames_long));
                    k = e + 1;
                    continue;
                }
            }
        }
        k += 1;
    }
    // the shots between the joins
    let mut shots = Vec::new();
    let mut from = 0usize;
    let mut join = (Join::Cut, 0u32);
    let edges: Vec<(usize, Join, u32)> = joins.into_iter().chain(std::iter::once((n.saturating_sub(1), Join::Cut, 0))).collect();
    for (at, j, f) in edges {
        let start = if from == 0 { 0.0 } else { (frames[from].t + frames[from - 1].t) / 2.0 };
        let end = if at + 1 >= n { seconds } else { (frames[at].t + frames[at + 1].t) / 2.0 };
        if end - start < 0.05 && !shots.is_empty() {
            continue;
        }
        let inside = from..at.min(motions.len());
        let (mut zoom, mut roll, mut px, mut py) = (1.0, 0.0, 0.0, 0.0);
        for m in motions.get(inside).unwrap_or_default() {
            if m.residual < cut_level {
                zoom *= m.scale;
                roll += m.roll;
                px += m.dx;
                py += m.dy;
            }
        }
        shots.push(RefShot { start, end, join: join.0, join_frames: join.1, zoom, roll, pan: (px, py) });
        join = (j, f);
        from = at + 1;
    }
    if shots.is_empty() {
        shots.push(RefShot { start: 0.0, end: seconds, zoom: 1.0, ..Default::default() });
    }
    let plain: Vec<FrameStats> = frames.iter().zip(&flashes).filter(|(_, f)| !**f).map(|(x, _)| x.clone()).collect();
    let cut_pairs: Vec<bool> = (0..resid.len()).map(|i| resid[i] >= cut_level).collect();
    let moves = moves_of(frames, motions, &cut_pairs);
    // a phone switching lenses in the middle of a fast zoom jumps from one picture to the next:
    // that is part of the move, not a cut, so the shots on either side are one
    let shots = join_across_moves(shots, &moves);
    StyleProfile { width, height, seconds, shots, colour: Colour::of(&plain), sample_rate: rate, orientation: orientation_of(frames), moves }
}

/// Merge moves a moment apart, and shots whose cut falls inside or at the edge of a move.
fn join_across_moves(shots: Vec<RefShot>, moves: &[Move]) -> Vec<RefShot> {
    let near = |t: f64| moves.iter().any(|m| t >= m.start - 0.2 && t <= m.end + 0.2);
    let mut out: Vec<RefShot> = Vec::new();
    for sh in shots {
        match out.last_mut() {
            Some(last) if sh.join == Join::Cut && near(sh.start) => {
                last.end = sh.end;
                last.zoom *= sh.zoom;
                last.roll += sh.roll;
                last.pan = (last.pan.0 + sh.pan.0, last.pan.1 + sh.pan.1);
            }
            _ => out.push(sh),
        }
    }
    out
}

/// Which way is up, from the frames where one edge clearly looks like sky.
fn orientation_of(frames: &[FrameStats]) -> f64 {
    let mut votes = [0usize; 4];
    for f in frames {
        let mut order: Vec<usize> = (0..4).collect();
        order.sort_by(|a, b| f.sky[*b].total_cmp(&f.sky[*a]));
        let (best, second) = (f.sky[order[0]], f.sky[order[1]]);
        if best > 0.55 && best - second > 0.12 {
            votes[order[0]] += 1;
        }
    }
    let total: usize = votes.iter().sum();
    let (side, n) = votes.iter().enumerate().max_by_key(|(_, n)| **n).map_or((0, 0), |(i, n)| (i, *n));
    // most frames with a clear sky agree, and they are not a handful
    if total * 4 < frames.len() || n * 3 < total * 2 {
        return 0.0;
    }
    [0.0, 90.0, 180.0, -90.0][side]
}

/// Stretches where the picture grows or shrinks fast: more than about 40% a second, adding up to
/// a sixth or more.
fn moves_of(frames: &[FrameStats], motions: &[Motion], cuts: &[bool]) -> Vec<Move> {
    let mut out: Vec<Move> = Vec::new();
    let mut run: Option<(usize, f64)> = None;
    let n = motions.len().min(frames.len().saturating_sub(1));
    for i in 0..=n {
        let fast = i < n && !cuts.get(i).copied().unwrap_or(false) && {
            let dt = (frames[i + 1].t - frames[i].t).max(1e-3);
            motions[i].scale.max(1e-3).ln().abs() / dt > 0.35
        };
        match (fast, run) {
            (true, None) => run = Some((i, motions[i].scale.max(1e-3).ln())),
            (true, Some((a, z))) if (z >= 0.0) == (motions[i].scale >= 1.0) => run = Some((a, z + motions[i].scale.max(1e-3).ln())),
            (true, Some((a, z))) => {
                push_move(&mut out, frames, a, i, z);
                run = Some((i, motions[i].scale.max(1e-3).ln()));
            }
            (false, Some((a, z))) => {
                push_move(&mut out, frames, a, i, z);
                run = None;
            }
            (false, None) => {}
        }
    }
    out
}

fn push_move(out: &mut Vec<Move>, frames: &[FrameStats], from: usize, to: usize, log_zoom: f64) {
    if log_zoom.abs() < 0.15 {
        return;
    }
    let m = Move { start: frames[from].t, end: frames[to.min(frames.len() - 1)].t, zoom: log_zoom.exp() };
    // one move in two goes (a short pause, a lens switch) is one move
    match out.last_mut() {
        Some(last) if m.start - last.end <= 0.3 && (last.zoom < 1.0) == (m.zoom < 1.0) => {
            last.end = m.end;
            last.zoom *= m.zoom;
        }
        _ => out.push(m),
    }
}

/// A colour grade: Lumetri's basic correction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Grade {
    /// Exposure, stops.
    pub exposure: f64,
    /// -100 (cool) .. 100 (warm).
    pub temperature: f64,
    /// -100 (green) .. 100 (magenta).
    pub tint: f64,
}

/// The grade, saturation (percent) and contrast (-100..100) that move footage that looks like
/// `own` toward `target`. Brightness, contrast and saturation depend on what is in the picture as
/// much as on the grade (snow is bright, a dark jacket is not), so those move halfway; the colour
/// cast (warm or cool, green or magenta) is the grade's own and moves most of the way.
pub fn grade_toward(own: &Colour, target: &Colour) -> (Grade, f64, f64) {
    let ratio = |a: f64, b: f64| if a > 0.01 { (b / a).clamp(0.2, 5.0) } else { 1.0 };
    let exposure = (0.5 * ratio(own.luma, target.luma).log2()).clamp(-0.6, 0.6);
    let temperature = ((target.warmth - own.warmth) * 250.0).clamp(-45.0, 45.0);
    let tint = (-(target.tint - own.tint) * 250.0).clamp(-30.0, 30.0);
    let saturation = (ratio(own.saturation, target.saturation).sqrt() * 100.0).clamp(60.0, 140.0);
    let contrast = ((ratio(own.contrast, target.contrast).sqrt() - 1.0) * 100.0).clamp(-25.0, 35.0);
    (Grade { exposure, temperature, tint }, saturation, contrast)
}

/// What to plan with.
#[derive(Clone, Copy, Debug)]
pub struct MatchInput<'a> {
    pub ctx: &'a VideoContext,
    /// How each shot looks at its middle, by shot id.
    pub shots: &'a BTreeMap<String, ShotLook>,
    /// Where the subject is through each shot: (media seconds, focus) in time order, by shot id.
    pub tracks: &'a BTreeMap<String, Vec<(f64, (f64, f64))>>,
    /// The footage's own colour.
    pub colour: Colour,
    /// Each clip measured as a reference is (its fast moves and which way is up), by clip index;
    /// empty when not measured.
    pub footage: &'a [StyleProfile],
}

/// What the user asked for.
#[derive(Clone, Debug, Default)]
pub struct MatchRequest {
    /// Length of the video; default the reference's (when it is long enough), else the footage's.
    pub seconds: Option<f64>,
    /// Keep the footage's own sound.
    pub keep_sound: bool,
    /// The reference's name, for the video's name.
    pub reference_name: String,
}

/// One stretch of footage to cut from: a shot, in recorded order.
#[derive(Clone, Debug)]
struct Run {
    clip: usize,
    id: String,
    start: f64,
    end: f64,
}

/// Where to hold the crop over `start..end` of a shot: the middle of where the subject was
/// (the median, so one stray guess doesn't pull the crop away), drawn a little toward the centre,
/// which is where people frame what matters.
fn steady_focus(input: &MatchInput, id: &str, start: f64, end: f64) -> (f64, f64) {
    let mut xs: Vec<f64> = Vec::new();
    let mut ys: Vec<f64> = Vec::new();
    if let Some(track) = input.tracks.get(id) {
        for (t, (x, y)) in track {
            if *t >= start - 0.05 && *t <= end + 0.05 {
                xs.push(*x);
                ys.push(*y);
            }
        }
    }
    if xs.is_empty() {
        let mid = focus_at(input, id, (start + end) / 2.0);
        xs.push(mid.0);
        ys.push(mid.1);
    }
    let median = |v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        let n = v.len();
        if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
    };
    let (x, y) = (median(&mut xs), median(&mut ys));
    (0.5 + (x - 0.5) * 0.6, 0.5 + (y - 0.5) * 0.6)
}

fn focus_at(input: &MatchInput, id: &str, t: f64) -> (f64, f64) {
    if let Some(track) = input.tracks.get(id).filter(|t| !t.is_empty()) {
        let first = track[0];
        if t <= first.0 {
            return first.1;
        }
        for w in track.windows(2) {
            let ((t0, a), (t1, b)) = (w[0], w[1]);
            if t <= t1 {
                let k = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
                return (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
            }
        }
        return track[track.len() - 1].1;
    }
    input.shots.get(id).map_or((0.5, 0.5), |l| l.focus)
}

/// Extra zoom that keeps a `fw` × `fh` frame covered when the picture turns by `deg`.
pub fn roll_cover(deg: f64, fw: f64, fh: f64) -> f64 {
    let a = deg.to_radians();
    let long = (fw / fh).max(fh / fw);
    (a.cos().abs() + a.sin().abs() * long).max(1.0)
}

/// Fastest and slowest a ramp plays the footage, percent.
const RAMP_FAST: f64 = 400.0;
const RAMP_SLOW: f64 = 40.0;

/// The parts of a piece that lines up the reference shot's fast move with the footage's: source
/// start, end and seconds in the video for the stretch before, the move and the stretch after.
/// `None` when either has no fast move, or the moves go opposite ways.
fn ramp(profile: &StyleProfile, rs: &RefShot, footage: Option<&StyleProfile>, run: &Run, len: f64) -> Option<Vec<(f64, f64, f64)>> {
    let m = profile.moves.iter().find(|m| m.start >= rs.start - 1e-6 && m.end <= rs.end + 1e-6)?;
    let fm = footage?
        .moves
        .iter()
        .filter(|f| f.start >= run.start - 1e-6 && f.end <= run.end + 1e-6 && (f.zoom < 1.0) == (m.zoom < 1.0))
        .max_by(|a, b| a.zoom.ln().abs().total_cmp(&b.zoom.ln().abs()))?;
    let k = len / rs.seconds().max(1e-6);
    let (d1, d2, d3) = ((m.start - rs.start) * k, m.seconds() * k, (rs.end - m.end) * k);
    if d2 <= 0.0 {
        return None;
    }
    // the move: all of the footage's move, as fast as the reference's (within limits)
    let mid = (fm.start + fm.end) / 2.0;
    let move_src = (fm.seconds()).clamp(d2 * RAMP_SLOW / 100.0, d2 * RAMP_FAST / 100.0);
    let (b0, b1) = ((mid - move_src / 2.0).max(run.start), (mid + move_src / 2.0).min(run.end));
    let mut parts = Vec::new();
    // before: the footage just before its move, at normal speed when there is enough, else slower
    if d1 > 0.05 {
        let avail = b0 - run.start;
        let src = avail.min(d1).max(d1 * RAMP_SLOW / 100.0).min(avail);
        if src > 0.05 {
            parts.push((b0 - src, b0, d1));
        } else {
            return None;
        }
    }
    parts.push((b0, b1, d2));
    // after: the footage just after its move, the same way
    if d3 > 0.05 {
        let avail = run.end - b1;
        let src = avail.min(d3).max(d3 * RAMP_SLOW / 100.0).min(avail);
        if src > 0.05 {
            parts.push((b1, b1 + src, d3));
        } else {
            return None;
        }
    }
    Some(parts)
}

/// Plan the footage in the reference's style. `None` when there is no usable footage.
pub fn plan_match(profile: &StyleProfile, input: &MatchInput, req: &MatchRequest) -> Option<ReelPlan> {
    let mut runs: Vec<Run> = input
        .ctx
        .clips
        .iter()
        .enumerate()
        .flat_map(|(ci, c)| c.shots.iter().map(move |s| Run { clip: ci, id: s.id.clone(), start: s.start, end: s.end }))
        .filter(|r| r.end - r.start >= MIN_PIECE)
        .collect();
    if runs.is_empty() {
        return None;
    }
    runs.sort_by(|a, b| a.clip.cmp(&b.clip).then(a.start.total_cmp(&b.start)));
    let footage: f64 = runs.iter().map(|r| r.end - r.start).sum();
    let mut notes = Vec::new();
    let wanted = match req.seconds {
        Some(s) => s,
        None if profile.seconds >= MIN_REFERENCE_SECONDS => profile.seconds,
        None => {
            notes.push(format!("The reference is only {:.1} s long, so the video keeps the footage's own length", profile.seconds));
            footage
        }
    };
    let target = wanted.min(footage).max(MIN_PIECE);
    if wanted > footage + 0.05 {
        notes.push(format!("The footage is {footage:.1} s, shorter than the {wanted:.1} s asked for, so the video is {footage:.1} s"));
    }
    // the reference's shot lengths, scaled to the target; one long take stays one long take
    let ref_total: f64 = profile.shots.iter().map(RefShot::seconds).sum::<f64>().max(1e-6);
    let k = target / ref_total;
    let mut lengths: Vec<f64> = profile.shots.iter().map(|s| s.seconds() * k).collect();
    // pieces shorter than the minimum join their neighbour
    let mut merged: Vec<(f64, usize)> = Vec::new();
    for (i, l) in lengths.drain(..).enumerate() {
        match merged.last_mut() {
            Some(last) if l < MIN_PIECE || last.0 < MIN_PIECE => last.0 += l,
            _ => merged.push((l, i)),
        }
    }
    // spread the pieces over the footage in recorded order. With at least as many shots as
    // pieces every piece starts on its own shot, spread evenly; with fewer, each piece takes the
    // stretch of footage at the same point of the video as its shot has in the reference
    let (fw, fh) = profile.frame();
    let mut pieces = Vec::new();
    let pieces_n = merged.len();
    let mut at = 0.0;
    for (pi, (len, si)) in merged.iter().enumerate() {
        let rs = &profile.shots[*si];
        let (run, start) = if runs.len() >= pieces_n {
            let r = &runs[pi * runs.len() / pieces_n];
            (r, r.start)
        } else {
            // the place in the footage, as if all its shots were laid end to end
            let mut want = at / target * footage;
            let mut found = (&runs[runs.len() - 1], runs[runs.len() - 1].start);
            for r in &runs {
                if want < r.end - r.start {
                    found = (r, r.start + want);
                    break;
                }
                want -= r.end - r.start;
            }
            found
        };
        at += len;
        // normal speed where the shot is long enough; else up to twice as fast to fill the piece
        let room = run.end - start;
        let (start, speed) = if room >= *len {
            (start, 100.0)
        } else if run.end - run.start >= *len {
            (run.end - len, 100.0)
        } else {
            (run.start, ((run.end - run.start) / len * 100.0).clamp(50.0, 100.0))
        };
        let end = (start + len * speed / 100.0).min(run.end);
        let extra = roll_cover(rs.roll.abs().min(30.0), f64::from(fw), f64::from(fh));
        let extra = if rs.roll.abs() > 1.0 { extra } else { 1.0 };
        let (z0, z1) = if rs.zoom >= 1.0 { (1.0, rs.zoom.min(2.0)) } else { ((1.0 / rs.zoom.max(0.5)).min(2.0), 1.0) };
        let held = steady_focus(input, &run.id, start, end);
        let (a, b) = (held, held);
        // a pan in the reference moves the crop the same way, as far as the footage allows
        let (pxm, pym) = (rs.pan.0.clamp(-0.3, 0.3) / 2.0, rs.pan.1.clamp(-0.3, 0.3) / 2.0);
        let from = Framing { x: (a.0 + pxm).clamp(0.0, 1.0), y: (a.1 + pym).clamp(0.0, 1.0), zoom: (z0 * extra).clamp(1.0, 3.0) };
        let to = Framing { x: (b.0 - pxm).clamp(0.0, 1.0), y: (b.1 - pym).clamp(0.0, 1.0), zoom: (z1 * extra).clamp(1.0, 3.0) };
        // a reference filmed turned (sideways, upside down) turns the footage the same way
        let turn = profile.orientation - input.footage.get(run.clip).map_or(0.0, |f| f.orientation);
        let turn = if turn > 180.0 {
            turn - 360.0
        } else if turn <= -180.0 {
            turn + 360.0
        } else {
            turn
        };
        let roll = if rs.roll.abs() > 1.0 { (turn, turn + rs.roll.clamp(-30.0, 30.0)) } else { (turn, turn) };
        let sound = req.keep_sound && input.ctx.clips.get(run.clip).is_some_and(|c| c.has_audio);
        let transition = if pi == 0 { None } else { rs.join.effect().map(str::to_string) };
        // a fast move in the reference shot lines up with the footage's own fast move: the stretch
        // before it, the move, and the stretch after it each take the reference's timing, at the
        // speed that needs (a speed ramp)
        if let Some(parts) = ramp(profile, rs, input.footage.get(run.clip), run, *len) {
            for (k, (a, b, secs)) in parts.into_iter().enumerate() {
                let speed = ((b - a) / secs * 100.0).round();
                let held = steady_focus(input, &run.id, a, b);
                let f = Framing { x: held.0, y: held.1, zoom: 1.0 };
                pieces.push(Piece {
                    source: Source::Video { clip: run.clip, start: a, end: b },
                    seconds: secs,
                    speed,
                    from: f,
                    to: f,
                    transition: if k == 0 { transition.clone() } else { None },
                    // sound sped up four times is noise: only the parts near normal speed keep it
                    sound: sound && (50.0..=150.0).contains(&speed),
                    role: format!("reference shot {}{}", si + 1, ["", " (fast move)", " (after the move)"][k.min(2)]),
                    roll: (turn, turn),
                });
            }
            continue;
        }
        pieces.push(Piece {
            source: Source::Video { clip: run.clip, start, end },
            seconds: *len,
            speed: speed.round(),
            from,
            to,
            transition,
            sound,
            role: format!("reference shot {}", si + 1),
            roll,
        });
    }
    let frames = profile.shots.iter().skip(1).map(|s| s.join_frames).filter(|f| *f > 0).max().unwrap_or(8);
    let (grade, saturation, contrast) = grade_toward(&input.colour, &profile.colour);
    notes.push("Words on the reference's picture are not read yet: add your own text if it has some".into());
    notes.push("The reference's sound is not used to time the cuts: they follow its pictures".into());
    let name = if req.reference_name.trim().is_empty() { "Matched Edit".to_string() } else { format!("Matched to {}", req.reference_name.trim()) };
    Some(ReelPlan {
        style: "reference".into(),
        name,
        pieces,
        music: None,
        footage_db: 0.0,
        captions: false,
        texts: Vec::new(),
        look: "None".into(),
        look_intensity: 0.0,
        saturation,
        contrast,
        vignette: 0.0,
        transition_frames: frames,
        notes,
        frame: Some((fw, fh)),
        grade: Some(grade),
    })
}

#[cfg(test)]
mod tests;
