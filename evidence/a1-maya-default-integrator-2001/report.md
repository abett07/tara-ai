# A1 Maya-default credit integrator — 2026-12-14 20:01 CST lane

Credits only: A1 credit 0. Task pin strict 1/10 M1 only pending G2
recount; live STATE G2 recount landed 20:02 CST recording strict
2/10 M1+G2 — A1 still 0 either way, no self-credit, no M2/M4 queue
jump. RELEASE HOLD, prod 3c1153c untouched, lead
9ccd08fb219dcb2f9fe514d8d4acf60d1ee37694 untouched (tracked-clean;
untracked evidence/lead-p0-lanes/ pre-existing). No merge into lead,
no cargo, no headed, no kill/delete/push/deploy/secrets/GLB binary.

## Light prep done on own branch

Branch feat/avatar-maya-default-1943, worktree
/run/media/gypsy/frr/tara-build/avatar-maya-default-1943.
Was HEAD 597a430 (patch 7472906, merge d54e312 tier6738bcc+Maya724f19a).
New prep commit 5782b6adfd3cc290def5ede93f818fb533cb46e1, tree
e247e2f5799c8c981ba9a0b5290b2f3a84b03a77, 4 files +13/-5, zero GLB:
- src/ui/dialogs.rs: lead Cancel/Done .focusable(true) additions
  verbatim from lead 9ccd08f (incl. Done comment). Maya open-button
  routing already carried lead rustfmt formatting, so resolved
  dialogs = this branch file wholesale: Maya -> open_human(widget,
  connected, low) at line 1967, blob -> avatar_web::open, plus
  Cancel/Done focusable. Resolved dialogs sha256
  e96fc143b4f03d17cfa21a6318744af8a2faff100baa1913856762ca3c0e6e04;
  lead dialogs sha256
  7b891107cca13a1aa37ad2c412fec8f88da09cf0d7b44fac7ff7119fb929f882.
  Exact resolution: evidence/a1-maya-default-integrator-2001/
  dialogs-resolution.patch (lead -> resolved); prep.patch
  (597a430 -> 5782b6a). Integrator instruction: on merge conflict
  take Maya side wholesale for src/ui/dialogs.rs; do not re-add
  focusable (already in), do not take lead open-button.
- Docs default-Maya fix: docs/Native 3D Avatars.md (default Maya
  char_maya_01/3d_human new/reset/unknown/missing, saved blob exact,
  custom unchanged, alternate companions, native still pending
  honestly labelled, default_for_agent rotation-only),
  prototypes/avatar-webgpu/README.md and docs/Avatar Three.js GLB.md
  (cloud.glb default only for direct blob-page open; app default
  Maya routed to human page).
- git diff --check PASS. Node human+gpu-tier reran light: 22/22 PASS
  exit 0. Cargo NOT_RUN (gate).
- merge-tree --write-tree vs lead 9ccd08f after prep: tree
  be3d80689c713f038a2ec924d45eb64404d83fa8, CONFLICT exactly one
  file src/ui/dialogs.rs (expected; resolution above). All other
  files auto-merge (app.rs, view.rs noted).

Behavior carried from 7472906 (unchanged): new/reset/unknown/missing
-> Maya char_maya_01, saved blob restores exactly, custom unchanged,
studio Maya, Alternate companions, open_human routing. Prior
evidence report sha256
acd17c33f24dc128edad3d52604895e051b29a2b4435776eb0d48fe00953c43e,
patch sha256
cb43f9945b4b8f38bf75daaf67e7648e772fa3b870fd92c9c0898de1637f0df0.

## Native Maya still/preview plan (no fake GLB)

Blocker unchanged: profile::default_avatar() (src/profile.rs:183)
and AvatarStudio default bytes are Cloud still (Selection::default
still, SIZE 256 RGBA); studio label honestly says native preview
pending. No maya.glb fabricated, Maya not shoehorned into blob
Selection.
Plan, in order, under sole heavy slot:
1. Bake identity still from real Maya human page
   (assets/avatar-human/index.html, ICT buffers lod0/1/2): headed
   capture at fixed mode=widget state=connected tier=low, fixed
   viewport/pose, transparent background; crop/resize to 256x256
   RGBA; record source commit, capture command, dimensions, alpha
   coverage, sha256. Alternative longer route: native CPU rasterizer
   over ICT vertices/indices/morphs mirroring avatar3d::still —
   only if bake likeness/quality fails owner eyeball.
2. Embed baked still as Maya identity asset (PNG/RGBA, not GLB);
   default_avatar() returns Maya still; studio default pixels Maya;
   saved blob still exact, custom unchanged, unknown -> Maya with
   stale blob bytes cleared (already in storage logic).
3. Studio preview: Maya still in live viewport + honest label
   (live via Open MAYA open_human); blob alternate keeps native
   live poll. AT label updates from pending to Maya preview.
4. Proof: focused cargo avatar3d/profile/avatar_web/storage/app/
   view, cargo avatar_web, node human+gpu-tier, headed Maya widget
   + studio + one saved-blob alternate screenshot with hashes,
   binary sha, exact HEAD/tree, exit codes/counts. Owner eyeball
   likeness before any A1 credit; restore/AT/art/dual gates owed.

## Gate polls (bounded wait 20:01-20:30 CST, PASSx2 0/2)

Required: queue order, sole heavy.lock, MemAvailable>6GiB,
SwapFree>2GiB, cargo0, rustc0, Brave0/headed serialize free, load
falling, root+frr>15GiB exact (16106127360B), tracked-clean.
- 20:01 root 7.7G frr 3.8G cargo/rustc running load 7.08 FAIL.
- 20:04 root 8249831424B frr 0B avail (bavail 0, reserved only)
  cargo0 rustc0 Brave10 load falling FAIL; frr writes impossible.
- 20:12 root 14125309952B frr 27561734144B cargo0 rustc0 Brave10
  lock held 702475 load 2.52 FAIL (root/Brave/lock). Prep commit
  made in this window on own branch only.
- 20:15 root 23580069888B frr 33778081792B Mem 12163932kB Swap
  5271092kB cargo1 rustc2 Brave10 lock held FAIL.
- 20:18-20:27 disk PASS both, Mem/Swap PASS, but cargo/rustc
  recurring, Brave10 persistent, heavy.lock held 702475 + waiters,
  load rising at times FAIL.
- 20:30 root 27723849728B frr 33775173632B Mem 12415024kB Swap
  5259604kB load 4.31 rising cargo1 rustc0 Brave10 lock held
  702475+waiters FAIL.
Home lane /home/gypsy/tara-tmp/a1-maya not used (root gate failed
at start; queue/lock never cleared). Duplicate replacement lane
AVATAR-MAYA-CREDIT-REPL-2019 noted in STATE; no duplicate heavy.

## Blocker / next

Exact blocker: sole-slot queue (heavy.lock held + waiters, M2/M4
ahead, Brave10 headed serialize not free, cargo recurring, load
rising) — merge/cargo/headed NOT_RUN, A1 credit 0.
Next: queue order drains, Brave0/headed serialize free, fresh
guard PASSx2 60s apart, sole flock heavy.lock, resolve dialogs by
taking Maya 5782b6a side wholesale, merge into then-live lead only
as sole integrator, run listed focused tests + cargo avatar_web +
headed Maya widget/studio + blob-alternate screenshots, native
still bake above, owner eyeball, dual gates — credit only then.
