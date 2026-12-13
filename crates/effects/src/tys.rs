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
                p("amplitude", "Amplitude", num(25.0), slider(0.0, 2000.0, 0.0, 200.0, 1)),
                p("frequency", "Frequency", num(6.0), slider(0.0, 100.0, 0.0, 30.0, 2)),
                p("rotation", "Rotation", num(2.0), slider(0.0, 180.0, 0.0, 20.0, 2)),
                p("zoom", "Zoom", num(0.0), slider(0.0, 100.0, 0.0, 30.0, 2)),
                p("horizontal", "Horizontal", num(100.0), slider(0.0, 100.0, 0.0, 100.0, 1)),
                p("vertical", "Vertical", num(100.0), slider(0.0, 100.0, 0.0, 100.0, 1)),
                p("style", "Style", Value::Enum(0), popup(&["Smooth (Handheld)", "Jagged (Impact)"])),
                p("detail", "Detail", num(2.0), slider(1.0, 5.0, 1.0, 5.0, 0)),
                p("scaleUp", "Scale Up to Hide Edges", num(100.0), slider(100.0, 300.0, 100.0, 150.0, 1)),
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
    let mut levels: Vec<Image> = Vec::with_capacity(n);
    let mut prev_sigma = 0.0f64;
    let mut cur = bright;
    for j in 0..n {
        let sigma = sigma_max / (2f64).powi((n - 1 - j) as i32);
        let step = (sigma * sigma - prev_sigma * prev_sigma).max(0.0).sqrt();
        cur = if radius > 0.0 { gaussian_blur(&cur, step * kx, step * ky, false) } else { cur };
        prev_sigma = sigma;
        levels.push(cur.clone());
    }
    // Chromatic Spread: red leans to the wider octaves, blue to the tighter ones.
    let wr = octave_weights(n, falloff, chroma * 1.5);
    let wg = octave_weights(n, falloff, 0.0);
    let wb = octave_weights(n, falloff, -chroma * 1.5);
    let glow_tint = [1.0 + (tint[0] - 1.0) * tint_k, 1.0 + (tint[1] - 1.0) * tint_k, 1.0 + (tint[2] - 1.0) * tint_k];

    b.img.data.par_iter_mut().enumerate().for_each(|(i, o)| {
        let mut g = [0.0f32; 4];
        for (j, lv) in levels.iter().enumerate() {
            let s = lv.data[i];
            g[0] += s[0] * wr[j];
            g[1] += s[1] * wg[j];
            g[2] += s[2] * wb[j];
            g[3] += s[3] * wg[j];
        }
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

// ---- Ty's Shake --------------------------------------------------------------------------------

/// A stable pseudo-random value in -1..1 for lattice point `i` of channel `ch`.
fn lattice(i: i64, ch: u32, seed: u32) -> f64 {
    let mut x = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ ((ch as u64) << 32) ^ (seed as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    (x >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
}

/// 1D noise at `t` (in cycles): smooth (eased between random values) or jagged (straight lines,
/// for impact-like jolts), summed over `octaves`, each twice as fast and half as strong.
fn noise(t: f64, ch: u32, seed: u32, octaves: u32, jagged: bool) -> f64 {
    let (mut sum, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
    for o in 0..octaves.max(1) {
        let x = t * freq;
        let i = x.floor();
        let f = x - i;
        let k = if jagged { f } else { f * f * (3.0 - 2.0 * f) };
        let a = lattice(i as i64, ch * 8 + o, seed);
        let b = lattice(i as i64 + 1, ch * 8 + o, seed);
        sum += (a + (b - a) * k) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.0;
    }
    sum / norm
}

/// The shake at layer time `t`: offset (layer pixels), rotation (degrees), extra scale factor.
fn shake_at(ctx: &EffectCtx, t: f64) -> ([f64; 2], f64, f64) {
    let pr = ctx.params;
    let amp = pr.f("amplitude");
    let freq = pr.f("frequency").max(0.0);
    let seed = (pr.f("seed").max(0.0) as u32) ^ ctx.seed;
    let jagged = pr.e("style") == 1;
    let oct = pr.f("detail").round().clamp(1.0, 5.0) as u32;
    let tt = t * freq;
    let dx = noise(tt, 0, seed, oct, jagged) * amp * pr.f("horizontal") / 100.0;
    let dy = noise(tt, 1, seed, oct, jagged) * amp * pr.f("vertical") / 100.0;
    let rot = noise(tt, 2, seed, oct, jagged) * pr.f("rotation");
    let zoom = 1.0 + noise(tt, 3, seed, oct, jagged).abs() * pr.f("zoom") / 100.0;
    ([dx, dy], rot, zoom)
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
    // Motion blur: average the shake over half a frame (a 180° shutter).
    let fps = if ctx.env.frame_rate > 0.0 { ctx.env.frame_rate } else { 30.0 };
    let samples: Vec<f64> = if pr.b("motionBlur") { (0..5).map(|k| ctx.time + k as f64 / 4.0 * 0.5 / fps).collect() } else { vec![ctx.time] };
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
    let inv_n = 1.0 / maps.len() as f32;
    b.img.data.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
        for (x, o) in row.iter_mut().enumerate() {
            let (px, py) = (x as f64 + 0.5 - centre.0, y as f64 + 0.5 - centre.1);
            let mut acc = [0.0f32; 4];
            for m in &maps {
                let (rx, ry) = (px - m[4], py - m[5]);
                let qx = centre.0 + m[0] * rx + m[1] * ry;
                let qy = centre.1 + m[2] * rx + m[3] * ry;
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
    fn octave_weights_sum_to_one_and_falloff_moves_them() {
        let even = octave_weights(6, 0.5, 0.0);
        assert!((even.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!((even[0] - even[5]).abs() < 1e-6, "0.5 weighs every doubling alike");
        let haze = octave_weights(6, 0.9, 0.0);
        assert!(haze[5] > haze[0], "a high falloff favours the wide octaves");
    }

    #[test]
    fn shake_noise_is_bounded_and_moves() {
        let vals: Vec<f64> = (0..200).map(|i| noise(i as f64 * 0.137, 0, 7, 3, false)).collect();
        assert!(vals.iter().all(|v| v.abs() <= 1.0));
        assert!(vals.iter().cloned().fold(f64::MIN, f64::max) - vals.iter().cloned().fold(f64::MAX, f64::min) > 0.5);
    }
}
