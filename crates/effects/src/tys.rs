//! Ty's effects: Ty's Glow (a soft, natural light falloff) and Ty's Shake (procedural camera
//! shake), listed under Stylize and Distort.
//!
//! Ty's Glow builds its glow from a chain of Gaussian blurs, each twice as wide as the one before,
//! summed with a weight per doubling of radius. Equal weights per doubling give a tail that falls
//! off roughly like 1/r² (as light spreading from a source does), with a bright core and a long,
//! faint haze, instead of a single blur's soft lump. The bright pass, the sum and the composite
//! are done in linear light, so bright areas bloom and colours mix as light does.

use effectcraft_keyframe::Value;
use effectcraft_project::ParamUi;
use effectcraft_raster::{Image, gaussian_blur};
use rayon::prelude::*;

use crate::keying::spec;
use crate::{Buf, EffectCtx, EffectSpec, col, num, p, popup, slider};

pub fn specs() -> Vec<EffectSpec> {
    vec![
        spec(
            "ec.tys.glow",
            "Ty's Glow",
            "Stylize",
            vec![
                p("radius", "Radius", num(250.0), slider(0.0, 2000.0, 0.0, 1000.0, 1)),
                p("exposure", "Exposure", num(0.0), slider(-10.0, 10.0, -4.0, 4.0, 2)),
                p("threshold", "Threshold", num(0.0), slider(0.0, 100.0, 0.0, 100.0, 1)),
                p("thresholdSmooth", "Threshold Smoothness", num(25.0), slider(0.0, 100.0, 0.0, 100.0, 1)),
                p("falloff", "Falloff", num(50.0), slider(0.0, 100.0, 0.0, 100.0, 1)),
                p("aspect", "Aspect Ratio", num(1.0), slider(0.0, 2.0, 0.0, 2.0, 2)),
                p("chromatic", "Chromatic Spread", num(0.0), slider(0.0, 100.0, 0.0, 100.0, 1)),
                p("tint", "Tint", col(1.0, 1.0, 1.0), ParamUi::Color),
                p("tintAmount", "Tint Amount", num(0.0), slider(0.0, 100.0, 0.0, 100.0, 1)),
                p("sourceOpacity", "Source Opacity", num(100.0), slider(0.0, 100.0, 0.0, 100.0, 1)),
                p("blend", "Blend", Value::Enum(0), popup(&["Add", "Screen"])),
            ],
            tys_glow,
        ),
        spec(
            "ec.tys.shake",
            "Ty's Shake",
            "Distort",
            vec![
                p("amplitude", "Amplitude", num(20.0), slider(0.0, 2000.0, 0.0, 200.0, 1)),
                p("frequency", "Frequency", num(3.0), slider(0.0, 100.0, 0.0, 30.0, 2)),
                p("smoothness", "Smoothness", num(50.0), slider(0.0, 100.0, 0.0, 100.0, 1)),
                p("rhythm", "Rhythm", num(0.0), slider(0.0, 100.0, 0.0, 100.0, 1)),
                p("rotation", "Rotation", num(1.0), slider(0.0, 180.0, 0.0, 20.0, 2)),
                p("zoom", "Zoom", num(0.0), slider(0.0, 100.0, 0.0, 30.0, 2)),
                p("horizontal", "Horizontal", num(100.0), slider(0.0, 100.0, 0.0, 100.0, 1)),
                p("vertical", "Vertical", num(100.0), slider(0.0, 100.0, 0.0, 100.0, 1)),
                p("style", "Style", Value::Enum(0), popup(&["Smooth (Handheld)", "Jagged (Impact)"])),
                p("detail", "Detail", num(1.0), slider(1.0, 5.0, 1.0, 5.0, 0)),
                p("scaleUp", "Scale Up to Hide Edges", num(100.0), slider(100.0, 300.0, 100.0, 150.0, 1)),
                p("mirrorEdges", "Mirror Edges", Value::Bool(false), ParamUi::Checkbox),
                p("motionBlur", "Motion Blur", Value::Bool(true), ParamUi::Checkbox),
                p("seed", "Random Seed", num(0.0), slider(0.0, 10000.0, 0.0, 100.0, 0)),
            ],
            tys_shake,
        ),
    ]
}

// ---- shared ------------------------------------------------------------------------------------

/// sRGB-ish display value → linear light (a 2.2 power; values above 1 extend the curve).
fn to_linear(v: f32) -> f32 {
    if v <= 0.0 { 0.0 } else { v.powf(2.2) }
}

fn to_display(v: f32) -> f32 {
    if v <= 0.0 { 0.0 } else { v.powf(1.0 / 2.2) }
}

// ---- Ty's Glow ---------------------------------------------------------------------------------

/// Weights of the `n` octaves (smallest first). `falloff` 0.5 gives equal weight per doubling
/// (a 1/r²-like tail); lower favours the tight core, higher the wide haze. They sum to 1.
fn octave_weights(n: usize, falloff: f64, shift: f64) -> Vec<f32> {
    let slope = (falloff - 0.5) * 1.6;
    let w: Vec<f64> = (0..n).map(|j| (2f64).powf(slope * (j as f64 + shift))).collect();
    let sum: f64 = w.iter().sum::<f64>().max(1e-12);
    w.iter().map(|v| (v / sum) as f32).collect()
}

fn tys_glow(ctx: &EffectCtx, mut b: Buf) -> Buf {
    let pr = ctx.params;
    let radius = (pr.f("radius").max(0.0) * b.scale).min(4000.0);
    let gain = (2f64).powf(pr.f("exposure")) as f32;
    let thr = (pr.f("threshold") / 100.0) as f32;
    let soft = (pr.f("thresholdSmooth") / 100.0) as f32;
    let falloff = pr.f("falloff") / 100.0;
    let aspect = pr.f("aspect").clamp(0.0, 2.0);
    let chroma = pr.f("chromatic") / 100.0;
    let tint = pr.color("tint");
    let tint_k = (pr.f("tintAmount") / 100.0) as f32;
    let src_op = (pr.f("sourceOpacity") / 100.0) as f32;
    let screen = pr.e("blend") == 1;
    // Linear working space already: no conversion.
    let linear = ctx.env.working_linear;
    let lin = |v: f32| if linear { v } else { to_linear(v) };
    let disp = |v: f32| if linear { v } else { to_display(v) };

    // The widest blur's sigma and the octaves down to about a pixel.
    let sigma_max = (radius * 0.5).max(0.5);
    let n = ((sigma_max.log2().floor() as i64) + 1).clamp(1, 12) as usize;
    if radius > 0.0 && !ctx.adjustment {
        b.pad((sigma_max * 3.0).ceil() as u32 + 2);
    }

    // Bright pass, premultiplied linear light: a smooth step around the threshold on luminance.
    let mut bright = b.img.clone();
    bright.data.par_iter_mut().for_each(|px| {
        let a = px[3];
        if a <= 0.0 {
            *px = [0.0; 4];
            return;
        }
        let c = [lin(px[0] / a), lin(px[1] / a), lin(px[2] / a)];
        let l = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let lo = thr - soft * 0.5;
        let hi = thr + soft * 0.5 + 1e-4;
        let k = if thr <= 0.0 { 1.0 } else { ((l - lo) / (hi - lo)).clamp(0.0, 1.0) };
        let k = k * k * (3.0 - 2.0 * k);
        *px = [c[0] * k * a * gain, c[1] * k * a * gain, c[2] * k * a * gain, k * a];
    });

    // The octave chain: each level blurs the previous one up to the next sigma.
    let (kx, ky) = (aspect.min(1.0), (2.0 - aspect).min(1.0));
    // Chromatic Spread: red leans to the wider octaves, blue to the tighter ones.
    let weights = [octave_weights(n, falloff, chroma * 1.5), octave_weights(n, falloff, 0.0), octave_weights(n, falloff, -chroma * 1.5)];
    let sigmas: Vec<f64> = (0..n).map(|j| if radius > 0.0 { sigma_max / (2f64).powi((n - 1 - j) as i32) } else { 0.0 }).collect();
    let sum = octave_sum(bright, &sigmas, [kx, ky], &weights, PYRAMID_SIGMA);
    let glow_tint = [1.0 + (tint[0] - 1.0) * tint_k, 1.0 + (tint[1] - 1.0) * tint_k, 1.0 + (tint[2] - 1.0) * tint_k];

    b.img.data.par_iter_mut().zip(sum.par_iter()).for_each(|(o, acc)| {
        let mut g = *acc;
        for c in 0..3 {
            g[c] *= glow_tint[c];
        }
        // The source in linear light, at Source Opacity.
        let a = o[3];
        let src = if a > 0.0 { [lin(o[0] / a) * a, lin(o[1] / a) * a, lin(o[2] / a) * a] } else { [0.0; 3] };
        let sa = a * src_op;
        let ga = g[3].clamp(0.0, 1.0);
        let out_a = (sa + ga * (1.0 - sa)).clamp(0.0, 1.0);
        let mut rgb = [0.0f32; 3];
        for c in 0..3 {
            let s = src[c] * src_op;
            rgb[c] = if screen { s + g[c] - (s * g[c]).min(s.min(g[c])) } else { s + g[c] };
        }
        if out_a <= 0.0 {
            *o = [0.0; 4];
            return;
        }
        *o = [disp(rgb[0] / out_a) * out_a, disp(rgb[1] / out_a) * out_a, disp(rgb[2] / out_a) * out_a, out_a];
    });
    b
}

/// The narrowest blur, in pixels of the reduced copy, that [`octave_sum`] runs on a copy at half
/// the size again: wide enough that the halving's own softening, the box passes' rounding and
/// the scaling back up are lost in it (at 2 pixels the far haze came out a fifth too bright).
const PYRAMID_SIGMA: f64 = 3.0;

/// The weighted sum of the octave chain of `bright`: octave `j` is `bright` blurred to
/// `sigmas[j]` (times `k` per axis), weighted by `weights[0][j]` in red, `[1][j]` in green and
/// alpha and `[2][j]` in blue. Each octave blurs the one before up to its own sigma and is added
/// into the sum as it is made, so only the sum and one octave are held. An octave whose blur is
/// at least `min_sigma` pixels on a copy at half the current size is worked out on such a copy
/// (a pyramid): the wide octaves cost a fraction of a full-size blur and their memory.
fn octave_sum(bright: Image, sigmas: &[f64], k: [f64; 2], weights: &[Vec<f32>; 3], min_sigma: f64) -> Vec<[f32; 4]> {
    let (w, h) = (bright.width as usize, bright.height as usize);
    let mut sum = vec![[0.0f32; 4]; bright.data.len()];
    // The variance the chain has reached per axis, in full-size pixels squared, and the size
    // reduction of `cur` per axis (1, 2, 4, …): each axis halves on its own, so a blur along one
    // axis only (Aspect Ratio at either end) still runs on a reduced copy.
    let mut var = [0.0f64; 2];
    let mut s = [1usize; 2];
    let mut cur = bright;
    for (j, &sigma) in sigmas.iter().enumerate() {
        let target = [sigma * k[0], sigma * k[1]];
        loop {
            let hx = target[0] / (2 * s[0]) as f64 >= min_sigma && cur.width > 1;
            let hy = target[1] / (2 * s[1]) as f64 >= min_sigma && cur.height > 1;
            if !hx && !hy {
                break;
            }
            cur = half(&cur, hx, hy);
            // A 2-pixel average spreads its axis by a quarter of a (pre-halving) pixel squared.
            for (a, halved) in [hx, hy].into_iter().enumerate() {
                if halved {
                    var[a] += 0.25 * (s[a] * s[a]) as f64;
                    s[a] *= 2;
                }
            }
        }
        let step = [(target[0] * target[0] - var[0]).max(0.0).sqrt(), (target[1] * target[1] - var[1]).max(0.0).sqrt()];
        if step[0] > 0.0 || step[1] > 0.0 {
            cur = gaussian_blur(&cur, step[0] / s[0] as f64, step[1] / s[1] as f64, false);
            var = [var[0].max(target[0] * target[0]), var[1].max(target[1] * target[1])];
        }
        let (r, g, bl) = (weights[0][j], weights[1][j], weights[2][j]);
        let add = |acc: &mut [f32; 4], p: [f32; 4]| {
            acc[0] += p[0] * r;
            acc[1] += p[1] * g;
            acc[2] += p[2] * bl;
            acc[3] += p[3] * g;
        };
        if s == [1, 1] {
            sum.par_iter_mut().zip(cur.data.par_iter()).for_each(|(acc, p)| add(acc, *p));
        } else {
            let inv = [1.0 / s[0] as f64, 1.0 / s[1] as f64];
            sum.par_chunks_mut(w.max(1)).enumerate().for_each(|(y, row)| {
                let sy = (y as f64 + 0.5) * inv[1];
                for (x, acc) in row.iter_mut().enumerate() {
                    add(acc, cur.sample_bilinear_clamped((x as f64 + 0.5) * inv[0], sy));
                }
            });
        }
    }
    debug_assert_eq!(sum.len(), w * h);
    sum
}

/// `img` at half the width if `hx` and half the height if `hy` (rounded up), each pixel the
/// average of the 2 (or 2×2) it covers; a pair past the right or bottom edge repeats the edge
/// pixel.
fn half(img: &Image, hx: bool, hy: bool) -> Image {
    let (w, h) = (img.width as usize, img.height as usize);
    if w == 0 || h == 0 || (!hx && !hy) {
        return img.clone();
    }
    let (fx, fy) = (if hx { 2 } else { 1 }, if hy { 2 } else { 1 });
    let (nw, nh) = (w.div_ceil(fx), h.div_ceil(fy));
    let mut out = Image::new(nw as u32, nh as u32);
    out.data.par_chunks_mut(nw).enumerate().for_each(|(y, row)| {
        let (y0, y1) = (fy * y, (fy * y + fy - 1).min(h - 1));
        for (x, o) in row.iter_mut().enumerate() {
            let (x0, x1) = (fx * x, (fx * x + fx - 1).min(w - 1));
            let q = [img.data[y0 * w + x0], img.data[y0 * w + x1], img.data[y1 * w + x0], img.data[y1 * w + x1]];
            for c in 0..4 {
                o[c] = (q[0][c] + q[1][c] + q[2][c] + q[3][c]) * 0.25;
            }
        }
    });
    out
}

// ---- Ty's Shake --------------------------------------------------------------------------------

/// A stable pseudo-random value in -1..1 for lattice point `i` of channel `ch`.
fn lattice(i: i64, ch: u32, seed: u32) -> f64 {
    let mut x = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ ((ch as u64) << 32) ^ (seed as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    (x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
}

/// 1D noise at `t` (in cycles), in about -1..1, summed over `octaves`, each twice as fast and
/// half as strong. Smooth is gradient noise: the motion's speed changes gradually, with no
/// stop-and-go at each random point. Jagged draws straight lines between random points, for
/// impact-like jolts.
fn noise(t: f64, ch: u32, seed: u32, octaves: u32, jagged: bool) -> f64 {
    let (mut sum, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
    for o in 0..octaves.max(1) {
        let x = t * freq;
        let i = x.floor();
        let f = x - i;
        let a = lattice(i as i64, ch * 8 + o, seed);
        let b = lattice(i as i64 + 1, ch * 8 + o, seed);
        let v = if jagged {
            a + (b - a) * f
        } else {
            // Quintic fade: speed and acceleration both stay continuous.
            let k = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
            (a * f * (1.0 - k) + b * (f - 1.0) * k) * 2.0
        };
        sum += v * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}

/// One shake channel at `tt` (cycles): random noise blended toward a steady wave by `rhythm`
/// (0..1), then averaged over a window of `smooth` cycles (0..1) to round off sharp moves.
fn channel(tt: f64, ch: u32, seed: u32, oct: u32, jagged: bool, rhythm: f64, smooth: f64) -> f64 {
    let phase = lattice(0, 100 + ch, seed);
    let raw = |t: f64| noise(t, ch, seed, oct, jagged) * (1.0 - rhythm) + (std::f64::consts::TAU * (t + phase)).sin() * rhythm;
    if smooth <= 0.0 {
        return raw(tt);
    }
    // A Gaussian-weighted average over ±1.5 sigma; sigma grows with Smoothness.
    let sigma = smooth * 0.35;
    let (mut sum, mut wsum) = (0.0, 0.0);
    for k in -6..=6 {
        let d = k as f64 / 4.0 * sigma;
        let w = (-0.5 * (k as f64 / 4.0).powi(2)).exp();
        sum += raw(tt + d) * w;
        wsum += w;
    }
    sum / wsum
}

/// The shake at layer time `t`: offset (layer pixels), rotation (degrees), extra scale factor.
fn shake_at(ctx: &EffectCtx, t: f64) -> ([f64; 2], f64, f64) {
    let pr = ctx.params;
    let amp = pr.f("amplitude");
    let freq = pr.f("frequency").max(0.0);
    let seed = (pr.f("seed").max(0.0) as u32) ^ ctx.seed;
    let jagged = pr.e("style") == 1;
    let oct = pr.f("detail").round().clamp(1.0, 5.0) as u32;
    let rhythm = (pr.f("rhythm") / 100.0).clamp(0.0, 1.0);
    let smooth = (pr.f("smoothness") / 100.0).clamp(0.0, 1.0);
    let tt = t * freq;
    let c = |ch| channel(tt, ch, seed, oct, jagged, rhythm, smooth);
    let dx = c(0) * amp * pr.f("horizontal") / 100.0;
    let dy = c(1) * amp * pr.f("vertical") / 100.0;
    let rot = c(2) * pr.f("rotation");
    let zoom = 1.0 + c(3).abs() * pr.f("zoom") / 100.0;
    ([dx, dy], rot, zoom)
}

/// Reflects `v` into `lo..hi`, so content past an edge repeats as its mirror image.
fn mirror(v: f64, lo: f64, hi: f64) -> f64 {
    let len = hi - lo;
    if len <= 0.0 {
        return v;
    }
    let m = (v - lo).rem_euclid(2.0 * len);
    lo + if m > len { 2.0 * len - m } else { m }
}

fn tys_shake(ctx: &EffectCtx, mut b: Buf) -> Buf {
    let pr = ctx.params;
    let amp = pr.f("amplitude").abs() * b.scale;
    let scale_up = pr.f("scaleUp").max(100.0) / 100.0;
    if !ctx.adjustment {
        // Room for the layer to move and turn into.
        let diag = (ctx.layer_size[0].hypot(ctx.layer_size[1])) * b.scale;
        let turn = pr.f("rotation").abs().min(90.0).to_radians().sin() * diag * 0.5;
        let grow = diag * (pr.f("zoom").abs() / 100.0 + scale_up - 1.0) * 0.5;
        b.pad((amp + turn + grow).ceil() as u32 + 2);
    }
    // Motion blur: average the shake over half a frame (a 180° shutter) centred on the frame.
    let fps = if ctx.env.frame_rate > 0.0 { ctx.env.frame_rate } else { 30.0 };
    let samples: Vec<f64> = if pr.b("motionBlur") { (0..5).map(|k| ctx.time + (k as f64 / 4.0 - 0.5) * 0.5 / fps).collect() } else { vec![ctx.time] };
    let centre = b.to_px([ctx.layer_size[0] / 2.0, ctx.layer_size[1] / 2.0]);
    // Inverse mappings (output pixel → source pixel) for each sample.
    let maps: Vec<[f64; 6]> = samples
        .iter()
        .map(|t| {
            let (d, rot, zoom) = shake_at(ctx, *t);
            let s = scale_up * zoom;
            let (sn, cs) = (-rot.to_radians()).sin_cos();
            // q = c + R(-θ)·((p − c − d) / s)
            [cs / s, -sn / s, sn / s, cs / s, d[0] * b.scale, d[1] * b.scale]
        })
        .collect();
    let src = b.img.clone();
    let w = src.width as usize;
    let edges = ctx.adjustment;
    let mirrored = pr.b("mirrorEdges");
    let (lo, hi) = (b.to_px([0.0, 0.0]), b.to_px(ctx.layer_size));
    let inv_n = 1.0 / maps.len() as f32;
    b.img.data.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let (px, py) = (x as f64 + 0.5 - centre.0, y as f64 + 0.5 - centre.1);
            let mut acc = [0.0f32; 4];
            for m in &maps {
                let (rx, ry) = (px - m[4], py - m[5]);
                let mut qx = centre.0 + m[0] * rx + m[1] * ry;
                let mut qy = centre.1 + m[2] * rx + m[3] * ry;
                if mirrored {
                    qx = mirror(qx, lo.0 + 0.5, hi.0 - 0.5);
                    qy = mirror(qy, lo.1 + 0.5, hi.1 - 0.5);
                }
                let s = if edges { src.sample_bilinear_clamped(qx, qy) } else { src.sample_bilinear(qx, qy) };
                for c in 0..4 {
                    acc[c] += s[c];
                }
            }
            *o = acc.map(|v| v * inv_n);
        }
    });
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_octaves_on_reduced_copies_look_like_full_size_ones() {
        // A bright square on black, glowed with wide octaves at full size and on a pyramid.
        let (w, h) = (160u32, 120u32);
        let mut img = Image::new(w, h);
        for y in 50..70 {
            for x in 70..90 {
                img.set(x, y, [4.0, 2.0, 1.0, 1.0]);
            }
        }
        let sigmas = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0];
        let weights = [octave_weights(6, 0.5, 0.3), octave_weights(6, 0.5, 0.0), octave_weights(6, 0.5, -0.3)];
        let full = octave_sum(img.clone(), &sigmas, [1.0, 0.7], &weights, f64::INFINITY);
        let pyr = octave_sum(img, &sigmas, [1.0, 0.7], &weights, PYRAMID_SIGMA);
        let peak = full.iter().map(|p| p[0]).fold(0.0f32, f32::max);
        let worst = full.iter().zip(&pyr).flat_map(|(a, b)| (0..4).map(move |c| (a[c] - b[c]).abs())).fold(0.0f32, f32::max);
        assert!(worst < peak * 0.03, "the pyramid glow strays {worst} from the full-size one (peak {peak})");
        // The far haze is still there, not cut by the reduction.
        let far = (60 * w + 20) as usize;
        assert!(pyr[far][3] > 0.0 && (pyr[far][3] - full[far][3]).abs() < full[far][3] * 0.15);
    }

    #[test]
    fn a_one_axis_pyramid_glow_stays_on_its_axis_and_looks_the_same() {
        // Aspect Ratio at an end: the blur runs along x only, and must stay out of y.
        let (w, h) = (200u32, 40u32);
        let mut img = Image::new(w, h);
        for y in 18..22 {
            for x in 95..105 {
                img.set(x, y, [3.0, 3.0, 3.0, 1.0]);
            }
        }
        let sigmas = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0];
        let weights = [octave_weights(6, 0.5, 0.0), octave_weights(6, 0.5, 0.0), octave_weights(6, 0.5, 0.0)];
        let full = octave_sum(img.clone(), &sigmas, [1.0, 0.0], &weights, f64::INFINITY);
        let pyr = octave_sum(img, &sigmas, [1.0, 0.0], &weights, PYRAMID_SIGMA);
        let peak = full.iter().map(|p| p[3]).fold(0.0f32, f32::max);
        let worst = full.iter().zip(&pyr).map(|(a, b)| (a[3] - b[3]).abs()).fold(0.0f32, f32::max);
        assert!(worst < peak * 0.03, "the one-axis pyramid glow strays {worst} (peak {peak})");
        // Rows away from the bright band stay dark: nothing leaked into y.
        assert!(pyr[(5 * w + 100) as usize][3] < peak * 1e-3);
    }

    #[test]
    fn octave_weights_sum_to_one_and_falloff_moves_them() {
        let even = octave_weights(6, 0.5, 0.0);
        assert!((even.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!((even[0] - even[5]).abs() < 1e-6, "0.5 weighs every doubling alike");
        let haze = octave_weights(6, 0.9, 0.0);
        assert!(haze[5] > haze[0], "a high falloff favours the wide octaves");
    }

    #[test]
    fn smoothness_calms_the_shake() {
        // The biggest frame-to-frame jump falls as Smoothness rises.
        let jump = |smooth: f64| {
            (0..400)
                .map(|i| (channel((i + 1) as f64 * 0.1, 0, 3, 2, true, 0.0, smooth) - channel(i as f64 * 0.1, 0, 3, 2, true, 0.0, smooth)).abs())
                .fold(0.0, f64::max)
        };
        assert!(jump(1.0) < jump(0.0) * 0.8, "{} vs {}", jump(1.0), jump(0.0));
    }

    #[test]
    fn mirror_reflects_into_range() {
        for v in [-7.3, -0.2, 3.0, 9.9, 25.4] {
            let m = mirror(v, 0.0, 10.0);
            assert!((0.0..=10.0).contains(&m), "{v} -> {m}");
        }
    }

    #[test]
    fn shake_noise_is_bounded_and_moves() {
        let vals: Vec<f64> = (0..200).map(|i| noise(i as f64 * 0.137, 0, 7, 3, false)).collect();
        assert!(vals.iter().all(|v| v.abs() <= 1.0));
        assert!(vals.iter().cloned().fold(f64::MIN, f64::max) - vals.iter().cloned().fold(f64::MAX, f64::min) > 0.5);
    }
}
