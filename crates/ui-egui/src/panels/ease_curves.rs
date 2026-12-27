//! Ty's Curves panel (Window menu): shape keyframe easing with one cubic Bézier curve.
//!
//! Drag the two handles of the curve (or type / paste `cubic-bezier(x1, y1, x2, y2)` text), pick a
//! built-in or saved curve, and apply it to the selected keyframes' incoming, outgoing or both
//! sides. With Live on, every change is applied as it happens (one undo step per drag). The
//! settings live in [`crate::state::EaseCurvesState`] (serde, so agents can read and set them);
//! applying runs the engine command `keys.applyEaseCurve`, reading runs `keys.easeCurve`.

use crate::i18n::{tr, tr_args};
use effectcraft_engine::keyframe::{EaseCurve, format_curve, parse_curve};
use egui::{Align2, Color32, Pos2, Rect, Sense, Stroke, pos2, vec2};
use serde_json::json;

use crate::EffectcraftApp;
use crate::theme::Tokens;

/// Built-in curves: the common CSS keywords, the classic polynomial / sine / exponential /
/// circular families (in their usual cubic-Bézier approximations) and back (overshoot) curves.
pub const BUILT_IN: &[(&str, EaseCurve)] = &[
    ("Linear", [0.0, 0.0, 1.0, 1.0]),
    ("Easy Ease", [0.333, 0.0, 0.667, 1.0]),
    ("Ease", [0.25, 0.1, 0.25, 1.0]),
    ("Ease In", [0.42, 0.0, 1.0, 1.0]),
    ("Ease Out", [0.0, 0.0, 0.58, 1.0]),
    ("Ease In Out", [0.42, 0.0, 0.58, 1.0]),
    ("Sine In", [0.12, 0.0, 0.39, 0.0]),
    ("Sine Out", [0.61, 1.0, 0.88, 1.0]),
    ("Sine In Out", [0.37, 0.0, 0.63, 1.0]),
    ("Quad In", [0.11, 0.0, 0.5, 0.0]),
    ("Quad Out", [0.5, 1.0, 0.89, 1.0]),
    ("Quad In Out", [0.45, 0.0, 0.55, 1.0]),
    ("Cubic In", [0.32, 0.0, 0.67, 0.0]),
    ("Cubic Out", [0.33, 1.0, 0.68, 1.0]),
    ("Cubic In Out", [0.65, 0.0, 0.35, 1.0]),
    ("Quart In", [0.5, 0.0, 0.75, 0.0]),
    ("Quart Out", [0.25, 1.0, 0.5, 1.0]),
    ("Quart In Out", [0.76, 0.0, 0.24, 1.0]),
    ("Quint In", [0.64, 0.0, 0.78, 0.0]),
    ("Quint Out", [0.22, 1.0, 0.36, 1.0]),
    ("Quint In Out", [0.83, 0.0, 0.17, 1.0]),
    ("Expo In", [0.7, 0.0, 0.84, 0.0]),
    ("Expo Out", [0.16, 1.0, 0.3, 1.0]),
    ("Expo In Out", [0.87, 0.0, 0.13, 1.0]),
    ("Circ In", [0.55, 0.0, 1.0, 0.45]),
    ("Circ Out", [0.0, 0.55, 0.45, 1.0]),
    ("Circ In Out", [0.85, 0.0, 0.15, 1.0]),
    ("Back In", [0.36, 0.0, 0.66, -0.56]),
    ("Back Out", [0.34, 1.56, 0.64, 1.0]),
    ("Back In Out", [0.68, -0.6, 0.32, 1.6]),
];

/// Progress shown in the editor, bottom to top: room below 0 and above 1 for overshoot.
const Y_LO: f64 = -0.5;
const Y_HI: f64 = 1.5;
const LIVE_MERGE: &str = "easeCurves.live";

/// Point on the curve at parameter `u` (x and y as functions of u).
fn bez_point(c: EaseCurve, u: f64) -> [f64; 2] {
    let b = |p1: f64, p2: f64| {
        let v = 1.0 - u;
        3.0 * v * v * u * p1 + 3.0 * v * u * u * p2 + u * u * u
    };
    [b(c[0], c[2]), b(c[1], c[3])]
}

fn draw_curve(p: &egui::Painter, c: EaseCurve, to_screen: impl Fn([f64; 2]) -> Pos2, stroke: Stroke) {
    let pts: Vec<Pos2> = (0..=48).map(|i| to_screen(bez_point(c, i as f64 / 48.0))).collect();
    p.add(egui::Shape::line(pts, stroke));
}

/// Apply `curve` to the selected keys; `live` merges consecutive applies into one undo step.
fn apply(app: &mut EffectcraftApp, curve: EaseCurve, live: bool) {
    if app.session.state.selected_keys.is_empty() {
        if !live {
            app.ui.status = tr("Ty's Curves: select keyframes first").into();
        }
        return;
    }
    let which = app.ui.ease_curves.which.clone();
    let mut params = json!({"curve": curve, "which": which});
    if live {
        params["merge"] = json!(LIVE_MERGE);
    }
    match app.session.execute("keys.applyEaseCurve", params) {
        Ok(r) if !live => app.ui.status = format!("{}: {} {}", tr("Ty's Curves"), r["sides"], tr("keyframe sides eased")),
        Ok(_) => {}
        Err(e) => app.ui.status = e.to_string(),
    }
}

/// Ty's Curves panel.
pub fn show(app: &mut EffectcraftApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    // The panel's signature light-blue border (the theme's light accent, so it follows every theme).
    ui.painter().with_clip_rect(rect).rect_stroke(rect.shrink(1.0), 4.0, Stroke::new(2.0, t.accent_hover), egui::StrokeKind::Inside);
    let inner = rect.shrink(10.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
    egui::ScrollArea::vertical().id_salt("ease-curves-scroll").show(&mut child, |ui| body(app, ui, &t, inner.height()));
}

/// What the editor and its controls asked for this frame.
#[derive(Default)]
struct Flags {
    changed: bool,
    drag_end: bool,
    apply_now: bool,
    read_keys: bool,
}

/// Panel width from which the presets sit beside the editor instead of below it.
const SIDE_BY_SIDE: f32 = 520.0;
/// Height the editor's controls take below it (text, Apply To, buttons, status).
const CONTROLS_H: f32 = 120.0;

fn body(app: &mut EffectcraftApp, ui: &mut egui::Ui, t: &Tokens, height: f32) {
    let mut st = app.ui.ease_curves.clone();
    let mut f = Flags::default();
    let total = ui.available_width();
    if total >= SIDE_BY_SIDE {
        // Wide: editor and controls on the left (as large as the height allows), presets fill the rest.
        let left = (height - CONTROLS_H).clamp(220.0, total * 0.6);
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(vec2(left, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(left);
                editor(app, ui, t, &mut st, &mut f, left, (height - CONTROLS_H).clamp(160.0, left));
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                f.changed |= presets(app, ui, t, &mut st);
            });
        });
    } else {
        // Narrow: stacked; the editor spans the width, as tall as it is wide up to most of the height.
        let h = total.min((height * 0.55).max(160.0)).max(120.0);
        editor(app, ui, t, &mut st, &mut f, total, h);
        ui.add_space(8.0);
        f.changed |= presets(app, ui, t, &mut st);
    }
    commit(app, st, &f);
}

/// The curve editor (`width` × `editor_h`), the cubic-bezier text and the apply controls.
fn editor(app: &mut EffectcraftApp, ui: &mut egui::Ui, t: &Tokens, st: &mut crate::state::EaseCurvesState, f: &mut Flags, width: f32, editor_h: f32) {
    // ---- curve editor --------------------------------------------------------------------------
    let (frame, _) = ui.allocate_exact_size(vec2(width, editor_h), Sense::hover());
    let p = ui.painter().with_clip_rect(frame);
    p.rect_filled(frame, 4.0, t.field_bg);
    p.rect_stroke(frame, 4.0, Stroke::new(1.0, t.field_border), egui::StrokeKind::Inside);
    let inner = frame.shrink(10.0);
    let to_screen = |v: [f64; 2]| -> Pos2 {
        let x = inner.min.x + v[0] as f32 * inner.width();
        let y = inner.max.y - ((v[1] - Y_LO) / (Y_HI - Y_LO)) as f32 * inner.height();
        pos2(x, y)
    };
    let from_screen = |s: Pos2| -> [f64; 2] {
        let x = ((s.x - inner.min.x) / inner.width()) as f64;
        let y = Y_LO + ((inner.max.y - s.y) / inner.height()) as f64 * (Y_HI - Y_LO);
        [x.clamp(0.0, 1.0), y.clamp(Y_LO, Y_HI)]
    };
    // The unit square (start at bottom left, end at top right) and a quarter grid.
    let (o, e) = (to_screen([0.0, 0.0]), to_screen([1.0, 1.0]));
    for i in 0..=4 {
        let f = i as f64 / 4.0;
        let grid = Stroke::new(1.0, t.separator);
        p.line_segment([to_screen([f, 0.0]), to_screen([f, 1.0])], grid);
        p.line_segment([to_screen([0.0, f]), to_screen([1.0, f])], grid);
    }
    p.line_segment([o, e], Stroke::new(1.0, t.text_faint));
    let c = st.curve;
    let (h1, h2) = (to_screen([c[0], c[1]]), to_screen([c[2], c[3]]));
    p.line_segment([o, h1], Stroke::new(1.0, t.text_dim));
    p.line_segment([e, h2], Stroke::new(1.0, t.text_dim));
    draw_curve(&p, c, to_screen, Stroke::new(2.0, t.accent));
    for (n, h) in [(0usize, h1), (1, h2)] {
        let hr = Rect::from_center_size(h, vec2(16.0, 16.0));
        let id = egui::Id::unique(("ease-curve-handle", n));
        let resp = ui.interact(hr, id, Sense::drag());
        let label = if n == 0 { tr("Outgoing handle") } else { tr("Incoming handle") };
        // Screen readers get the handle's time and progress; the value is its progress.
        let (hx, hy) = (c[n * 2], c[n * 2 + 1]);
        let named = tr_args("{}: time {}, progress {}", &[&label, &format!("{hx:.2}"), &format!("{hy:.2}")]);
        resp.widget_info(|| egui::WidgetInfo::slider(true, hy, &named));
        app.auto.add(&format!("easeCurves.handle{}", n + 1), hr, label);
        let hot = resp.hovered() || resp.dragged();
        p.circle_filled(h, if hot { 6.0 } else { 5.0 }, if hot { t.accent_hover } else { t.text });
        p.circle_stroke(h, 6.0, Stroke::new(1.0, Color32::from_black_alpha(140)));
        if hot {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }
        if resp.dragged()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let v = from_screen(pos);
            st.curve[n * 2] = v[0];
            st.curve[n * 2 + 1] = v[1];
            f.changed = true;
        }
        f.drag_end |= resp.drag_stopped();
    }
    p.text(frame.left_top() + vec2(6.0, 4.0), Align2::LEFT_TOP, tr("Progress"), Tokens::ui(10.0), t.text_faint);
    p.text(frame.right_bottom() - vec2(6.0, 4.0), Align2::RIGHT_BOTTOM, tr("Time"), Tokens::ui(10.0), t.text_faint);

    // ---- cubic-bezier text: type or paste, copy ------------------------------------------------
    ui.add_space(6.0);
    let css = format_curve(st.curve);
    if !st.editing {
        st.text = css.clone();
    }
    ui.horizontal(|ui| {
        let l = ui.label(egui::RichText::new(tr("Curve")).color(t.text_dim));
        let r = ui
            .add(egui::TextEdit::singleline(&mut st.text).desired_width((ui.available_width() - 56.0).max(80.0)).hint_text("cubic-bezier(x1, y1, x2, y2)"))
            .labelled_by(l.id);
        app.auto.add("easeCurves.text", r.rect, "cubic-bezier");
        st.editing = r.has_focus();
        if r.changed()
            && let Some(cv) = parse_curve(&st.text)
        {
            st.curve = cv;
            f.changed = true;
        }
        let b = ui.button(tr("Copy"));
        app.auto.add("easeCurves.copy", b.rect, "Copy");
        if b.clicked() {
            ui.ctx().copy_text(css.clone());
            app.ui.status = format!("{} {css}", tr("Copied"));
        }
    });

    // ---- apply ---------------------------------------------------------------------------------
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tr("Apply to:")).color(t.text_dim));
        for (val, name) in [("both", "Both"), ("in", "In"), ("out", "Out")] {
            let r = ui.selectable_label(st.which == val, tr(name));
            app.auto.add(&format!("easeCurves.which.{val}"), r.rect, name);
            if r.clicked() {
                st.which = val.into();
            }
        }
    });
    ui.horizontal(|ui| {
        let has_keys = !app.session.state.selected_keys.is_empty();
        let a = ui.add_enabled(has_keys, egui::Button::new(egui::RichText::new(tr("Apply")).color(Color32::WHITE)).fill(t.accent));
        app.auto.add("easeCurves.apply", a.rect, "Apply");
        f.apply_now = a.clicked();
        let r = ui.add_enabled(has_keys, egui::Button::new(tr("From Keys"))).on_hover_text(tr("Load the curve of the selected keyframes"));
        app.auto.add("easeCurves.read", r.rect, "From Keys");
        f.read_keys = r.clicked();
        let l = ui.checkbox(&mut st.live, tr("Live")).on_hover_text(tr("Apply every change to the selected keyframes as you make it"));
        app.auto.add("easeCurves.live", l.rect, "Live");
    });
    let n = app.session.state.selected_keys.len();
    ui.label(
        egui::RichText::new(if n > 0 { format!("{n} {}", tr("keyframes selected")) } else { tr("Select keyframes in the Timeline").to_string() })
            .size(11.0)
            .color(t.text_faint),
    );
}

/// Saved and built-in curves; returns whether one was picked.
fn presets(app: &mut EffectcraftApp, ui: &mut egui::Ui, t: &Tokens, st: &mut crate::state::EaseCurvesState) -> bool {
    // ---- presets -------------------------------------------------------------------------------
    let width = ui.available_width();
    let mut delete: Option<usize> = None;
    ui.label(egui::RichText::new(tr("Saved")).strong().color(t.text_dim));
    ui.horizontal(|ui| {
        let l = ui.label(egui::RichText::new(tr("Name")).color(t.text_dim));
        let r =
            ui.add(egui::TextEdit::singleline(&mut st.new_name).desired_width((ui.available_width() - 56.0).max(80.0)).hint_text(tr("Name"))).labelled_by(l.id);
        app.auto.add("easeCurves.name", r.rect, "Name");
        let b = ui.add_enabled(!st.new_name.trim().is_empty(), egui::Button::new(tr("Save")));
        app.auto.add("easeCurves.save", b.rect, "Save");
        if b.clicked() {
            let name = st.new_name.trim().to_string();
            st.saved.retain(|s| s.name != name);
            st.saved.push(crate::state::SavedEaseCurve { name, curve: st.curve });
            st.new_name.clear();
        }
    });
    let mut picked = preset_grid(app, ui, t, width, "saved", st.saved.iter().map(|s| (s.name.as_str(), s.curve)), Some(&mut delete));
    if let Some(i) = delete
        && i < st.saved.len()
    {
        st.saved.remove(i);
    }
    ui.add_space(6.0);
    ui.label(egui::RichText::new(tr("Built-in")).strong().color(t.text_dim));
    picked = preset_grid(app, ui, t, width, "builtIn", BUILT_IN.iter().map(|(n, c)| (*n, *c)), None).or(picked);
    if let Some(cv) = picked {
        st.curve = cv;
        st.editing = false;
        return true;
    }
    false
}

fn commit(app: &mut EffectcraftApp, mut st: crate::state::EaseCurvesState, f: &Flags) {
    // ---- commit --------------------------------------------------------------------------------
    if f.read_keys {
        match app.session.execute("keys.easeCurve", json!({})) {
            Ok(v) if !v.is_null() => {
                if let Some(cv) = v["curve"].as_array().and_then(|a| parse_curve(&a.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))) {
                    st.curve = cv;
                    st.editing = false;
                }
            }
            Ok(_) => app.ui.status = tr("Ty's Curves: the selected keyframes have no eased segment").into(),
            Err(e) => app.ui.status = e.to_string(),
        }
    }
    let curve = st.curve;
    let live = st.live;
    app.ui.ease_curves = st;
    if f.apply_now {
        apply(app, curve, false);
    } else if live && (f.changed || f.drag_end) {
        apply(app, curve, true);
    }
}

/// Tiles of named curves, each with a small drawing of its shape. Click picks one; right-click
/// on a deletable tile offers Delete. Each tile's automation id is `easeCurves.<group>.<n>`
/// (counted from 1).
fn preset_grid<'a>(
    app: &mut EffectcraftApp,
    ui: &mut egui::Ui,
    t: &Tokens,
    width: f32,
    group: &str,
    items: impl Iterator<Item = (&'a str, EaseCurve)>,
    mut delete: Option<&mut Option<usize>>,
) -> Option<EaseCurve> {
    let mut picked = None;
    // As many columns as fit tiles at least 66 points wide; the tiles then stretch to fill the row.
    let gap = ui.spacing().item_spacing.x;
    let cols = (((width + gap) / (66.0 + gap)).floor() as usize).max(1);
    let tile = vec2(((width - gap * (cols - 1) as f32) / cols as f32).max(40.0), 62.0);
    let items: Vec<(&str, EaseCurve)> = items.collect();
    if items.is_empty() {
        ui.label(egui::RichText::new(tr("Save the current curve to keep it here")).size(11.0).color(t.text_faint));
        return None;
    }
    for row in items.chunks(cols).enumerate() {
        let (ri, chunk) = row;
        ui.horizontal(|ui| {
            for (ci, (name, c)) in chunk.iter().enumerate() {
                let idx = ri * cols + ci;
                let (r, resp) = ui.allocate_exact_size(tile, Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, *name));
                app.auto.add(&format!("easeCurves.{group}.{}", idx + 1), r, name);
                let p = ui.painter().with_clip_rect(r);
                p.rect_filled(r, 3.0, if resp.hovered() { t.hover } else { t.field_bg });
                let g = Rect::from_min_size(r.min + vec2(14.0, 6.0), vec2(r.width() - 28.0, 34.0));
                let to_screen = |v: [f64; 2]| pos2(g.min.x + v[0] as f32 * g.width(), g.max.y - ((v[1] + 0.25) / 1.5) as f32 * g.height());
                draw_curve(&p, *c, to_screen, Stroke::new(1.5, t.accent));
                p.text(pos2(r.center().x, r.max.y - 9.0), Align2::CENTER_CENTER, *name, Tokens::ui(9.5), t.text);
                if resp.clicked() {
                    picked = Some(*c);
                }
                if let Some(delete) = delete.as_deref_mut() {
                    resp.context_menu(|ui| {
                        if ui.button(tr("Delete")).clicked() {
                            *delete = Some(idx);
                            ui.close();
                        }
                    });
                }
                resp.on_hover_text(format_curve(*c));
            }
        });
    }
    picked
}
