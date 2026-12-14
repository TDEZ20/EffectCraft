# Ty's Tools — user manual

A short guide to each tool added on this branch: how to use it, and which After Effects tool or
plug-in it is meant to feel like.

| Tool | Where | Modelled on |
|---|---|---|
| Grouping Alignment marks | Viewer, text layers | AE's per-character anchor marks |
| Vertical number scrub | Every blue number field | AE's number scrubbing |
| Ty's Curves | Window ▸ Ty's Curves | The *Flow* ease-curve plug-in |
| Ty's Tools | Window ▸ Ty's Tools | The *Prime Tools* button panel |
| Ty's Glow | Effect ▸ Stylize (also Ty's Presets) | The *Deep Glow* plug-in |
| Ty's Shake | Effect ▸ Distort (also Ty's Presets) | Shake plug-ins such as *Shake Generator* |
| `install-on-mac.sh` | Repo root | — |

Ty's effects also live in their own **Ty's Presets** folder: in the Effect menu, the layer
right-click menu, and the Effects & Presets panel.

---

## Grouping Alignment marks (text)

*Like:* AE's small X marks that show each letter's anchor when a text animator uses
**Anchor Point Grouping: Character**.

- Select a text layer with an Animator.
- In the Animator's More Options, set **Anchor Point Grouping** to **Character**.
- An **X** appears at the bottom of each letter: that's the point each letter rotates and scales around.
- **Drag any X** in the viewer to move all of them together (it edits **Grouping Alignment**).
- Or drag the blue **Grouping Alignment** numbers in the timeline; both stay in sync.
- To spin single letters, use the **Animator's** Rotation (turn on **Enable Per-character 3D**
  for X/Y rotation), not the layer's Transform rotation.

## Vertical number scrub

*Like:* AE's blue "scrubby" numbers.

- Drag a blue number **left/right or up/down**.
- Up or right raises it; down or left lowers it.

## Ty's Curves (easing panel)

*Like:* **Flow** — a curve editor for keyframe easing, with presets.

- Open **Window ▸ Ty's Curves**.
- Select two or more keyframes in the timeline.
- Drag the two blue handles in the graph to shape the ease.
  - Steep start = fast start; flat start = slow start.
- Click **Apply** (or turn on **Live** to apply as you drag).
- **In / Out / Both** (the Apply-to choice) picks which side of each keyframe gets the ease.
- **Presets**: click one of the built-in curves (Ease In, Ease Out, Back, and more).
- **Save** keeps your own curve in the preset list.
- **From Keys** loads the curve already on the selected keys; **Copy** copies it as text.
- The panel reflows: wide puts the graph and presets side by side, narrow stacks them.

## Ty's Tools (button panel)

*Like:* **Prime Tools** — one-click buttons for jobs you'd normally dig through menus for.

- Open **Window ▸ Ty's Tools**. Each button acts on the selected layer(s).
- Buttons:
  - **Pre-Compose**: puts the selection in its own comp.
  - **Center** / **Center Anchor**: centres the layer, or its anchor point.
  - **Fit to Comp**: scales the layer to fit the comp.
  - **Solid**, **Null**, **Shape**, **Adjustment**, **Camera**, **Light** (a point light), **Text**: add a new layer of that kind.
  - **Freeze Frame**: holds the frame at the playhead.
  - **Flip H** / **Flip V**: mirrors the layer horizontally or vertically.
  - **Mirror Copy**: duplicates the layer and flips the copy.
  - **Duplicate** / **Split**: copies the layer, or cuts it at the playhead.
  - **Gaussian Blur** / **Lens Blur**: adds that blur effect.
  - **Save Frame…**: saves a still image of the current frame, asking where.
  - **Quick Save**: saves a PNG straight to your Desktop as "Comp Name 1.png", "… 2.png", and so on.
- Greyed-out buttons don't apply right now (for example, no layer is selected).
- **Edit** mode: tick the buttons to show, use the arrows to reorder, then click **Done**. **Reset to Defaults** restores the original set.

## Ty's Glow (effect)

*Like:* **Deep Glow** — a realistic glow with a hot core and a long, soft falloff.

*How it works:* instead of one blur, it stacks many blurs, each twice as wide as the last, and adds
them together.

- Analogy: a street lamp in fog, with a bright halo close in and a faint haze that carries far.
- It works in linear light, so bright parts bloom the way real light does.

To use it:

- Select a layer ▸ **Effect ▸ Stylize ▸ Ty's Glow**.
- Controls:
  - **Radius**: how far the glow reaches. Big values are fine.
  - **Exposure**: brightness in stops. +1 doubles it, −1 halves it.
  - **Threshold**: only parts brighter than this glow. 0 means everything glows.
  - **Threshold Smoothness**: a soft edge (high) or a hard cut-off (low) at the threshold.
  - **Falloff**: 50 is natural. Lower gives a tight core; higher gives a wide haze.
  - **Aspect Ratio**: 1 is round. Toward 2 the glow stretches sideways (anamorphic streak); toward 0, up and down.
  - **Chromatic Spread**: red spreads wider and blue stays tighter, for warm fringes.
  - **Tint** / **Tint Amount**: colours the glow.
  - **Source Opacity**: 0 shows the glow only, useful to stack under the original.
  - **Blend**: **Add** is the brightest; **Screen** is softer and won't blow out.
- Tip: on text or neon lines, try Radius 300, Exposure 1, Threshold 0.
- Tip: on footage, raise **Threshold** so only the highlights glow.

## Ty's Shake (effect)

*Like:* camera-shake plug-ins such as Universe **Camera Shake** and Sapphire **S_Shake** (also `wiggle()`, but without expressions).

- Select a layer (or an **adjustment layer** to shake everything below it).
- Choose **Effect ▸ Distort ▸ Ty's Shake**. It moves on its own; no keyframes needed.
- Controls:
  - **Amplitude**: how far it moves, in pixels.
  - **Frequency**: shakes per second. Low for handheld (2–6), high for impacts (15+).
  - **Smoothness**: rounds off sharp moves. 0 is raw and twitchy; 50 is a gentle handheld feel; 100 is a slow, floaty drift.
    It also makes the shake a little smaller, so raise Amplitude if you need more.
  - **Rhythm**: 0 is fully random. Toward 100 the shake becomes a steady wave, like an engine rumble or a heartbeat.
  - **Rotation**: how much it tilts, in degrees.
  - **Zoom**: adds a small push in and out.
  - **Horizontal** / **Vertical**: turn shaking down on either axis (0 turns it off).
  - **Style**: **Smooth** for handheld drift, **Jagged** for hits and explosions.
  - **Detail**: adds faster, smaller jitter on top.
  - **Scale Up to Hide Edges**: zooms in so the layer's edges never show. Use about 110% on adjustment layers.
  - **Mirror Edges**: fills the gaps at the edges with a mirror image instead, with no zoom needed.
  - **Motion Blur**: blurs the movement like a real camera shutter.
  - **Random Seed**: a different but repeatable shake.
- For a subtle shake, try Amplitude 8, Frequency 2, Smoothness 70.
- To ramp the shake in or out, keyframe **Amplitude** (0, then 30, then 0).

## Camera tools in every view (3D)

*Like:* After Effects, where Orbit, Pan and Dolly work in whichever view you drag in.

- Set **View Layout** to 2 or 4 views.
- Pick any camera tool (Orbit, Pan, Dolly) and drag in **any** view:
  - **Custom View 1/2/3** or **Front/Top/Left/...**: moves that view only (nothing is keyframed).
  - **Active Camera**: moves the actual camera layer (undoable).

## Gradients on extruded shapes (3D)

- Shape layers keep their **Gradient Fill / Gradient Stroke** when extruded (Geometry Options ▸ Extrusion Depth).
- The front and back show the gradient as drawn; the sides carry the colour of their edge.
- **Effects and layer styles** (Gradient Ramp, 4-Color Gradient, Gradient Overlay, and others) now show on extruded layers too: the front shows the layer's flat look, and the sides take the edge colours.
- A surface given its own colour (Front/Side/Bevel/Back colour items) still uses that colour.

## `install-on-mac.sh`

Builds and installs EffectCraft as `/Applications/EffectCraft.app`. The old app goes to the Trash.

```bash
cd ~/EffectCraft-dev && git pull && bash install-on-mac.sh
```

- First run installs Xcode tools and Rust if they're missing.
- Builds take a few minutes.
- Your project files keep working in the new version.
