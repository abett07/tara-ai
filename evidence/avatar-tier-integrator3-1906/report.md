# Avatar tier integrator3 — 2026-12-14 19:06–19:12 CST

Queue lane with explicit parent approval to process content. Own branch
`feat/avatar-tier-blob-resolve-1852`, worktree
`/run/media/gypsy/frr/tara-build/avatar-tier-blob-resolve-1852`,
HEAD `0ceb86c248a9d1180a1bec92cfb020b64692c0de` at start (clean),
merge `8f1d105` = lead `5c00d134c78fbdd2edce301541b88dc0e3f8106a` +
tier `d1c492d`, evidence `b2457cc` + `0ceb86c`.
Lead verified unchanged `5c00d13`, tracked clean except untracked
`evidence/lead-p0-lanes/`. Strict P0 1/10 M1 only, RELEASE HOLD,
credit 0, prod `3c1153c` untouched. No merge to lead, no push, no
paid, no kill, no secrets, nothing fabricated.

## Guard wait — resources PASS, sole slot TAKEN (light outcome)

Criteria: MemAvailable > 6291456 kB, SwapFree > 2097152 kB,
load falling, root/frr > 15G, cargo 0, rustc 0, Brave 0,
heavy.lock free, PASSx2 60s apart, then claim sole slot.

- 19:08:57 CST: load 1.78, MemAvailable 12119908 kB,
  SwapFree 5787444 kB, root 25G, frr 16G, cargo 0, rustc 0,
  Brave 10 other-lane. Resources PASS, sole FAIL (Brave).
- 19:10:02 CST (65s later): load 1.48 falling,
  MemAvailable 10613200 kB, SwapFree 5787964 kB, root 25G,
  frr 18G, cargo 1, rustc 1, Brave 10, heavy.lock held/queued
  (fuser 371317 373623 387948 387953: I1 requal + flock-queued
  cargo). Resources PASS, sole FAIL.
- Extra monitor 19:10:51 and 19:11:56: cargo 1, rustc 1,
  Brave 10 both; MemAvailable 10152440 → 11806000 kB;
  heavy.lock still held/queued. STATE also shows sole slot
  claimed 19:07 by SWARM2-RESPAWN-P0A-M2M4-RERUN-WATCHER-1907
  and frontend flock pid 373623 running.

Verdict: guard resources PASSx2, sole-slot FAILx2+. Slot NOT
claimed by this lane. Focused cargo NOT_RUN, headed gate 12 /
RTX gpuTier NOT_RUN, screenshots NONE (not fabricated) — all
owed under a future sole slot, per instruction cargo/headed
only on guard PASSx2 + cargo0/Brave0 sole slot.

## Light re-verification (this lane)

- Ancestry: lead `5c00d13` ancestor of HEAD exit 0; tier
  `d1c492d` ancestor exit 0.
- `git diff --check 5c00d13..HEAD` PASS. Diff vs lead 13 files
  +1211/-289, zero GLB changes (dialogs keep-both in `8f1d105`,
  gpu-tier.js + allowlist, materials wiring, evidence reports).
- Node `--check` gpu-tier.js + avatar-threejs.js PASS;
  node tests gpu-tier + avatar-materials + avatar-wiring +
  frame-budget: 37/37 PASS (nice -n 19).

## FF decision: NO fast-forward / NO merge to lead now

1. Sole slot taken (above); focused cargo + headed gate 12/RTX
   proof still owed — integrating before them would be a claim
   ahead of evidence.
2. Queue order (integration-queue-auditor5, 19:05): avatar
   `b2457cc` is position 4 — A1 `633c300` → frontend `ea77da9`
   → frontend `5d65dea` → avatar. `5d65dea` before avatar is
   clean; avatar before `5d65dea` creates a dialogs.rs conflict.
   Jumping the queue for a tempting FF is strictly worse.
3. Maya-default violation still open (below) and GLB regen is a
   separate owner-decision lane; neither is fixed by this merge.

When predecessors land: re-verify merge-tree vs new lead (FF
only if lead is still `5c00d13`; otherwise merge-resolve),
guard PASSx2 60s apart with cargo0/rustc0/Brave0 + heavy.lock
free, claim sole slot in STATE first, focused cargo
(avatar_web/profile/dialogs), headed premium gate 12 + RTX
gpuTier screenshots, then integrate. Credit stays 0 until
cargo + headed pass and dual/credit gates run.

## Maya-default plan (carried, not claimed fixed)

Policy: Maya human bust `c552792` is default; blobs alternate
only. Current HEAD still defaults Cloud — verified this lane:
`src/avatar3d.rs:433` pins `Selection::default` = "Cloud",
V1 presets Cloud/Bean/Frog/Star, no Maya in avatar3d/profile/
avatar_web. Full site inventory in
`evidence/avatar-tier-blob-resolve-1852/report.md`.
Sequence: (1) land Maya `c552792` rebased on this branch, keep
both avatar_web allowlist entries + both test sets; (2) explicit
Maya default identity separate from blob Selection indices;
(3) repoint new/reset/unknown/missing-param to Maya, studio
opens on Maya, blobs under "Alternate companions";
(4) saved blob selections + custom uploads restore unchanged;
(5) acceptance unit/node tests + cargo under sole slot + headed
Maya widget/studio and one blob-alternate screenshot.

## GLB regen plan (carried, do not merge blob binaries)

Generator `scripts/build-avatar-pack.py` is source of truth;
9 GLBs are outputs, never pick a binary side. `cfe545d`
merge-tree conflicts 13 paths (9 GLB + docs + README +
avatar-threejs.js + build script, add/add avatar_web.rs);
`bc73ba5` conflicts 14. Plan: branch from integrated avatar
stack, port `bc73ba5` script/materials diff onto lead script
preserving lead/66a402a shape fixes, regenerate once, prove
determinism (run twice, 9 hashes stable), inventory each GLB
(magic/nodes/materials/morphs/clips/sockets/size) vs lead and
bc73ba5, render front/three-quarter/widget previews, commit
script + 9 regenerated GLBs + previews atomically. Copy
bc73ba5 binaries only if the ported script reproduces them
byte-for-byte or owner explicitly accepts copied binaries.

## Next

Sole integrator in queue order above; avatar slot only when
cargo0 + Brave0 + heavy.lock free + guard PASSx2, claim first,
focused cargo, headed gate 12/RTX screenshots, then integrate
decision. Then Maya-default lane, then GLB regen lane.
No merge-lead/push/Brave-launch/paid/kill/secrets from here.
