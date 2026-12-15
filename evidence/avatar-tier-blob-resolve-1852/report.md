# Avatar tier/blob resolver — 2026-12-14 18:52 CST lane

Branch `feat/avatar-tier-blob-resolve-1852`, worktree
`/run/media/gypsy/frr/tara-build/avatar-tier-blob-resolve-1852`.
Merge commit `8f1d105ff996ad9809395c1ca0da783df975568f`, parents
lead `5c00d134c78fbdd2edce301541b88dc0e3f8106a` + tier
`d1c492d4a1bef75866f194ec756b339fd91418fe`. Lead not merged into,
nothing pushed, prod untouched, strict P0 1/10, RELEASE HOLD, credit 0.
Premium gates 1-11 PASS / gate 12 PARTIAL carried; headed proof owed.

## Guard (cargo/headed)

- 18:55 CST: MemAvailable 5073984 kB (<6 GiB), SwapFree 214896 kB
  (<2 GiB), load 58.09 rising, cargo 0, rustc 0, root 25G, frr 19G.
  Guard FAIL.
- 18:58 CST: MemAvailable ~10.4 GiB, SwapFree ~7.0 GiB, load falling,
  but cargo+rustc active in another lane (target-frontend6), so no sole
  slot. Guard FAIL for this lane.
- Cargo and headed/Brave NOT_RUN. No kill, no paid service, no secrets.

## Tier dialogs resolution (only conflict, 5 hunks, keep-both)

Merge-tree lead+tier conflicted only in `src/ui/dialogs.rs`, as
predicted. Resolved in `avatar_studio`:

1. Tab radius: premium 22.0 (44px height on both sides).
2. Palette: lead wrap-to-two-rows, outer 44x44 touch target,
   `COLOR_NAMES` labels. Premium 44px intent is met by the outer
   target; its single-row `Color N` form was not taken.
3. Live viewport: premium gradient/glow stage wrapping the lead
   element, keeping lead `role("img")` + pose/held-still label.
4. Pose pills: lead radiogroup/radio/label/checked/a11y_selected plus
   premium radius 22, selected fill, accent border.
5. Motion button: lead h(44.0) + a11y_selected (premium had h only).

Auto-merged premium/tier parts kept: gradient card, selected-shape
glow, `gpu-tier.js` + allowlist entry, materials wiring, removal of
`avatar-style.js`. `avatar-wiring.test.mjs` touch-target window widened
(pose key now precedes a11y label lines before h(44)) and pins lead
tablist/COLOR_NAMES/pose-radiogroup/viewport-img retention.
`rustfmt --edition 2024 --check src/ui/dialogs.rs` PASS (parse/format
proof only, not a compile). `git diff --check` PASS. Merge-tree
lead vs HEAD now clean (tree d67b2e98). Diff vs lead: 11 files,
+1015/-289, zero GLB changes.

Node (light, nice -n 19): `--check` gpu-tier/avatar-threejs/
avatar-materials PASS; `--test` gpu-tier + avatar-materials +
avatar-wiring + frame-budget = 37/37 PASS (first run 36/37 on the
wiring window above; fixed and reran).

## Blob-default policy: current violation, exact fix prepared

Policy: Maya (human bust, lane `c552792`) is the default target; blob
companions are alternate only. This branch does NOT fix the default:
Maya is not in lead, and renaming Cloud or pointing a default URL at a
nonexistent maya.glb would be a false fix. Current blob-default sites
in HEAD (all must change in the Maya-default lane):

- `src/avatar3d.rs:51` Selection::default shape 1 = Cloud;
  `:33` V1_PRESETS [Cloud, Bean, Frog, Star] picker order;
  `:41` next_v1_preset legacy fallback = Cloud;
  `:70-72` default_for_agent rotates new agents across blob presets;
  tests `:432-433,457-467` pin Cloud/blob defaults.
- `src/profile.rs:20,60` new/reset profile = Selection::default;
  `:111,115` AvatarStudio default still + shape 1;
  `:171` default_avatar = Cloud still; `:148,160` choose/variation
  restricted to blob presets.
- `src/app.rs:2153` new agent = default_for_agent (blob rotation).
- `src/avatar_web.rs:157-162` avatar_url unknown character -> "cloud";
  test `:347` expects character=cloud.
- `assets/avatar-web/index.html:61` title Cloud; `:87` Cloud first;
  `:91` missing/invalid character param -> 'cloud'.
- `prototypes/avatar-webgpu/avatar-threejs.js:45` DEFAULT_GLB_URL
  cloud.glb; `:48,54` glbUrlForCharacter/characterFromGlbUrl unknown
  -> 'cloud'.
- `prototypes/avatar-webgpu/avatar-materials.js:47` DEFAULT_CHARACTER
  'cloud' (palette fallback :53,59,331,377).
- `prototypes/avatar-webgpu/index.html:43`, `measure.html:8` proof
  pages default 'cloud'.
- `src/ui/dialogs.rs` Characters grid = V1_PRESETS only; Variation tab
  cycles blob presets ("Cycle through the bundled Cloud, Bean, Frog
  and Star presets").
- Docs: `docs/Native 3D Avatars.md:8-9` "Default cloud for new
  agents"; `prototypes/avatar-webgpu/README.md:32` "default cloud";
  `docs/Avatar Three.js GLB.md:26` cloud.glb lead-in.

Exact fix sequence (next lane, on top of this merge):

1. Land Maya from c552792 (assets/avatar-human + avatar_web allowlist
   + human_url) rebased onto this branch; expect avatar_web.rs
   append-append conflict with the gpu-tier allowlist entry — keep
   both, keep both test sets. Pruned buffers + Maya identity bake +
   headed widget/studio proof are c552792's stated gaps; default
   switch waits for them.
2. Add one explicit default identity (e.g. char_maya_01 with its own
   render type). Do not shoehorn Maya into Selection.shape indices;
   blob Selection stays the alternate-companion representation.
3. Repoint every site above: new profile/agent/reset/unknown
   character/unknown URL/missing param -> Maya; studio opens on Maya
   with blobs under an "Alternate companions" section; variation
   cycles accents/poses, not blob shapes, unless a blob is selected.
4. Migration: saved blob selections and custom uploads restore
   unchanged (alternate, not silently converted); only new/reset/
   unknown fall to Maya.
5. Acceptance: unit tests new/reset/unknown -> Maya, saved Cloud
   restores as Cloud, explicit blob render still works, custom upload
   unchanged; node wiring pin that no listed site defaults to cloud;
   cargo avatar/profile/avatar_web tests under guard+sole slot;
   headed Maya widget+studio and one blob-alternate screenshot.
   Credit stays 0 until that lane lands and is verified.

## GLB source-of-truth plan (no blind ours/theirs)

Generator `scripts/build-avatar-pack.py` is the source of truth; the
9 GLBs are outputs. Never resolve GLB conflicts by picking a side.

- Lead binaries are exactly 66a402a's (e.g. cloud bdb2532d, bean
  400501d6); lead script blob 85a02310. This merge kept them byte-for-
  byte (tier/premium binaries were the older ddfdc2a-base set).
- bc73ba5 (regen2) script blob 8a80810c, binaries all distinct (cloud
  ba2e1e5d); merge-tree vs lead conflicts: 9 GLB + README +
  avatar-materials add/add + avatar-threejs + build script.
- cfe545d (blob integrate) script 2085107f, binaries distinct again;
  conflicts: 9 GLB + README + avatar-threejs + build script +
  avatar_web add/add. Its shape lineage (5a5515e) is superseded by
  bc73ba5; do not merge cfe545d binaries or script.
- Plan: branch from this merge; port bc73ba5's script diff (482 lines
  vs lead) and materials diff (26 lines) manually onto the lead
  script, preserving lead/66a402a shape fixes; regenerate once;
  verify generator is deterministic (run twice, 9 hashes stable);
  inventory each GLB (glTF magic, nodes, materials, morphs, clips,
  sockets, size) against lead and bc73ba5; render front/three-quarter/
  widget previews; commit script + 9 regenerated GLBs + previews
  atomically. bc73ba5 binaries are the visual reference: copy them
  only if the ported script reproduces them byte-for-byte, or the
  owner explicitly accepts copied binaries — otherwise the
  regenerated set with explained hash deltas is the truth.

## Next

Sole integrator: fast-forward lead to 8f1d105 only after guard
PASSx2 60s apart + sole slot, then focused cargo (avatar_web/profile/
dialogs) and headed premium gate 12. Then Maya-default lane, then GLB
regen lane, in that order. No merge-lead/push/deploy from this lane.
