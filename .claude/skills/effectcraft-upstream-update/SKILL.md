---
name: effectcraft-upstream-update
description: Bring the newest official EffectCraft (storytold/effectcraft) into Ty's fork and keep Ty's own tools on top, then run the Claude ↔ Codex review loop and reinstall on Ty's Mac. Use when Ty says "update EffectCraft", "get the new version", "pull the official update", "sync with upstream", or runs /effectcraft-upstream-update.
---

# EffectCraft upstream update: new official version + Ty's tools on top

Ty's fork started as a one-commit copy of official EffectCraft, so git does not know the two are
related. This skill adds each new official version as an **import commit** on top of the last
one, then merges it into Ty's branch, so git can tell Ty's changes from upstream's (a real
3-way merge). Talk to Ty as in [`../effectcraft-tweaks-and-plugins/SKILL.md`](../effectcraft-tweaks-and-plugins/SKILL.md):
brief, bullets, analogies. Read that file too: its setup table, rules and "What lives where".

## The pieces

| Thing | What it is |
|---|---|
| [`upstream.txt`](upstream.txt) | the official commit the fork was last updated to (one line) |
| `review-base` | the last import commit; PR #4's base, so Codex sees only Ty's changes |
| import commit | the official tree as a commit whose parent is the previous import |
| `claude/lucid-carson-me0ep8` | Ty's branch; it only ever moves forward (Ty's Mac runs `git pull`) |

## Steps

1. **Ask first.** This moves `review-base` and Ty's branch: tell Ty what's new (version, number
   of official commits) and get his yes before pushing anything.
2. **Fetch:** `git fetch https://github.com/storytold/effectcraft main`; `UP=$(git rev-parse FETCH_HEAD)`.
   If `UP` equals `upstream.txt`, say there's nothing new and stop.
3. **Import commit:** `git fetch origin review-base claude/lucid-carson-me0ep8`, then
   `IMP=$(git commit-tree "$UP^{tree}" -p origin/review-base -m "Import EffectCraft source from storytold/effectcraft (${UP:0:9})")`.
4. **Merge:** on a branch from `origin/claude/lucid-carson-me0ep8`, `git merge --no-ff $IMP`.
   For each conflict (`git diff --name-only --diff-filter=U`):
   - Keep every Ty feature (see "What lives where") working.
   - Take upstream's code for everything else.
   - If upstream fixed the same bug its own way, keep upstream's fix and Ty's test (the test
     proves the behaviour), and drop Ty's copy of the fix.
   - Never weaken or delete a test to make it pass.
5. **Workflows:** list `.github/workflows` changes in the merge. Ty disabled the scheduled
   **Release** (and wants scheduled upstream jobs quiet): check new scheduled workflows with
   `gh api repos/tdez20/effectcraft/actions/workflows` and tell Ty about any that will run.
6. **Check:** `cargo xtask ci --affected` in the background (or fmt, clippy, tests for the crates
   that conflicted, plus `effectcraft-ui-egui` lib tests). Builds are slow: run in the
   background, scoped. Fix what fails; a failure that also fails on official main is not ours,
   so name it and move on.
7. **Commit** the merge as `chore: update to official EffectCraft <version> (<UP short>)` with the
   session trailer, and write `UP` into `upstream.txt` in the same commit.
8. **Push** (after Ty's yes): `git push origin $IMP:review-base` (a fast-forward: the import's
   parent is the old base) and the merge to `claude/lucid-carson-me0ep8` (also a fast-forward).
   Both are fast-forwards; never force-push.
9. **Review loop:** post [`../effectcraft-tweaks-and-plugins/codex-brief.md`](../effectcraft-tweaks-and-plugins/codex-brief.md)
   on PR #4 and run the loop from the other skill until Codex and CI are clean.
10. **Mac:** tell Ty to quit EffectCraft (Cmd+Q) and run
    `cd ~/EffectCraft-dev && git pull && bash install-on-mac.sh`.
    Never install the official download or accept its in-app update: it replaces Ty's build
    and his tools disappear (the 0.27.0 download on Dec 20 did exactly that).

## Notes

- The first update (from `776524b`, 1,546 official commits later) had 10 conflicting files:
  roto, relink, file_more, keyframe tests, text, panels, effects presets, viewer, viewer/view,
  docs/effects.md.
- After a merge, Ty's tools must still show: Window ▸ Ty's Curves, Window ▸ Ty's Tools, and
  the Ty's Presets folder in Effects & Presets. Check that the UI tests covering them pass.
