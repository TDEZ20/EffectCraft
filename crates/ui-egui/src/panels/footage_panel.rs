//! The Footage panel (double-click footage in the Project panel, or drag it here): the source on its own time
//! ruler, play / pause, In and Out marks, and the Edit Target buttons — Overlay Edit and Ripple
//! Insert Edit — that cut the marked range into the active composition at its current time.
//! Time, marks and edits run `footage.*` commands (state in `EditorState::footage_panel`);
//! playback (its clock and its sound) is [`FootagePlay`] on the app.

use crate::i18n::{tr, tr_args};
use effectcraft_engine::project::{Footage, FootageKind, ItemId, ItemKind};
use effectcraft_engine::time::Tick;
use egui::{Align2, Color32, Rect, Sense, Stroke, pos2, vec2};
use serde_json::json;

use super::panel_kit as kit;
use crate::EffectcraftApp;
use crate::theme::Tokens;

/// The Footage panel playing: from `from` (source time) at UI time `wall`, looping over the
/// In/Out range, with the source's own sound when it has audio and an output opens (its clock
/// then drives the panel's time).
pub struct FootagePlay {
    item: ItemId,
    from: Tick,
    wall: f64,
    range: (Tick, Tick),
    audio: Option<crate::audio::AudioPlayback>,
    /// The UI pass that last drew the panel ([`upkeep`] stops play once it stops drawing).
    seen: u64,
}

impl FootagePlay {
    /// Source time now: the audio clock while it plays, else the UI clock since `wall`, looped
    /// over the range (time is kept unsnapped, so playback advances whatever the frame rate).
    fn time(&self, now: f64) -> Tick {
        let (a, b) = self.range;
        if let Some(au) = &self.audio
            && !au.finished()
        {
            return au.clock_time().max(a).min(b);
        }
        let len = (b - a).seconds().max(1e-6);
        let t = (self.from - a).seconds() + (now - self.wall).max(0.0);
        a + Tick::from_seconds_f64(t.rem_euclid(len))
    }
}

/// Start the Footage panel playing `item` from `from` over `range`, with its sound when it has
/// audio. The composition preview stops: one thing plays at a time.
fn start_play(app: &mut EffectcraftApp, item: ItemId, f: Option<&Footage>, from: Tick, range: (Tick, Tick), now: f64) {
    app.footage_play = None;
    if app.playback.playing {
        app.stop();
    }
    let (a, b) = range;
    let from = if from < a || from >= b { a } else { from };
    let audio = f.filter(|f| f.has_audio && !f.missing).and_then(|_| {
        let out = crate::audio::AudioOutput::from_prefs(&app.session.prefs);
        let dev = app.hooks.audio_device.as_ref().and_then(|mk| mk(&out))?;
        let mix = app.session.prefs.audio.preview_sample_rate;
        crate::audio::AudioPlayback::start(dev, app.render_source(), item, from, a, b, true, mix).map_err(|e| log::warn!("footage audio: {e}")).ok()
    });
    app.footage_play = Some(FootagePlay { item, from, wall: now, range, audio, seen: app.ui_pass_seq });
}

/// `footage.play`: play (`on` true), pause (false) or toggle (`None`) the item open in the
/// panel, from its time over its In/Out range.
pub fn set_playing(app: &mut EffectcraftApp, on: Option<bool>, now: f64) -> Result<serde_json::Value, String> {
    let playing = app.footage_play.is_some();
    if !on.unwrap_or(!playing) {
        app.footage_play = None;
    } else if !playing {
        let view = app.session.state.footage_panel.clone().ok_or("open footage in the Footage panel first")?;
        let item = app.session.project.item(view.item).ok_or("the footage in the Footage panel is gone")?;
        let footage = match &item.kind {
            ItemKind::Footage(f) => Some(f.clone()),
            _ => None,
        };
        let dur = footage.as_ref().filter(|f| f.kind != FootageKind::Still && f.duration > Tick::ZERO).map_or(Tick::from_seconds_f64(10.0), |f| f.duration);
        let range = (view.in_point.unwrap_or(Tick::ZERO), view.out_point.unwrap_or(dur));
        start_play(app, view.item, footage.as_ref(), view.time, range, now);
        app.show_panel(crate::dock::PanelKind::Footage);
    }
    Ok(serde_json::json!({"playing": app.footage_play.is_some()}))
}

/// End of a UI pass: Footage playback stops when the panel was not drawn in the last pass
/// (hidden behind another tab or closed) or the composition preview plays.
pub fn upkeep(app: &mut EffectcraftApp) {
    let stale = app.footage_play.as_ref().is_some_and(|fp| fp.seen.saturating_add(1) < app.ui_pass_seq);
    if stale || app.playback.playing {
        app.footage_play = None;
    }
}

/// The Footage panel for the item opened into it: the frame at the panel's current time (cached
/// per item, time and session revision), a ruler with the in/out span and CTI that scrubs on click
/// or drag, Play/Pause, set In/Out, and Ripple Insert / Overlay Edit into the active comp. A solid
/// shows its colour, audio-only footage its waveform, footage with neither says so, and an empty
/// panel explains how to open one. Time changes run `footage.*` commands; Play plays the source
/// with its sound ([`FootagePlay`]).
pub fn show(app: &mut EffectcraftApp, ui: &mut egui::Ui, rect: Rect) {
    show_view(app, ui, rect);
    accept_drop(app, ui, rect);
}

/// A footage item or solid dragged from the Project panel opens here when dropped on the panel
/// (as double-clicking it does); the panel is outlined while it would take the drop.
fn accept_drop(app: &mut EffectcraftApp, ui: &egui::Ui, rect: Rect) {
    let ctx = ui.ctx().clone();
    let Some(payload) = egui::DragAndDrop::payload::<super::DragPayload>(&ctx) else { return };
    let super::DragPayload::Item(id) = *payload else { return };
    let opens = match app.session.project.item(ItemId(id)).map(|i| &i.kind) {
        Some(ItemKind::Footage(f)) => f.kind != FootageKind::Data,
        Some(ItemKind::Solid(_)) => true,
        _ => false,
    };
    if !opens || !ui.rect_contains_pointer(rect) {
        return;
    }
    ui.painter().with_clip_rect(rect).rect_stroke(rect.shrink(1.0), 0.0, Stroke::new(2.0, app.tokens.accent), egui::StrokeKind::Inside);
    if ctx.input(|i| i.pointer.any_released()) {
        egui::DragAndDrop::clear_payload(&ctx);
        if let Err(e) = crate::menus::invoke(app, &ctx, "footage.open", json!({"item": id})) {
            app.ui.status = e;
        }
    }
}

/// The panel's contents for the item opened into it (see [`show`]).
fn show_view(app: &mut EffectcraftApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    let ctx = ui.ctx().clone();
    let p = ui.painter().with_clip_rect(rect);
    p.rect_filled(rect, 0.0, t.pasteboard);
    let Some(view) = app.session.state.footage_panel.clone() else {
        app.footage_play = None;
        // Wrapped to the panel, so a narrow panel breaks the hint into lines instead of clipping it.
        let hint = tr("Double-click footage in the Project panel to open it here");
        let mut job = egui::text::LayoutJob::simple(hint.to_owned(), Tokens::ui(12.0), t.text_faint, (rect.width() - 20.0).max(40.0));
        job.halign = egui::Align::Center;
        let galley = p.layout_job(job);
        p.galley(pos2(rect.center().x, rect.center().y - galley.size().y * 0.5), galley, t.text_faint);
        app.auto.add("footage.empty", rect, "Footage panel (empty)");
        return;
    };
    let Some(item) = app.session.project.item(view.item).cloned() else {
        app.session.state.footage_panel = None;
        app.footage_play = None;
        return;
    };
    // Another item opened: what was playing stops.
    if app.footage_play.as_ref().is_some_and(|fp| fp.item != view.item) {
        app.footage_play = None;
    }
    let footage = match &item.kind {
        ItemKind::Footage(f) => Some(f.clone()),
        _ => None,
    };
    let (dur, fr) = match &footage {
        Some(f) if f.kind != FootageKind::Still && f.duration > Tick::ZERO => (f.duration, f.frame_rate),
        Some(f) => (Tick::from_seconds_f64(10.0), f.frame_rate),
        None => (Tick::from_seconds_f64(10.0), effectcraft_engine::time::FrameRate::FPS_30),
    };
    // Title strip.
    let top = Rect::from_min_size(rect.min, vec2(rect.width(), 24.0));
    p.rect_filled(top, 0.0, t.panel_bg);
    p.text(pos2(top.min.x + 10.0, top.center().y), Align2::LEFT_CENTER, tr_args("Footage: {}", &[&item.name]), Tokens::semibold(12.0), t.text);
    app.auto.add("footage.title", top, &item.name);
    // Bottom: ruler and controls.
    // Rows, bottom up: Edit Target buttons, transport, ruler.
    let edit_row = Rect::from_min_max(pos2(rect.min.x, rect.max.y - 30.0), rect.max);
    let bar = Rect::from_min_max(pos2(rect.min.x, edit_row.min.y - 28.0), pos2(rect.max.x, edit_row.min.y));
    let ruler = Rect::from_min_max(pos2(rect.min.x + 10.0, bar.min.y - 26.0), pos2(rect.max.x - 10.0, bar.min.y - 4.0));
    p.rect_filled(Rect::from_min_max(pos2(rect.min.x, ruler.min.y - 4.0), rect.max), 0.0, t.panel_bg);
    // Canvas.
    let area = Rect::from_min_max(pos2(rect.min.x, top.max.y), pos2(rect.max.x, ruler.min.y - 4.0));
    if let Some(f) = &footage
        && f.has_video
    {
        let key = (view.item.0, view.time.0, app.session.revision);
        let tid = egui::Id::unique("footage-panel-tex");
        let cached: Option<((u64, i64, u64), egui::TextureHandle, [u32; 2])> = ctx.data(|d| d.get_temp(tid));
        let tex = match cached {
            Some((k, tex, size)) if k == key => Some((tex, size)),
            _ => effectcraft_engine::commands::footage_panel::frame(&app.session, view.item, f, view.time).map(|img| {
                let ci = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.to_rgba8());
                let tex = crate::frames::load_fitted(&ctx, "footage-panel", ci, egui::TextureOptions::LINEAR);
                ctx.data_mut(|d| d.insert_temp(tid, (key, tex.clone(), [img.width, img.height])));
                (tex, [img.width, img.height])
            }),
        };
        if let Some((tex, [w, h])) = tex {
            let s = ((area.width() - 20.0) / w as f32).min((area.height() - 20.0) / h as f32).max(0.01);
            let r = Rect::from_center_size(area.center(), vec2(w as f32 * s, h as f32 * s));
            super::viewer::checker(&p.with_clip_rect(area), r);
            p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
    } else if let ItemKind::Solid(so) = &item.kind {
        let c = so.color;
        p.rect_filled(area.shrink(20.0), 0.0, Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8));
    } else if footage.as_ref().is_some_and(|f| f.has_audio && !f.missing) {
        // Audio only: its waveform, the playhead over it.
        let wr = area.shrink2(vec2(10.0, 16.0));
        p.rect_filled(wr, 2.0, t.tl_bg);
        match super::waveform::summary(app, &ctx, view.item) {
            Some(s) => {
                super::waveform::draw_source(&p, wr, &s, dur.seconds(), t.accent);
                let x = wr.min.x + (view.time.seconds() / dur.seconds().max(1e-9)) as f32 * wr.width();
                p.line_segment([pos2(x, wr.min.y), pos2(x, wr.max.y)], Stroke::new(1.5, t.cti));
            }
            None => {
                p.text(wr.center(), Align2::CENTER_CENTER, tr("Building waveform…"), Tokens::ui(12.0), t.text_faint);
            }
        }
        app.auto.add("footage.waveform", wr, &tr_args("Audio waveform: {}", &[&item.name]));
    } else {
        p.text(area.center(), Align2::CENTER_CENTER, tr("No video"), Tokens::ui(12.0), t.text_faint);
    }
    // Ruler: ticks, In/Out span, CTI; click or drag to scrub.
    let x_of = |tt: Tick| ruler.min.x + (tt.seconds() / dur.seconds().max(1e-9)) as f32 * ruler.width();
    p.rect_filled(ruler, 2.0, t.tl_ruler_bg);
    let secs = dur.seconds().max(0.001);
    let step = [0.04, 0.2, 1.0, 5.0, 10.0, 30.0, 60.0, 300.0].into_iter().find(|s| (secs / s) as f32 * 50.0 < ruler.width()).unwrap_or(600.0);
    let mut k = 0.0;
    while k <= secs {
        let x = ruler.min.x + (k / secs) as f32 * ruler.width();
        p.line_segment([pos2(x, ruler.max.y - 6.0), pos2(x, ruler.max.y)], Stroke::new(1.0, t.tl_ruler_tick));
        p.text(pos2(x + 2.0, ruler.min.y + 1.0), Align2::LEFT_TOP, kit::seconds(k), Tokens::ui(9.0), t.tl_ruler_text);
        k += step;
    }
    let (a, b) = (view.in_point.unwrap_or(Tick::ZERO), view.out_point.unwrap_or(dur));
    let now = ctx.input(|i| i.time);
    // The In/Out range moved while playing: play on over the new one from here.
    if app.footage_play.as_ref().is_some_and(|fp| fp.range != (a, b)) {
        start_play(app, view.item, footage.as_ref(), view.time, (a, b), now);
    }
    p.rect_filled(Rect::from_min_max(pos2(x_of(a), ruler.max.y - 4.0), pos2(x_of(b), ruler.max.y)), 0.0, t.work_area);
    let cx = x_of(view.time);
    p.line_segment([pos2(cx, ruler.min.y), pos2(cx, ruler.max.y)], Stroke::new(1.5, t.cti));
    let resp = ui.interact(ruler, egui::Id::unique("footage-ruler"), Sense::click_and_drag());
    app.auto.add("footage.ruler", ruler, "Time ruler");
    if (resp.clicked() || resp.dragged())
        && let Some(pt) = resp.interact_pointer_pos()
    {
        let s = ((pt.x - ruler.min.x) / ruler.width()).clamp(0.0, 1.0) as f64 * dur.seconds();
        kit::exec(app, "footage.setTime", json!({"time": s}));
        // Scrubbing while playing plays on from the new time.
        if app.footage_play.is_some() {
            start_play(app, view.item, footage.as_ref(), Tick::from_seconds_f64(s), (a, b), now);
        }
    }
    // Playback: the panel shows the frame at the play clock.
    let playing = app.footage_play.is_some();
    let pass = app.ui_pass_seq;
    if let Some(fp) = &mut app.footage_play {
        fp.seen = pass;
        if let Some(au) = &mut fp.audio {
            au.pump();
        }
        let tt = fp.time(now);
        let _ = app.session.execute("footage.setTime", json!({"time": tt.seconds()}));
        ctx.request_repaint();
    }
    // Controls.
    let y = bar.min.y + 5.0;
    let mut x = bar.min.x + 10.0;
    p.text(
        pos2(x, bar.center().y),
        Align2::LEFT_CENTER,
        effectcraft_engine::commands::footage_panel::timecode(Some(&item), fr, fr.frame_at(view.time)),
        Tokens::mono(12.0),
        t.timecode,
    );
    x += 92.0;
    if kit::button(app, ui, Rect::from_min_size(pos2(x, y), vec2(54.0, 20.0)), "footage.play", if playing { "Pause" } else { "Play" }, false)
        && let Err(e) = crate::menus::invoke(app, &ctx, "footage.play", json!({}))
    {
        app.ui.status = e;
    }
    x += 60.0;
    if kit::button(app, ui, Rect::from_min_size(pos2(x, y), vec2(28.0, 20.0)), "footage.setIn", "{", false) {
        kit::exec(app, "footage.setIn", json!({}));
    }
    x += 32.0;
    if kit::button(app, ui, Rect::from_min_size(pos2(x, y), vec2(28.0, 20.0)), "footage.setOut", "}", false) {
        kit::exec(app, "footage.setOut", json!({}));
    }
    x += 36.0;
    let span = format!("Δ {}", kit::seconds((b - a).seconds()));
    p.text(pos2(x, bar.center().y), Align2::LEFT_CENTER, span, Tokens::ui(11.0), t.text_dim);
    let comp_ok = app.session.active_comp_id().is_some();
    let target = app.session.active_comp_id().and_then(|c| app.session.project.item(c)).map(|i| i.name.clone()).unwrap_or_default();
    let ey = edit_row.min.y + 5.0;
    let bx = (edit_row.max.x - 238.0).max(edit_row.min.x + 10.0);
    if !target.is_empty() && bx > edit_row.min.x + 140.0 {
        p.text(pos2(bx - 8.0, edit_row.center().y), Align2::RIGHT_CENTER, tr_args("Edit Target: {}", &[&target]), Tokens::ui(11.0), t.text_dim);
    }
    if kit::button(app, ui, Rect::from_min_size(pos2(bx, ey), vec2(110.0, 20.0)), "footage.rippleInsertEdit", "Ripple Insert Edit", false) && comp_ok {
        kit::exec(app, "footage.rippleInsertEdit", json!({}));
    }
    if kit::button(app, ui, Rect::from_min_size(pos2(bx + 116.0, ey), vec2(110.0, 20.0)), "footage.overlayEdit", "Overlay Edit", true) && comp_ok {
        kit::exec(app, "footage.overlayEdit", json!({}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Play advances in steps shorter than a frame (a 60 Hz UI over 24 fps footage): time was
    /// snapped back to the same frame every step, so the panel never played. It also loops over
    /// the In/Out range.
    #[test]
    fn play_advances_by_less_than_a_frame_and_loops_over_the_range() {
        let (a, b) = (Tick::from_seconds_f64(1.0), Tick::from_seconds_f64(2.0));
        let fp = FootagePlay { item: ItemId(1), from: a, wall: 100.0, range: (a, b), audio: None, seen: 0 };
        let step = 1.0 / 60.0;
        let mut last = fp.time(100.0);
        for k in 1..30 {
            let now = fp.time(100.0 + k as f64 * step);
            assert!(now > last, "step {k}: {} after {}", now.seconds(), last.seconds());
            last = now;
        }
        let looped = fp.time(101.25);
        assert!(looped >= a && looped < Tick::from_seconds_f64(1.5), "past the Out point it starts over at the In point: {}", looped.seconds());
    }
    /// A solid opened in the panel and played through the `footage.play` command.
    fn playing_app() -> (EffectcraftApp, egui::Context) {
        let mut app = EffectcraftApp::new(effectcraft_engine::Session::default());
        let solid = effectcraft_engine::project::Solid { color: [0.5; 3], width: 10, height: 10, pixel_aspect: 1.0 };
        let id = std::sync::Arc::make_mut(&mut app.session.project).add_item("S", Default::default(), None, ItemKind::Solid(solid));
        app.session.execute("footage.open", json!({"item": id.0})).unwrap();
        let ctx = egui::Context::default();
        crate::menus::invoke(&mut app, &ctx, "footage.play", json!({"value": true})).unwrap();
        assert!(app.footage_play.is_some(), "the command starts play (automation can press Play)");
        (app, ctx)
    }

    /// Footage play stops once the panel is no longer drawn (another tab in front, or closed)
    /// and when the composition preview plays: its looping sound used to play on forever.
    #[test]
    fn footage_play_stops_when_the_panel_is_hidden_or_the_comp_plays() {
        let (mut app, ctx) = playing_app();
        upkeep(&mut app);
        assert!(app.footage_play.is_some(), "still drawn: plays on");
        app.ui_pass_seq += 2;
        upkeep(&mut app);
        assert!(app.footage_play.is_none(), "a pass without the panel stops it");
        let (mut app, _) = playing_app();
        app.playback.playing = true;
        upkeep(&mut app);
        assert!(app.footage_play.is_none(), "the comp preview stops it");
        let mut app2 = playing_app().0;
        crate::menus::invoke(&mut app2, &ctx, "footage.play", json!({})).unwrap();
        assert!(app2.footage_play.is_none(), "toggling pauses");
    }
}
