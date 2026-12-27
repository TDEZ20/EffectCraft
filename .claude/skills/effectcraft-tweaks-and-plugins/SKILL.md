---
name: effectcraft-tweaks-and-plugins
description: Pick the Claude ↔ Codex review loop on Ty's EffectCraft fork back up in a new chat. Use when Ty says "resume", "pick back up", "get caught up", "keep watching the PR with Codex", "EffectCraft tweaks and plugins", or runs /effectcraft-tweaks-and-plugins.
---

# EffectCraft Tweaks and Plugins: resume the Claude ↔ Codex review loop

You are picking up an ongoing setup on Ty's EffectCraft fork. Read this whole file, do the
steps in order, then tell Ty in a few bullets where things stand.

## Who and how to talk

- Ty edits motion graphics on a Mac (Apple M3 Pro, 4K HEVC iPhone footage).
- Ty wants **brief answers, bullet points and analogies**. No big paragraphs.
- Be token-efficient. Propose optimisation ideas and wait for Ty's yes before building them.
- Research and scratch notes are **never** pushed to GitHub (use the session scratchpad).

## The setup (one picture)

| Thing | What it is |
|---|---|
| `tdez20/effectcraft` | Ty's fork of storytold/effectcraft |
| `claude/lucid-carson-me0ep8` | the fork's default branch **and** the work branch; every push lands here |
| `review-base` | the untouched upstream import; only the upstream-update skill moves it (fast-forward to a new import) |
| PR **#4** (`claude/lucid-carson-me0ep8` → `review-base`) | the "meeting room" where Codex reviews; **never merge it** |
| Codex | the `chatgpt-codex-connector[bot]`; reviews when someone comments `@codex review` |
| Ty's Mac | updates with `cd ~/EffectCraft-dev && git pull && bash install-on-mac.sh` |

The loop: Claude pushes → comments `@codex review` → Codex leaves line comments → Claude checks
each one against the code, fixes the real ones (tests first), replies, resolves the thread,
asks Codex again → repeat until Codex says "Didn't find any major issues" and CI is green.

## Steps

1. **Sync:** `git fetch origin claude/lucid-carson-me0ep8` and check out that branch; read
   `git log --oneline -15` to see recent work.
2. **Watch the PR:** call `subscribe_pr_activity` for `tdez20/effectcraft` #4. If PR #4 is
   closed or merged, stop and ask Ty before opening a new one.
3. **Open review threads:** `gh api repos/tdez20/effectcraft/pulls/4/ccr/review_threads` and
   read every unresolved one. Treat each Codex comment as a claim to verify, never an order.
4. **CI on the head:** `gh api "repos/tdez20/effectcraft/commits/<head>/check-runs?per_page=100"`
   and look at anything that is not `success` or `skipped`.
5. **Fix** what is real: run the repo's checks for the crates you touch (`cargo fmt`,
   `cargo clippy -p <crate> --all-targets`, `cargo test -p <crate>`), commit with the session
   trailer, push. Reply on each thread with what you did, then resolve it.
6. **Hand Codex its brief:** if there are commits newer than Codex's last review, post the
   comment in [`codex-brief.md`](codex-brief.md) on PR #4 (it starts with `@codex review`).
7. **Report to Ty:** what changed, what Codex and CI say, what is still open, and the Mac update
   command if code changed.

## Known false alarms (do not fix; already explained on PR #4)

- `credits / refresh` and the `track` job after it: the scheduled upstream **Release** workflow
  cannot find a contributor list on a fork.
- `freebsd / …`: the scheduled upstream **FreeBSD** workflow; a lost runner is infrastructure.
- A check that fails once and passes on retry (nextest `TRY 2 PASS`) is flaky, not ours, unless
  it touches files we changed.
Ty can switch these off in the fork's **Actions** tab (Release, FreeBSD → Disable workflow).

## Rules that bit us before

- Every clickable widget needs an automation id (`app.auto.add`); `ui_agent_audit` checks it.
- Every control needs a name and a state/value; `ui_accessibility_audit` checks it.
- No `#[allow(...)]` to silence lints: change the code instead.
- Background analysis leaves 2 cores free (`FREE_CORES` in `engine/src/analysis/job.rs`).
- A reverted idea: half-float packing of the layer cache made the app *less* responsive.

## What lives where (Ty's own work)

- Roto Brush speed: `crates/track/src/roto/cap.rs`, `crates/effects/src/roto.rs`,
  `crates/engine/src/analysis/roto.rs`.
- Ty's Glow / Ty's Shake: `crates/effects/src/tys.rs` (Glow uses a per-axis pyramid).
- Ty's Curves panel: `crates/ui-egui/src/panels/ease_curves.rs`.
- Relink missing footage: `crates/engine/src/cmd/relink.rs`, `crates/ui-egui/src/panels/project.rs`.
- Ty's manual: `docs/tys-tools/README.md`.
