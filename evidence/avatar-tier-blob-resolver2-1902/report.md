# Avatar tier/blob resolver2 - 2026-12-14 19:02 CST

Own branch feat/avatar-tier-blob-resolve-1852, worktree avatar-tier-blob-resolve-1852.
Prior resolver merge 8f1d105 parents lead 5c00d13 + tier d1c492d, evidence b2457cc.
Lead still 5c00d13 at check time, tracked clean except untracked evidence/lead-p0-lanes.
Strict P0 1/10 M1 only, RELEASE HOLD, credit 0, prod untouched.
No merge to lead, no push, no Brave launch, no paid, no kill, no secrets.

## Light re-verification (resolver2)
- Ancestry: lead 5c00d13 ancestor of HEAD exit 0; tier d1c492d ancestor exit 0.
- Diff vs lead: 12 paths including prior evidence report; zero GLB changes.
- git diff --check lead..HEAD PASS.
- Node check gpu-tier.js + avatar-threejs.js PASS.
- Node tests gpu-tier + avatar-materials + avatar-wiring + frame-budget: 37/37 PASS.
- Dialogs conflict already resolved keep-both in 8f1d105 (5 hunks, see prior report);
  no re-merge needed, resolver2 does not duplicate it.

## Blob cfe545d - do not merge
- merge-tree HEAD + cfe545d exit 1, 13 conflict paths: 9 GLB binary +
  docs/Avatar Three.js GLB.md + prototypes README + avatar-threejs.js +
  scripts/build-avatar-pack.py, plus add/add src/avatar_web.rs in warnings.
- Plan unchanged: generator scripts/build-avatar-pack.py is source of truth,
  never pick a GLB side. Port bc73ba5 script/materials diff onto lead script,
  regenerate once, determinism run twice, inventory + previews, atomic commit.
  cfe545d binaries/script superseded, do not merge them.

## Blob-default / Maya policy
- Policy: Maya human bust c552792 is default; blobs alternate only.
- Current HEAD still defaults Cloud (src/avatar3d.rs Selection default shape Cloud,
  test line 433 pins it; V1 presets Cloud Bean Frog Star). This is a known
  violation, not claimed fixed here: Maya is not in lead, pointing default at a
  nonexistent asset would be false.
- Exact fix sequence and full site inventory in
  evidence/avatar-tier-blob-resolve-1852/report.md: land Maya c552792 rebased on
  this branch (keep both avatar_web allowlist entries), explicit Maya default
  identity separate from blob Selection indices, repoint new/reset/unknown to
  Maya, saved blob selections restore unchanged, acceptance tests + headed proof.

## Guard x2 - resources PASS, sole slot FAIL
- 19:03 CST: load 9.76/17.70/35.41 falling, MemAvailable 11700852 kB gt 6GiB,
  SwapFree 5873456 kB gt 2GiB, root 25G, frr 18G gt 15G, cargo 2 other, rustc active,
  Brave other lane active.
- 19:04 CST: load 5.94/15.59/33.86 falling, MemAvailable 11159912 kB,
  SwapFree 5929256 kB, root 25G, frr 18G, cargo 1 other, rustc 0, Brave 25 procs other.
- Verdict: guard resources PASSx2, sole slot FAILx2. Cargo and headed NOT_RUN
  from this lane, per instruction cargo/headed only guard PASSx2 sole slot.

## Next
Sole integrator only: when cargo 0 + Brave headed 0 + heavy.lock free and guard
PASSx2 60s apart, claim sole slot, focused cargo avatar_web/profile/dialogs on
this branch, headed premium gate 12 / RTX gpuTier proof, then ff lead decision.
Then Maya-default lane, then GLB regen lane, in that order.
