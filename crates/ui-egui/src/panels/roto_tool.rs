//! Roto Brush and Refine Edge tools in the Layer panel: green foreground strokes, Alt/Option red
//! background strokes, Refine Edge strokes along soft edges; the matte overlay (Alpha Boundary in
//! pink, Alpha, Alpha Overlay), the segmentation span bar and the Freeze button.

use effectcraft_engine::effects::roto as fx;
use effectcraft_engine::project::{Comp, Layer};
use effectcraft_engine::render::{EvalCtx, RenderOpts, Renderer};
use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::json;

use crate::i18n::{tr, tr_args};
use crate::theme::Tokens;
use crate::{EffectcraftApp, widgets};

/// Position of the layer's first Roto Brush & Refine Edge effect.
pub fn roto_index(layer: &Layer) -> Option<usize> {
    layer.effects()?.groups().position(|g| matches!(&g.kind, effectcraft_engine::project::GroupKind::Effect { effect } if effect == fx::ID))
}

fn roto_group(layer: &Layer) -> Option<&effectcraft_engine::project::PropGroup> {
    layer.effects()?.groups().nth(roto_index(layer)?)
}

/// The colour of object `o`'s outline: object 0 keeps the chosen boundary colour, the others cycle through a palette.
pub fn object_color(o: u32, base: [f64; 3]) -> Color32 {
    const PALETTE: [[u8; 3]; 8] =
        [[60, 200, 255], [255, 170, 40], [150, 230, 60], [180, 110, 255], [255, 225, 60], [40, 210, 170], [255, 90, 80], [90, 130, 255]];
    if o == 0 {
        return c32(base, 255);
    }
    let [r, g, b] = PALETTE[(o as usize - 1) % PALETTE.len()];
    Color32::from_rgb(r, g, b)
}

/// Sample the layer-grid matte at each input pixel centre, including cropping and preview scale.
fn object_mask_in_input(seg: &fx::FrameSeg, inp: &effectcraft_engine::effects::Buf) -> Vec<bool> {
    let width = inp.img.width as usize;
    if width == 0 || !inp.scale.is_finite() || inp.scale <= 0.0 || inp.offset.iter().any(|v| !v.is_finite()) {
        return vec![false; inp.img.data.len()];
    }
    inp.img
        .data
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let x = ((i % width) as f64 + 0.5 - inp.offset[0]) / inp.scale;
            let y = ((i / width) as f64 + 0.5 - inp.offset[1]) / inp.scale;
            if x < 0.0 || y < 0.0 || x >= seg.w as f64 || y >= seg.h as f64 {
                return false;
            }
            (y.floor() as usize)
                .checked_mul(seg.w)
                .and_then(|row| row.checked_add(x.floor() as usize))
                .and_then(|index| seg.matte.get(index))
                .is_some_and(|m| *m != 0)
        })
        .collect()
}

/// A stroke being drawn.
#[derive(Clone, Debug)]
struct Drag {
    layer: u64,
    kind: &'static str,
    points: Vec<[f64; 2]>,
}

#[derive(Clone)]
struct Overlay {
    key: OverlayKey,
    tex: egui::TextureHandle,
    rect: [f64; 4],
}

fn c32(c: [f64; 3], a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8, a)
}

/// Draw the matte overlay of the Roto Brush on `layer` (the panel shows the effect's input).
pub fn draw_overlay(app: &mut EffectcraftApp, ctx: &egui::Context, painter: &egui::Painter, layer: &Layer, scale: f64, to_screen: &dyn Fn([f64; 2]) -> Pos2) {
    let Some(idx) = roto_index(layer) else { return };
    let o = app.session.state.roto.clone();
    if o.view == "none" {
        return;
    }
    let Some(cid) = app.session.active_comp_id() else { return };
    let time = app.session.time();
    let key = (
        app.session.revision,
        layer.id.0,
        time.0,
        (scale * 1000.0) as u32,
        format!("{}{:?}{:?}{}", o.view, o.overlay_color, o.boundary_color, o.overlay_opacity),
    );
    let id = egui::Id::unique("roto-overlay");
    let job_id = egui::Id::unique("roto-overlay-job");
    let failed_id = egui::Id::unique("roto-overlay-failed");
    let cached: Option<Overlay> = ctx.data(|d| d.get_temp(id));
    // The overlay renders the layer through its Roto Brush, which can mean segmenting many frames:
    // that runs on a worker so scrubbing never waits for it. One job at a time; while it runs the
    // last overlay of this layer stays up, and the newest frame is asked for once it is done.
    let job: Option<OverlayJob> = ctx.data(|d| d.get_temp(job_id));
    let done = job.as_ref().and_then(|j| j.result.lock().ok().and_then(|mut r| r.take()));
    let mut cached = cached;
    if let Some((jkey, built)) = done {
        ctx.data_mut(|d| d.remove::<OverlayJob>(job_id));
        if let Some((img, rect)) = built {
            let tex = crate::frames::load_fitted(ctx, "roto-overlay", img, egui::TextureOptions::NEAREST);
            let c = Overlay { key: jkey, tex, rect };
            ctx.data_mut(|d| d.insert_temp(id, c.clone()));
            cached = Some(c);
        } else {
            // Nothing to show for this key: remember it, so the same work is not started again
            // on every repaint (an edit, a new frame or new view options make a new key).
            ctx.data_mut(|d| d.insert_temp(failed_id, jkey));
        }
    }
    let busy = ctx.data(|d| d.get_temp::<OverlayJob>(job_id)).is_some();
    let failed = ctx.data(|d| d.get_temp::<OverlayKey>(failed_id)).is_some_and(|k| k == key);
    if !failed && cached.as_ref().is_none_or(|c| c.key != key) {
        if !busy {
            let result = std::sync::Arc::new(std::sync::Mutex::new(None));
            ctx.data_mut(|d| d.insert_temp(job_id, OverlayJob { result: result.clone() }));
            let w = OverlayWork {
                project: app.session.project.clone(),
                footage: app.session.footage.clone(),
                expr: app.session.expr.clone(),
                cache: app.session.layer_cache.clone(),
                cid,
                layer: layer.id,
                time,
                idx,
                scale,
                opts: o.clone(),
            };
            let repaint = ctx.clone();
            let k = key.clone();
            rayon::spawn(move || {
                let built = w.build();
                if let Ok(mut r) = result.lock() {
                    *r = Some((k, built));
                }
                repaint.request_repaint();
            });
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
    }
    // The current overlay, or the last one of this layer while the current one is worked out.
    if let Some(ov) = cached.filter(|c| c.key.1 == layer.id.0) {
        let r = Rect::from_min_max(to_screen([ov.rect[0], ov.rect[1]]), to_screen([ov.rect[2], ov.rect[3]]));
        painter.image(ov.tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

/// Whether a matte overlay is being worked out on a worker (it shows on a later frame).
pub fn overlay_busy(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<OverlayJob>(egui::Id::unique("roto-overlay-job"))).is_some()
}

/// The overlay worked out on a worker: (key, (image, layer-space rect)) once done.
#[derive(Clone)]
struct OverlayJob {
    result: std::sync::Arc<std::sync::Mutex<Option<OverlayDone>>>,
}

/// A finished overlay job: its key and, unless the layer was gone, the image and its rectangle.
type OverlayDone = (OverlayKey, Option<(egui::ColorImage, [f64; 4])>);

type OverlayKey = (u64, u64, i64, u32, String);

/// What an overlay job needs, owned so it can run on a worker.
struct OverlayWork {
    project: std::sync::Arc<effectcraft_engine::project::Project>,
    footage: std::sync::Arc<dyn effectcraft_engine::render::FootageSource>,
    expr: Option<std::sync::Arc<dyn effectcraft_engine::render::ExprHost>>,
    cache: std::sync::Arc<effectcraft_engine::render::LayerCache>,
    cid: effectcraft_engine::project::ItemId,
    layer: effectcraft_engine::project::LayerId,
    time: effectcraft_engine::time::Tick,
    idx: usize,
    scale: f64,
    opts: effectcraft_engine::roto::RotoOptions,
}

impl OverlayWork {
    /// The overlay image (Alpha Boundary, Alpha or Alpha Overlay) and its layer-space rectangle.
    fn build(&self) -> Option<(egui::ColorImage, [f64; 4])> {
        let o = &self.opts;
        let (scale, time, idx) = (self.scale, self.time, self.idx);
        let comp = self.project.comp(self.cid)?;
        let layer = comp.layer(self.layer)?;
        let ectx = EvalCtx {
            project: &self.project,
            comp_id: self.cid,
            comp,
            time,
            expr: self.expr.as_deref(),
            footage: None,
            property_overrides: &[],
            media_overrides: &[],
            reads: None,
        };
        let mut r = Renderer::new(&self.project, &*self.footage, RenderOpts { scale, ..Default::default() });
        r.expr = self.expr.as_deref();
        r.cache = Some(&self.cache);
        let (Some(inp), Some(out)) = (r.layer_input(&ectx, layer, idx), r.layer_input(&ectx, layer, idx + 1)) else { return None };
        let (w, h) = (inp.img.width as usize, inp.img.height as usize);
        let a_at = |x: i64, y: i64| -> f32 {
            // Output pixel at the same layer point.
            let lx = (x as f64 + 0.5 - inp.offset[0]) / inp.scale;
            let ly = (y as f64 + 0.5 - inp.offset[1]) / inp.scale;
            let (ox, oy) = out.to_px([lx, ly]);
            out.img.get(ox.floor() as i64, oy.floor() as i64)[3]
        };
        let alpha: Vec<f32> = (0..w * h).map(|i| a_at((i % w) as i64, (i / w) as i64)).collect();
        let inside = |x: i64, y: i64| x >= 0 && y >= 0 && x < w as i64 && y < h as i64 && alpha[y as usize * w + x as usize] >= 0.5;
        let mut px = vec![Color32::TRANSPARENT; w * h];
        // With several objects the boundary view outlines each in its own colour.
        let per_object: Vec<(Color32, Vec<bool>)> = match (o.view.as_str(), roto_group(layer)) {
            ("alphaBoundary", Some(g)) => {
                let params = effectcraft_engine::effects::flatten_params(g, &mut |p| p.value.clone());
                let size = effectcraft_engine::roto::layer_size(&self.project, comp, layer);
                let f = fx::frame_of(layer.layer_time(time).seconds(), comp.frame_rate.as_f64());
                fx::object_mattes(&params, size, comp.frame_rate.as_f64(), f)
                    .into_iter()
                    .map(|(obj, seg)| (object_color(obj, o.boundary_color), object_mask_in_input(&seg, &inp)))
                    .collect()
            }
            _ => vec![],
        };
        let bc = c32(o.boundary_color, 255);
        let oc = c32(o.overlay_color, (o.overlay_opacity / 100.0 * 255.0).clamp(0.0, 255.0) as u8);
        // View Search Region: the band around the boundary (yellow).
        let search = roto_group(layer).filter(|g| g.prop("rotoBrushPropagation/viewSearchRegion").is_some_and(|p| p.value.as_bool())).map(|g| {
            let r = g.prop("rotoBrushPropagation/searchRadius").map(|p| p.value.as_f64()).unwrap_or(15.0) * scale;
            let bin: Vec<u8> = alpha.iter().map(|a| (*a >= 0.5) as u8).collect();
            let sd = effectcraft_engine::track::roto::matting::signed_distance(&bin, w, h);
            (sd, r as f32)
        });
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let i = y as usize * w + x as usize;
                let a = alpha[i];
                px[i] = match o.view.as_str() {
                    "alpha" => {
                        let v = (a.clamp(0.0, 1.0) * 255.0) as u8;
                        Color32::from_rgb(v, v, v)
                    }
                    "alphaOverlay" if a < 0.5 => oc,
                    "alphaOverlay" => Color32::TRANSPARENT,
                    _ => {
                        let me = a >= 0.5;
                        let edge = me && [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| !inside(x + dx, y + dy));
                        if per_object.is_empty() {
                            if edge { bc } else { Color32::TRANSPARENT }
                        } else {
                            // the outline of every object whose own matte has an edge here
                            let inside_of = |m: &Vec<bool>, x: i64, y: i64| {
                                x >= 0
                                    && y >= 0
                                    && x < w as i64
                                    && y < h as i64
                                    && (y as usize)
                                        .checked_mul(w)
                                        .and_then(|row| row.checked_add(x as usize))
                                        .and_then(|index| m.get(index))
                                        .copied()
                                        .unwrap_or(false)
                            };
                            per_object
                                .iter()
                                .rev()
                                .find(|(_, m)| inside_of(m, x, y) && [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| !inside_of(m, x + dx, y + dy)))
                                .map_or(Color32::TRANSPARENT, |(c, _)| *c)
                        }
                    }
                };
                if let Some((sd, r)) = &search {
                    let d = sd[i].abs();
                    if (d - r).abs() < 0.75 {
                        px[i] = Color32::from_rgb(255, 220, 0);
                    }
                }
            }
        }
        let img = egui::ColorImage { size: [w, h], pixels: px, source_size: egui::Vec2::new(w as f32, h as f32) };
        let x0 = -inp.offset[0] / inp.scale;
        let y0 = -inp.offset[1] / inp.scale;
        let rect = [x0, y0, x0 + w as f64 / inp.scale, y0 + h as f64 / inp.scale];
        Some((img, rect))
    }
}

/// The layer <-> screen mappings [`interact`] works with.
pub struct LayerXform<'a> {
    pub to_screen: &'a dyn Fn([f64; 2]) -> Pos2,
    pub to_layer: &'a dyn Fn(Pos2) -> [f64; 2],
}

/// Pointer handling for the Roto Brush / Refine Edge tools. Returns true when it handled input.
pub fn interact(app: &mut EffectcraftApp, ui: &mut egui::Ui, painter: &egui::Painter, area: Rect, layer: &Layer, zoom: f64, xf: LayerXform) -> bool {
    let LayerXform { to_screen, to_layer } = xf;
    let ctx = ui.ctx().clone();
    let mods = ui.input(|i| i.modifiers);
    let Some(kind) = app.ui.tool.roto_kind(mods.alt) else { return false };
    let resp = ui.interact(area, egui::Id::unique("layer-panel-roto"), Sense::click_and_drag());
    let o = app.session.state.roto.clone();
    let refine = kind.starts_with("refine");
    let dia = if refine { o.refine_diameter } else { o.diameter };
    let col = match kind {
        "fg" => Color32::from_rgb(40, 220, 60),
        "bg" => Color32::from_rgb(235, 50, 40),
        "refine" => Color32::from_rgb(110, 200, 255),
        _ => Color32::from_rgb(255, 160, 60),
    };
    if let Some(hp) = resp.hover_pos() {
        let lp = to_layer(hp);
        app.pointer_comp = Some([lp[0] as f32, lp[1] as f32]);
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        let r = (dia * 0.5 * zoom) as f32;
        painter.circle_stroke(hp, r, Stroke::new(1.5, col));
        let sign = if kind == "bg" || kind == "refineErase" { "−" } else { "+" };
        painter.text(hp, Align2::CENTER_CENTER, sign, Tokens::semibold(12.0), col);
    }
    // ⌘/Ctrl-drag resizes the brush (After Effects): the circle stays at the press point and its
    // edge follows the pointer. No stroke is painted.
    let rid = egui::Id::unique("layer-panel-roto-resize");
    if resp.drag_started()
        && mods.command
        && let Some(pos) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos())
    {
        ctx.data_mut(|d| d.insert_temp(rid, pos));
    }
    if let Some(origin) = ctx.data(|d| d.get_temp::<Pos2>(rid)) {
        if let Some(pos) = resp.interact_pointer_pos()
            && zoom > 0.0
        {
            let dia = (2.0 * f64::from(origin.distance(pos)) / zoom).clamp(1.0, 5000.0).round();
            let key = if refine { "refineDiameter" } else { "diameter" };
            if let Err(e) = app.session.execute("roto.options", json!({key: dia})) {
                app.ui.status = e.to_string();
            }
            painter.circle_stroke(origin, (dia * 0.5 * zoom) as f32, Stroke::new(1.5, col));
            painter.text(origin + vec2(0.0, -14.0), Align2::CENTER_BOTTOM, format!("{dia:.0} px"), Tokens::ui(11.0), col);
        }
        if resp.drag_stopped() || !resp.dragged() {
            ctx.data_mut(|d| d.remove::<Pos2>(rid));
        }
        return true;
    }
    let did = egui::Id::unique("layer-panel-roto-drag");
    if resp.drag_started()
        && let Some(pos) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos())
    {
        ctx.data_mut(|d| d.insert_temp(did, Drag { layer: layer.id.0, kind, points: vec![to_layer(pos)] }));
    }
    if let Some(mut d) = ctx.data(|d| d.get_temp::<Drag>(did)) {
        if let Some(pos) = resp.interact_pointer_pos() {
            let lp = to_layer(pos);
            let last = d.points.last().copied().unwrap_or(lp);
            if (lp[0] - last[0]).hypot(lp[1] - last[1]) * zoom >= 1.5 {
                d.points.push(lp);
                ctx.data_mut(|dd| dd.insert_temp(did, d.clone()));
            }
        }
        let width = ((dia * zoom) as f32).max(1.0);
        let pts: Vec<Pos2> = d.points.iter().map(|q| to_screen(*q)).collect();
        let c = col.gamma_multiply(0.6);
        if pts.len() == 1 {
            painter.circle_filled(pts[0], width / 2.0, c);
        } else {
            painter.add(egui::Shape::line(pts, Stroke::new(width, c)));
        }
        if resp.drag_stopped() {
            ctx.data_mut(|dd| dd.remove::<Drag>(did));
            run_stroke(app, d.layer, d.kind, &d.points, dia / 2.0);
        }
    } else if resp.clicked()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        run_stroke(app, layer.id.0, kind, &[to_layer(pos)], dia / 2.0);
    }
    true
}

fn run_stroke(app: &mut EffectcraftApp, layer: u64, kind: &str, points: &[[f64; 2]], radius: f64) {
    let r = app.session.execute("roto.stroke", json!({"layer": layer, "kind": kind, "points": points, "radius": radius}));
    if let Err(e) = r {
        app.ui.status = e.to_string();
    }
}

/// The span bar's colour for a frame a tracker followed: green when it is sure, amber when it is
/// doubtful, red when it is not, slate when the object was absent.
pub(crate) fn trust_color(confidence: f32, occluded: bool) -> Color32 {
    if occluded {
        Color32::from_rgb(110, 118, 150)
    } else if confidence >= 0.85 {
        Color32::from_rgb(70, 200, 90)
    } else if confidence >= 0.5 {
        Color32::from_rgb(230, 180, 50)
    } else {
        Color32::from_rgb(220, 70, 60)
    }
}

/// The segmentation span bar (above the panel's bottom bar): the layer's frames, the span, the
/// base frame (yellow), computed frames (green) and stroke frames. Click to go to a frame; drag
/// the span's ends to change it.
pub fn span_bar(app: &mut EffectcraftApp, ui: &mut egui::Ui, p: &egui::Painter, r: Rect, comp: &Comp, layer: &Layer) {
    let t = app.tokens;
    let Some(g) = roto_group(layer) else { return };
    let Some(cid) = app.session.active_comp_id() else { return };
    let uid = g.uid;
    let params = effectcraft_engine::effects::flatten_params(g, &mut |p| p.value.clone());
    let d = fx::data(&params);
    p.rect_filled(r, 0.0, t.panel_bg);
    let lim = effectcraft_engine::roto::frame_limits(comp, layer);
    let n = (lim[1] - lim[0] + 1).max(1) as f32;
    let track = Rect::from_min_max(pos2(r.min.x + 10.0, r.min.y + 4.0), pos2(r.max.x - 10.0, r.max.y - 4.0));
    let x_of = |f: f64| track.min.x + ((f - lim[0] as f64) / n as f64) as f32 * track.width();
    let f_of = |x: f32| (lim[0] as f64 + ((x - track.min.x) / track.width()).clamp(0.0, 0.9999) as f64 * n as f64).floor() as i64;
    p.rect_filled(track, 2.0, t.pasteboard);
    if let Some(base) = d.base {
        let sp = Rect::from_min_max(pos2(x_of(d.span[0] as f64), track.min.y), pos2(x_of(d.span[1] as f64 + 1.0), track.max.y));
        let frozen = fx::is_frozen(&params);
        p.rect_filled(sp, 2.0, if frozen { Color32::from_rgb(60, 110, 190) } else { Color32::from_rgb(90, 90, 96) });
        // Computed frames: green, or (frames a tracker followed) coloured by its confidence, with
        // frames where the object was absent in slate.
        let trust = app.session.roto_trust(cid, layer.id, uid);
        for (f, done) in app.session.roto_computed(cid, layer.id, uid) {
            if done {
                let (color, h) = match trust.get(&f) {
                    Some(t) => (trust_color(t.confidence, t.occluded), 6.0),
                    None => (Color32::from_rgb(70, 200, 90), 4.0),
                };
                let cr = Rect::from_min_max(pos2(x_of(f as f64), track.max.y - h), pos2(x_of(f as f64 + 1.0), track.max.y));
                p.rect_filled(cr, 0.0, color);
            }
        }
        for f in d.stroke_frames() {
            let x = x_of(f as f64 + 0.5);
            p.line_segment([pos2(x, track.min.y), pos2(x, track.min.y + 5.0)], Stroke::new(2.0, Color32::WHITE));
        }
        let bx = x_of(base as f64 + 0.5);
        p.rect_filled(Rect::from_center_size(pos2(bx, track.center().y), vec2(6.0, track.height())), 1.0, Color32::from_rgb(240, 200, 40));
    }
    // Current time.
    let fps = comp.frame_rate.as_f64();
    let cur = fx::frame_of(layer.layer_time(app.session.time()).seconds(), fps);
    let cx = x_of(cur as f64 + 0.5);
    p.line_segment([pos2(cx, r.min.y), pos2(cx, r.max.y)], Stroke::new(1.0, t.timecode));
    p.rect_stroke(track, 2.0, Stroke::new(1.0, Color32::from_black_alpha(140)), StrokeKind::Outside);
    app.auto.add("layerPanel.rotoSpan", track, "Segmentation span");
    let resp = ui.interact(track, egui::Id::unique("roto-span-bar"), Sense::click_and_drag());
    let hid = egui::Id::unique("roto-span-handle");
    if resp.drag_started()
        && let (Some(pos), Some(_)) = (resp.interact_pointer_pos(), d.base)
    {
        let (a, b) = (x_of(d.span[0] as f64), x_of(d.span[1] as f64 + 1.0));
        let h = if (pos.x - a).abs() < 6.0 {
            1
        } else if (pos.x - b).abs() < 6.0 {
            2
        } else {
            0
        };
        ui.ctx().data_mut(|m| m.insert_temp(hid, h));
    }
    let handle: i32 = ui.ctx().data(|m| m.get_temp(hid)).unwrap_or(0);
    if let Some(pos) = resp.interact_pointer_pos() {
        let f = f_of(pos.x);
        if handle == 0 && (resp.clicked() || resp.dragged()) {
            let t = layer.comp_time(comp.frame_rate.tick_of(f));
            let _ = app.session.execute("time.set", json!({"time": t.seconds()}));
        }
        if handle != 0 && resp.dragged() {
            p.line_segment([pos2(pos.x, track.min.y), pos2(pos.x, track.max.y)], Stroke::new(2.0, Color32::from_rgb(240, 200, 40)));
        }
        if handle != 0 && resp.drag_stopped() {
            let k = if handle == 1 { "start" } else { "end" };
            if let Err(e) = app.session.execute("roto.span", json!({"layer": layer.id.0, "effect": uid, k: f})) {
                app.ui.status = e.to_string();
            }
        }
    }
    if resp.drag_stopped() {
        ui.ctx().data_mut(|m| m.remove::<i32>(hid));
    }
}

/// View-mode toggles and Freeze / Propagate buttons in the Layer panel's bottom bar, from `x`.
/// The Roto Brush view: a menu (None, Alpha, Boundary, Overlay) in one slot of the bar.
fn view_menu(app: &mut EffectcraftApp, ui: &mut egui::Ui, at: Pos2) {
    let t = app.tokens;
    const VIEWS: [(&str, &str); 4] = [("none", "None"), ("alpha", "Alpha"), ("alphaBoundary", "Boundary"), ("alphaOverlay", "Overlay")];
    let view = app.session.state.roto.view.clone();
    let cur = VIEWS.iter().position(|(id, _)| *id == view).unwrap_or(0);
    let r = Rect::from_min_size(at, vec2(132.0, 20.0));
    let label = tr_args("Show: {}", &[&tr(VIEWS[cur].1)]);
    let pop = egui::Id::unique("roto-view-pop");
    if widgets::dropdown(ui, r, &label, &t, egui::Id::unique("roto-view")).clicked() {
        widgets::open_popup(ui, pop);
    }
    app.auto.add("layerPanel.roto.view", r, &label);
    let names: Vec<String> = VIEWS.iter().map(|(_, n)| tr(n).to_string()).collect();
    if let Some(i) = widgets::popup_menu(ui, pop, r.left_bottom(), &names, Some(cur)) {
        let _ = app.session.execute("roto.options", json!({"view": VIEWS[i].0}));
    }
}

/// The current object (strokes go to it) as a menu: the objects with strokes, the one being drawn, and a new one.
fn object_menu(
    app: &mut EffectcraftApp,
    ui: &mut egui::Ui,
    p: &egui::Painter,
    r: Rect,
    objects: &[u32],
    strokes: usize,
    uid: effectcraft_engine::project::Uid,
) {
    let t = app.tokens;
    let current = app.session.state.roto.object;
    let mut all = objects.to_vec();
    if !all.contains(&current) {
        all.push(current);
        all.sort_unstable();
    }
    let label = if strokes == 0 { tr_args("Object {}", &[&(current + 1)]) } else { tr_args("Object {} ({})", &[&(current + 1), &strokes]) };
    let pop = egui::Id::unique(("roto-object-pop", uid));
    if widgets::dropdown(ui, r, &format!("   {label}"), &t, egui::Id::unique(("roto-object", uid))).clicked() {
        widgets::open_popup(ui, pop);
    }
    p.circle_filled(pos2(r.min.x + 9.0, r.center().y), 4.0, object_color(current, app.session.state.roto.boundary_color));
    app.auto.add("layerPanel.roto.object", r, &label);
    let mut names: Vec<String> = all.iter().map(|o| tr_args("Object {}", &[&(o + 1)]).to_string()).collect();
    names.push("-".into());
    names.push(tr("New Object").to_string());
    let picked = all.iter().position(|o| *o == current);
    let next = all.iter().copied().max().map_or(0, |m| m + 1);
    // `popup_menu` counts the separator as an entry.
    if let Some(i) = widgets::popup_menu(ui, pop, r.left_bottom(), &names, picked) {
        let o = all.get(i).copied().unwrap_or(next);
        let _ = app.session.execute("roto.options", json!({"object": o}));
    }
}

pub fn bar_buttons(app: &mut EffectcraftApp, ui: &mut egui::Ui, p: &egui::Painter, bar: Rect, x: f32, layer: &Layer) {
    let t = app.tokens;
    let mut x = x;
    view_menu(app, ui, pos2(x, bar.center().y - 10.0));
    x += 136.0;
    let Some(g) = roto_group(layer) else { return };
    let uid = g.uid;
    let params = effectcraft_engine::effects::flatten_params(g, &mut |p| p.value.clone());
    let frozen = fx::is_frozen(&params);
    let running = app.session.is_roto_running();
    x += 8.0;
    let r = Rect::from_min_size(pos2(x, bar.center().y - 10.0), vec2(74.0, 20.0));
    let label = if frozen { tr("Unfreeze") } else { tr("Freeze") };
    if widgets::text_button(ui, r, label, frozen, &t, egui::Id::unique(("roto-freeze", uid))).clicked() {
        let id = if frozen { "roto.unfreeze" } else { "roto.freeze" };
        if let Err(e) = app.session.execute(id, json!({"layer": layer.id.0, "effect": uid})) {
            app.ui.status = e.to_string();
        }
    }
    app.auto.add("layerPanel.roto.freeze", r, label);
    x += 80.0;
    // Objects: strokes belong to the current object; with a tracker each is followed on its own and the mattes are united.
    let objects = fx::data(&params).objects();
    let current = app.session.state.roto.object;
    let strokes = fx::data(&params).strokes.iter().filter(|st| st.object == current && st.kind.is_segmentation()).count();
    let r = Rect::from_min_size(pos2(x, bar.center().y - 10.0), vec2(112.0, 20.0));
    object_menu(app, ui, p, r, &objects, strokes, uid);
    x += 116.0;
    // remove the current object's strokes (the object stays selected; with none left it is simply empty)
    if strokes > 0 {
        let r = Rect::from_min_size(pos2(x, bar.center().y - 10.0), vec2(26.0, 20.0));
        let c = widgets::text_button(ui, r, "×", false, &t, egui::Id::unique(("roto-object-clear", uid))).on_hover_text(tr("Remove this object's strokes"));
        if c.clicked()
            && let Err(e) = app.session.execute("roto.clearStrokes", json!({"layer": layer.id.0, "effect": uid, "object": current}))
        {
            app.ui.status = e.to_string();
        }
        app.auto.add("layerPanel.roto.clearObject", r, "Remove object strokes");
        x += 30.0;
    }
    if running {
        let r = Rect::from_min_size(pos2(x, bar.center().y - 10.0), vec2(60.0, 20.0));
        if widgets::text_button(ui, r, tr("Stop"), false, &t, egui::Id::unique("roto-stop")).clicked() {
            let _ = app.session.execute("roto.cancel", json!({}));
        }
        app.auto.add("layerPanel.roto.stop", r, "Stop");
        if let Some(pr) = app.session.roto_progress() {
            p.text(pos2(r.max.x + 8.0, bar.center().y), Align2::LEFT_CENTER, pr.banner(), Tokens::ui(11.5), t.text_dim);
        }
    }
}

/// What the Layer panel's Roto Brush badge says (see [`status_badge`]).
#[derive(Clone, Debug, PartialEq)]
enum Badge {
    /// A propagation or freeze job on this layer: percent, frames done, frames in all.
    Working { freeze: bool, pc: u64, done: u64, total: u64 },
    /// Strokes changed: a propagation is about to start.
    Queued,
    /// The outline of this frame is being worked out.
    Outline,
    /// Frames of the span with a matte, of all its frames, and the span's first and last frame.
    Idle { done: usize, total: usize, first: i64, last: i64 },
}

/// The Roto Brush status in the top-right corner of the layer's picture in the Layer panel: a
/// spinner and percentage while the matte is being worked out, else how much of the span has one,
/// so it is clear whether the whole clip has been analyzed.
pub fn status_badge(app: &mut EffectcraftApp, ctx: &egui::Context, painter: &egui::Painter, picture: Rect, layer: &Layer) {
    let Some(g) = roto_group(layer) else { return };
    let Some(cid) = app.session.active_comp_id() else { return };
    let uid = g.uid;
    let params = effectcraft_engine::effects::flatten_params(g, &mut |p| p.value.clone());
    if fx::data(&params).strokes.is_empty() {
        return;
    }
    let mine = app.session.roto_target().is_some_and(|(c, l, u, _)| c == cid && l == layer.id && u == uid);
    let badge = match app.session.roto_progress() {
        Some(pr) if mine && app.session.is_roto_running() => Badge::Working {
            freeze: pr.task == Some(effectcraft_engine::roto::RotoTask::Freeze),
            pc: (100 * pr.done).checked_div(pr.total).unwrap_or(0),
            done: pr.done,
            total: pr.total,
        },
        _ if app.session.roto_pending.contains(&(cid, layer.id, uid)) => Badge::Queued,
        _ if overlay_busy(ctx) => Badge::Outline,
        _ => {
            // Which frames have a matte: looked up at most twice a second (it hashes every frame's chain).
            let id = egui::Id::unique(("roto-badge-computed", layer.id.0, uid));
            let now = ctx.input(|i| i.time);
            let stale = ctx.data(|d| d.get_temp::<(f64, u64, Badge)>(id)).filter(|(at, rev, _)| now - at < 0.5 && *rev == app.session.revision);
            match stale {
                Some((_, _, b)) => b,
                None => {
                    let computed = app.session.roto_computed(cid, layer.id, uid);
                    let (first, last) = (computed.keys().next().copied().unwrap_or(0), computed.keys().next_back().copied().unwrap_or(0));
                    let b = Badge::Idle { done: computed.values().filter(|c| **c).count(), total: computed.len(), first, last };
                    ctx.data_mut(|d| d.insert_temp(id, (now, app.session.revision, b.clone())));
                    b
                }
            }
        }
    };
    let t = app.tokens;
    let (text, spin, colour) = match &badge {
        Badge::Working { freeze: true, pc, .. } => (tr_args("Freezing… {}%", &[pc]), true, t.text),
        Badge::Working { pc, done, total, .. } => (tr_args("Analyzing… {}% ({} of {} frames)", &[pc, done, total]), true, t.text),
        Badge::Queued => (tr("Starting analysis…").to_string(), true, t.text),
        Badge::Outline => (tr("Updating outline…").to_string(), true, t.text_dim),
        Badge::Idle { total: 0, .. } => return,
        Badge::Idle { done, total, first, last } if done == total => (tr_args("✓ Analyzed frames {}–{}", &[first, last]), false, t.text_dim),
        Badge::Idle { done, total, .. } => (tr_args("{} of {} frames analyzed", &[done, total]), false, t.text_dim),
    };
    if spin {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
    let font = Tokens::ui(11.0);
    let galley = painter.layout_no_wrap(text.clone(), font, colour);
    let pad = 6.0;
    let spin_w = if spin { 14.0 } else { 0.0 };
    let size = vec2(galley.size().x + pad * 2.0 + spin_w, galley.size().y + pad * 1.4);
    let anchor = picture.intersect(painter.clip_rect()).right_top() + vec2(-8.0, 8.0);
    let r = Rect::from_min_size(pos2(anchor.x - size.x, anchor.y), size);
    painter.rect_filled(r, 4.0, t.panel_bg.gamma_multiply(0.85));
    painter.rect_stroke(r, 4.0, Stroke::new(1.0, t.separator), StrokeKind::Inside);
    if spin {
        // A turning arc.
        let c = pos2(r.min.x + pad + 5.0, r.center().y);
        let a0 = ctx.input(|i| i.time) as f32 * 6.0;
        let pts: Vec<Pos2> = (0..=16).map(|k| a0 + k as f32 / 16.0 * 4.4).map(|a| c + vec2(a.cos(), a.sin()) * 5.0).collect();
        painter.add(egui::Shape::line(pts, Stroke::new(1.5, t.accent)));
    }
    painter.galley(pos2(r.min.x + pad + spin_w, r.min.y + pad * 0.7), galley, colour);
    app.auto.add("layerPanel.roto.status", r, &text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_object_outlines_follow_cropped_padded_and_scaled_input_coordinates() {
        use effectcraft_engine::{effects::Buf, raster::Image};
        let seg = fx::FrameSeg { w: 4, h: 2, matte: vec![0, 0, 255, 255, 0, 0, 255, 255], refine: vec![0; 8], ..Default::default() };
        for (offset, scale, expected) in [
            ([-2.0, 0.0], 1.0, vec![true, true]),
            ([0.0, 0.0], 0.5, vec![false, true]),
            ([-1.0, 0.0], 0.5, vec![true, false]),
            ([2.0, 0.0], 1.0, vec![false, false]),
        ] {
            let inp = Buf { img: Image::new(2, 1), offset, scale };
            assert_eq!(object_mask_in_input(&seg, &inp), expected, "offset={offset:?}, scale={scale}");
        }
        let inp = Buf { img: Image::new(6, 4), offset: [1.0, 1.0], scale: 1.0 };
        let expected: Vec<bool> = (0..24).map(|i| matches!((i % 6, i / 6), (3 | 4, 1 | 2))).collect();
        assert_eq!(object_mask_in_input(&seg, &inp), expected);
    }

    #[test]
    fn confidence_colours_run_from_green_to_red_and_absent_is_slate() {
        let (g, a, r) = (trust_color(0.99, false), trust_color(0.6, false), trust_color(0.1, false));
        assert_eq!(trust_color(0.85, false), g);
        assert_eq!(trust_color(0.5, false), a);
        assert_eq!(trust_color(f32::NAN, false), r);
    }
}
