//! Ty's Tools panel (Window menu): a grid of one-click buttons for everyday layer actions.
//!
//! Each button runs one or more registered commands through the same path as the menus
//! ([`crate::menus::invoke`]), so it behaves exactly like its menu item, can be undone, and is
//! greyed out when the menu item would be. Edit chooses which buttons show and in what order; the
//! choice lives in [`crate::state::QuickToolsState`] (serde, so agents can read and set it).

use crate::i18n::tr;
use egui::{Align2, Rect, Sense, Stroke, vec2};
use serde_json::{Value, json};

use crate::EffectcraftApp;
use crate::theme::Tokens;

/// How a button acts: run these commands in order, or save the frame without a dialog.
enum Act {
    Run(&'static [(&'static str, &'static str)]),
    QuickSaveFrame,
}

/// One button: its saved key, label, and what it does. Command params are JSON text.
struct Tool {
    key: &'static str,
    label: &'static str,
    hint: &'static str,
    act: Act,
}

const TOOLS: &[Tool] = &[
    Tool { key: "precompose", label: "Pre-Compose", hint: "Move the selected layers into a new composition", act: Act::Run(&[("layer.precompose", "")]) },
    Tool { key: "center", label: "Center", hint: "Center the selected layers in the composition", act: Act::Run(&[("layer.transform", r#"{"op":"center"}"#)]) },
    Tool {
        key: "centerAnchor",
        label: "Center Anchor",
        hint: "Put the anchor point in the middle of the layer's content",
        act: Act::Run(&[("layer.centerAnchor", "")]),
    },
    Tool {
        key: "fit",
        label: "Fit to Comp",
        hint: "Scale the selected layers to fill the composition",
        act: Act::Run(&[("layer.transform", r#"{"op":"fit"}"#)]),
    },
    Tool { key: "solid", label: "Solid", hint: "New solid layer", act: Act::Run(&[("layer.newSolid", "")]) },
    Tool { key: "null", label: "Null", hint: "New null object", act: Act::Run(&[("layer.newNull", "")]) },
    Tool { key: "shape", label: "Shape", hint: "New empty shape layer", act: Act::Run(&[("layer.newShape", "")]) },
    Tool { key: "adjustment", label: "Adjustment", hint: "New adjustment layer", act: Act::Run(&[("layer.newAdjustment", "")]) },
    Tool { key: "camera", label: "Camera", hint: "New camera", act: Act::Run(&[("layer.newCamera", "")]) },
    Tool { key: "light", label: "Light", hint: "New point light", act: Act::Run(&[("layer.newLight", r#"{"kind":"Point"}"#)]) },
    Tool { key: "text", label: "Text", hint: "New text layer", act: Act::Run(&[("layer.newText", "")]) },
    Tool { key: "freeze", label: "Freeze Frame", hint: "Hold the selected layer on the current frame", act: Act::Run(&[("layer.freezeFrame", "")]) },
    Tool { key: "flipH", label: "Flip H", hint: "Flip the selected layers horizontally", act: Act::Run(&[("layer.transform", r#"{"op":"flipH"}"#)]) },
    Tool { key: "flipV", label: "Flip V", hint: "Flip the selected layers vertically", act: Act::Run(&[("layer.transform", r#"{"op":"flipV"}"#)]) },
    Tool {
        key: "mirrorCopy",
        label: "Mirror Copy",
        hint: "Duplicate the selected layers and flip the copies horizontally",
        act: Act::Run(&[("edit.duplicate", ""), ("layer.transform", r#"{"op":"flipH"}"#)]),
    },
    Tool { key: "duplicate", label: "Duplicate", hint: "Duplicate the selected layers", act: Act::Run(&[("edit.duplicate", "")]) },
    Tool { key: "split", label: "Split", hint: "Split the selected layers at the current time", act: Act::Run(&[("edit.splitLayer", "")]) },
    Tool {
        key: "gaussian",
        label: "Gaussian Blur",
        hint: "Add Gaussian Blur to the selected layers",
        act: Act::Run(&[("effect.apply", r#"{"effect":"ec.blur.gaussian"}"#)]),
    },
    Tool {
        key: "lensBlur",
        label: "Lens Blur",
        hint: "Add Camera Lens Blur to the selected layers",
        act: Act::Run(&[("effect.apply", r#"{"effect":"ec.blur.cameralens"}"#)]),
    },
    Tool { key: "saveFrame", label: "Save Frame…", hint: "Save the current frame as an image (asks where)", act: Act::Run(&[("comp.saveFrameAs", "")]) },
    Tool { key: "quickSaveFrame", label: "Quick Save", hint: "Save the current frame as a PNG on the Desktop, no questions asked", act: Act::QuickSaveFrame },
];

/// Default buttons added after the first release, oldest first, each with the button it goes
/// after: a saved list gains each one once (see [`crate::state::QuickToolsState::added_seen`]).
pub const ADDED: &[(&str, &str)] = &[("light", "camera")];

/// Adds the default buttons a saved list has not been offered yet, after the button each follows.
fn offer_added(st: &mut crate::state::QuickToolsState) {
    for (key, after) in ADDED.iter().skip(st.added_seen) {
        if !st.buttons.iter().any(|b| b == key) {
            let at = st.buttons.iter().position(|b| b == after).map_or(st.buttons.len(), |i| i + 1);
            st.buttons.insert(at, key.to_string());
        }
    }
    st.added_seen = st.added_seen.max(ADDED.len());
}

/// Buttons shown before the user changes anything.
pub fn default_buttons() -> Vec<String> {
    [
        "precompose",
        "center",
        "centerAnchor",
        "solid",
        "null",
        "shape",
        "adjustment",
        "camera",
        "light",
        "freeze",
        "mirrorCopy",
        "gaussian",
        "lensBlur",
        "quickSaveFrame",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn params(text: &str) -> Value {
    if text.is_empty() { Value::Null } else { serde_json::from_str(text).unwrap_or(Value::Null) }
}

/// Whether the button's first command can run now (as its menu item would be enabled).
fn enabled(app: &EffectcraftApp, tool: &Tool) -> bool {
    let (cmd, p) = match &tool.act {
        Act::Run(steps) => steps[0],
        Act::QuickSaveFrame => ("comp.saveFrameAs", ""),
    };
    let e = effectcraft_engine::menus::MenuEntry { label: tool.label.into(), command: cmd.into(), params: params(p), shortcut: None, alt_shortcuts: vec![] };
    crate::menus::entry_enabled(app, &e)
}

/// A free file name on the Desktop (or home folder) for the active comp's current frame.
fn quick_frame_path(app: &EffectcraftApp) -> Option<std::path::PathBuf> {
    let home = std::path::PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?);
    let dir = if home.join("Desktop").is_dir() { home.join("Desktop") } else { home };
    let comp = app.session.active_comp_id().and_then(|id| app.session.project.item(id)).map(|i| i.name.clone()).unwrap_or_else(|| "Frame".into());
    let safe: String = comp.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
    (1..10_000).map(|n| dir.join(format!("{} {n}.png", safe.trim()))).find(|p| !p.exists())
}

fn run(app: &mut EffectcraftApp, ctx: &egui::Context, tool: &Tool) {
    let result = match &tool.act {
        Act::Run(steps) => {
            let mut r = Ok(Value::Null);
            for (cmd, p) in steps.iter() {
                r = crate::menus::invoke(app, ctx, cmd, params(p));
                if r.is_err() {
                    break;
                }
            }
            r.map(|_| format!("{}: {}", tr("Ty's Tools"), tr(tool.label)))
        }
        Act::QuickSaveFrame => match quick_frame_path(app) {
            Some(path) => {
                let shown = path.display().to_string();
                crate::menus::invoke(app, ctx, "comp.saveFrameAs", json!({"path": shown})).map(|_| format!("{} {shown}", tr("Saved frame to")))
            }
            None => Err(tr("No Desktop or home folder to save the frame in").into()),
        },
    };
    app.ui.status = result.unwrap_or_else(|e| e);
}

/// Ty's Tools panel.
pub fn show(app: &mut EffectcraftApp, ui: &mut egui::Ui, rect: Rect) {
    let t = app.tokens;
    // Light-blue outline, as on Ty's Curves (the theme's light accent).
    ui.painter().with_clip_rect(rect).rect_stroke(rect.shrink(1.0), 4.0, Stroke::new(2.0, t.accent_hover), egui::StrokeKind::Inside);
    let inner = rect.shrink(10.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
    egui::ScrollArea::vertical().id_salt("quick-tools-scroll").show(&mut child, |ui| body(app, ui, &t));
}

fn body(app: &mut EffectcraftApp, ui: &mut egui::Ui, t: &Tokens) {
    let mut st = app.ui.quick_tools.clone();
    offer_added(&mut st);
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(tr("One-click actions")).color(t.text_dim));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let r = ui.selectable_label(st.editing, if st.editing { tr("Done") } else { tr("Edit") });
            app.auto.add("quickTools.edit", r.rect, "Edit");
            if r.clicked() {
                st.editing = !st.editing;
            }
        });
    });
    ui.add_space(6.0);
    if st.editing {
        edit_list(app, ui, t, &mut st);
    } else {
        grid(app, ui, t, &st.buttons);
    }
    app.ui.quick_tools = st;
}

/// The chosen buttons as tiles that stretch to fill each row.
fn grid(app: &mut EffectcraftApp, ui: &mut egui::Ui, t: &Tokens, keys: &[String]) {
    let tools: Vec<&Tool> = keys.iter().filter_map(|k| TOOLS.iter().find(|tl| tl.key == k)).collect();
    if tools.is_empty() {
        ui.label(egui::RichText::new(tr("No buttons: click Edit to choose some")).size(11.0).color(t.text_faint));
        return;
    }
    let width = ui.available_width();
    let gap = ui.spacing().item_spacing.x;
    let cols = (((width + gap) / (96.0 + gap)).floor() as usize).max(1);
    let size = vec2(((width - gap * (cols - 1) as f32) / cols as f32).max(60.0), 34.0);
    let ctx = ui.ctx().clone();
    let mut clicked: Option<&Tool> = None;
    for row in tools.chunks(cols) {
        ui.horizontal(|ui| {
            for tool in row {
                let on = enabled(app, tool);
                let (r, resp) = ui.allocate_exact_size(size, if on { Sense::click() } else { Sense::hover() });
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, tr(tool.label)));
                app.auto.add(&format!("quickTools.{}", tool.key), r, tool.label);
                let hot = on && resp.hovered();
                let p = ui.painter().with_clip_rect(r);
                let bg = if resp.is_pointer_button_down_on() && on {
                    t.pressed
                } else if hot {
                    t.hover
                } else {
                    t.field_bg
                };
                p.rect_filled(r, 4.0, bg);
                p.rect_stroke(r, 4.0, Stroke::new(1.0, if hot { t.accent_hover } else { t.field_border }), egui::StrokeKind::Inside);
                p.text(r.center(), Align2::CENTER_CENTER, tr(tool.label), Tokens::ui(12.0), if on { t.text } else { t.text_faint });
                if resp.clicked() {
                    clicked = Some(tool);
                }
                resp.on_hover_text(tr(tool.hint));
            }
        });
    }
    if let Some(tool) = clicked {
        run(app, &ctx, tool);
    }
}

/// Edit mode: every available button with a checkbox to show it and arrows to reorder.
fn edit_list(app: &mut EffectcraftApp, ui: &mut egui::Ui, t: &Tokens, st: &mut crate::state::QuickToolsState) {
    ui.label(egui::RichText::new(tr("Tick the buttons to show; arrows change their order.")).size(11.0).color(t.text_faint));
    ui.add_space(4.0);
    // Shown buttons first, in their order, then the rest.
    let mut order: Vec<&'static str> = st.buttons.iter().filter_map(|k| TOOLS.iter().find(|tl| tl.key == k).map(|tl| tl.key)).collect();
    order.extend(TOOLS.iter().map(|tl| tl.key).filter(|k| !st.buttons.iter().any(|b| b == k)));
    let mut toggle: Option<&str> = None;
    let mut swap: Option<(usize, usize)> = None;
    for key in order {
        let Some(tool) = TOOLS.iter().find(|tl| tl.key == key) else { continue };
        let pos = st.buttons.iter().position(|b| b == key);
        ui.horizontal(|ui| {
            let mut on = pos.is_some();
            let c = ui.checkbox(&mut on, tr(tool.label)).on_hover_text(tr(tool.hint));
            app.auto.add(&format!("quickTools.show.{key}"), c.rect, tool.label);
            if c.changed() {
                toggle = Some(key);
            }
            if let Some(i) = pos {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let down = ui.add_enabled(i + 1 < st.buttons.len(), egui::Button::new("▼").small());
                    let up = ui.add_enabled(i > 0, egui::Button::new("▲").small());
                    if up.clicked() {
                        swap = Some((i, i - 1));
                    }
                    if down.clicked() {
                        swap = Some((i, i + 1));
                    }
                });
            }
        });
    }
    if let Some(k) = toggle {
        match st.buttons.iter().position(|b| b == k) {
            Some(i) => {
                st.buttons.remove(i);
            }
            None => st.buttons.push(k.to_string()),
        }
    }
    if let Some((a, b)) = swap {
        st.buttons.swap(a, b);
    }
    ui.add_space(6.0);
    if ui.button(tr("Reset to Defaults")).clicked() {
        st.buttons = default_buttons();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_list_gains_new_default_buttons_once() {
        let mut st: crate::state::QuickToolsState = serde_json::from_str(r#"{"buttons":["solid","camera","freeze"]}"#).unwrap();
        offer_added(&mut st);
        assert_eq!(st.buttons, ["solid", "camera", "light", "freeze"]);
        // Removed by the user, it stays removed.
        st.buttons.retain(|b| b != "light");
        offer_added(&mut st);
        assert!(!st.buttons.iter().any(|b| b == "light"));
    }
}
