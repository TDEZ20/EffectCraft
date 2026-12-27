//! Working-size cap: a frame larger than the cap is segmented on a copy reduced by a whole factor,
//! and its matte is scaled back up to the frame's grid, with the strokes stamped on at full size.
//! A 4K frame costs a quarter of the time and memory in Standard; Best keeps 4K at full size.

use effectcraft_raster::Image;
use rayon::prelude::*;

use super::{FrameSeg, HARD_BG, HARD_FG, Prior, SegOpts, Stroke, StrokeKind, resolve};

/// Longest side segmented without reduction (Standard, Best).
const MAX_SIDE: usize = 2048;
const MAX_SIDE_BEST: usize = 4096;

/// The reduction factor for a `w`×`h` frame (1: none).
pub(super) fn factor(w: usize, h: usize, opts: &SegOpts) -> usize {
    let cap = if opts.best { MAX_SIDE_BEST } else { MAX_SIDE };
    w.max(h).div_ceil(cap).max(1)
}

/// The settings on the reduced copy: everything is in layer pixels times `scale`.
pub(super) fn opts(opts: &SegOpts, k: usize) -> SegOpts {
    SegOpts { scale: opts.scale / k as f64, ..*opts }
}

/// Box average of `k`×`k` blocks of a `w`-wide plane, with `f` folding a block into one value.
fn reduce<T: Copy + Send + Sync, U: Send>(src: &[T], w: usize, h: usize, k: usize, f: impl Fn(&mut dyn Iterator<Item = T>) -> U + Sync) -> Vec<U> {
    let (cw, ch) = (w.div_ceil(k), h.div_ceil(k));
    (0..cw * ch)
        .into_par_iter()
        .map(|i| {
            let (cx, cy) = (i % cw, i / cw);
            let mut it =
                (cy * k..((cy + 1) * k).min(h)).flat_map(|y| (cx * k..((cx + 1) * k).min(w)).map(move |x| y * w + x)).filter_map(|j| src.get(j).copied());
            f(&mut it)
        })
        .collect()
}

fn mean(it: &mut dyn Iterator<Item = f32>) -> f32 {
    let (s, n) = it.fold((0.0, 0.0f32), |(s, n), v| (s + v, n + 1.0));
    if n > 0.0 { s / n } else { 0.0 }
}

fn any(it: &mut dyn Iterator<Item = u8>) -> u8 {
    it.fold(0, |a, v| a.max(v))
}

pub(super) fn image(img: &Image, k: usize) -> Image {
    let (w, h) = (img.width as usize, img.height as usize);
    let data = reduce(&img.data, w, h, k, |it| {
        let (mut s, mut n) = ([0.0f32; 4], 0.0f32);
        for p in it {
            for (a, b) in s.iter_mut().zip(p) {
                *a += b;
            }
            n += 1.0;
        }
        s.map(|v| v / n.max(1.0))
    });
    Image { width: w.div_ceil(k) as u32, height: h.div_ceil(k) as u32, data }
}

/// A probability (or soft matte) plane.
pub(super) fn soft(v: &[f32], w: usize, h: usize, k: usize) -> Vec<f32> {
    reduce(v, w, h, k, mean)
}

pub(super) fn prior_of(p: Option<&Prior>, w: usize, h: usize, k: usize) -> Option<Prior> {
    let p = p.filter(|p| p.soft.len() == w * h)?;
    Some(Prior { soft: soft(&p.soft, w, h, k), fg: p.fg.clone(), bg: p.bg.clone(), refine: reduce(&p.refine, w, h, k, any), weight: p.weight })
}

pub(super) fn seg(s: &FrameSeg, k: usize) -> FrameSeg {
    let (w, h) = (s.w, s.h);
    let matte = reduce(&s.matte, w, h, k, |it| (mean(&mut it.map(|v| (v != 0) as u8 as f32)) >= 0.5) as u8);
    FrameSeg { w: w.div_ceil(k), h: h.div_ceil(k), matte, refine: reduce(&s.refine, w, h, k, any), fg: s.fg.clone(), bg: s.bg.clone() }
}

/// The reduced segmentation `s` on the full `w`×`h` grid: the matte bilinearly (so edges stay
/// smooth, not blocky), the Refine Edge band by nearest, then the strokes at full size (they
/// are hard constraints, so they win as they would have on the full frame).
pub(super) fn grow(s: FrameSeg, w: usize, h: usize, strokes: &[&Stroke], full: &SegOpts) -> FrameSeg {
    if s.w == 0 || s.h == 0 || s.matte.len() != s.w * s.h {
        return FrameSeg::empty(w, h);
    }
    let (sx, sy) = (s.w as f64 / w as f64, s.h as f64 / h as f64);
    let at = |x: isize, y: isize| s.matte[(y.clamp(0, s.h as isize - 1) as usize) * s.w + x.clamp(0, s.w as isize - 1) as usize] as f64;
    let hard = resolve(strokes, StrokeKind::Fg, StrokeKind::Bg, full.scale, w, h);
    let painted = resolve(strokes, StrokeKind::Refine, StrokeKind::RefineErase, full.scale, w, h);
    let px: Vec<(u8, u8)> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (fx, fy) = (((i % w) as f64 + 0.5) * sx - 0.5, ((i / w) as f64 + 0.5) * sy - 0.5);
            let (x0, y0) = (fx.floor(), fy.floor());
            let (tx, ty) = (fx - x0, fy - y0);
            let (x0, y0) = (x0 as isize, y0 as isize);
            let top = at(x0, y0) * (1.0 - tx) + at(x0 + 1, y0) * tx;
            let bottom = at(x0, y0 + 1) * (1.0 - tx) + at(x0 + 1, y0 + 1) * tx;
            let m = match hard[i] {
                HARD_FG => 1,
                HARD_BG => 0,
                _ => ((top * (1.0 - ty) + bottom * ty) >= 0.5) as u8,
            };
            let (nx, ny) = (((fx + 0.5).max(0.0) as usize).min(s.w - 1), ((fy + 0.5).max(0.0) as usize).min(s.h - 1));
            let r = match painted[i] {
                super::ON => 1,
                super::OFF => 0,
                _ => s.refine.get(ny * s.w + nx).copied().unwrap_or(0),
            };
            (m, r)
        })
        .collect();
    FrameSeg { w, h, matte: px.iter().map(|p| p.0).collect(), refine: px.iter().map(|p| p.1).collect(), fg: s.fg, bg: s.bg }
}
