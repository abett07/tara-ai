# Avatar Maya-default fixer — 2026-12-14 19:43 CST lane

Credits first: credit 0. Strict P0 1/10 (M1 only), RELEASE HOLD,
prod 3c1153c untouched. No merge into lead, no push, no kill, no
delete of project files, no secrets, no paid service, no GLB change
or GLB merge. This lane does not claim headed/native Maya proof.

## Branch

- Branch `feat/avatar-maya-default-1943`, worktree
  `/run/media/gypsy/frr/tara-build/avatar-maya-default-1943`.
- Base: tier `6738bcc` merged with Maya `724f19a` in own branch
  only: merge commit `d54e312` (merge-tree tier+Maya was clean,
  tree `f2e3eb5`). Allowlist both verified in `src/avatar_web.rs`:
  gpu-tier entry (`/prototypes/avatar-webgpu/gpu-tier.js`) and Maya
  human entries (`/assets/avatar-human/index.html` + ICT buffers)
  coexist; both test sets kept
  (`embedded_assets_cover_page_renderer_vendor_and_glbs`,
  `embedded_human_assets_cover_maya_bust`).
- Patch commit `7472906bf53a7891b4cbbd212b897635a501627e`:
  9 files, +203/-76, zero GLB/binary changes.
- Patch file `evidence/avatar-maya-default-1943/maya-default.patch`
  (diff d54e312..7472906), 32829 bytes,
  sha256 `cb43f9945b4b8f38bf75daaf67e7648e772fa3b870fd92c9c0898de1637f0df0`.

## What the patch does

Policy implemented at identity/routing level: Maya is the default;
blob companions are alternate only; no fake maya.glb, Maya is not
shoehorned into blob Selection shape indices.

- `src/avatar3d.rs`: new `Identity { Maya, Blob(Selection) }`,
  `MAYA_ID = char_maya_01`, `Identity::default() = Maya`.
  `Identity::from_saved_id`: saved Maya stays Maya, saved known
  blob ID (incl. legacy Heart) restores exactly, unknown/empty ID
  falls back to Maya (never Cloud). `Selection::default_for_agent`
  is now documented alternate-rotation only and is no longer used
  to assign new agents.
- `src/profile.rs`: `Profile.character: Option<Identity>`.
  New profile and new Bot default to Maya (`render_type`
  `3d_human`, `avatar_id` `char_maya_01`); `reset_avatar` -> Maya;
  explicit blob `set_character` -> `Blob`; custom upload ->
  `None`/`2d_sprite`/`custom_<sha>` unchanged. `AvatarStudio`
  opens on Maya (`maya: true`); choosing a v1 preset or uploading
  leaves Maya; legacy shape choice does not; Maya variation cycles
  accent color only, never blob shapes.
- `src/storage.rs`: save writes `identity.id()`/`identity.color()`
  (Maya row `char_maya_01`, blob rows unchanged, custom no row).
  Restore uses `from_saved_id`: saved blob restores unchanged,
  saved Maya restores Maya, unknown saved ID -> Maya and stale
  still bytes/pixels are cleared. No-row + empty bytes (new) ->
  Maya; no-row + custom bytes -> custom unchanged.
- `src/app.rs`: `create_bot` no longer blob-rotates new agents
  (Bot::new is Maya). Studio open: saved blob selects that blob,
  Maya stays Maya, custom opens custom. Studio save: custom /
  Maya / blob respectively. Native live poll animates blob
  selections only; Maya has no native renderer yet (see blockers).
- `src/avatar_web.rs`: `avatar_url` explicit blob character keeps
  blob page; `maya`/unknown/empty route to
  `/assets/avatar-human/index.html?mode=widget&state=connected&tier=low`.
- `assets/avatar-web/index.html`: alternate-companion page only;
  Maya/missing/unknown character redirects to the Maya human page.
- `src/ui/dialogs.rs`: preset grid renamed "Alternate
  companions", no blob preset is checked/selected while Maya is
  selected, legacy note only for saved blob, variation copy says
  Maya stays selected, preview label honestly says native preview
  pending for Maya, open button routes Maya -> `open_human`,
  blob -> blob page.
- `src/widgets.rs`, `src/view.rs`: type updates for Identity.

## Tests: added/updated, and what actually ran

Added/updated Rust tests (list; cargo NOT_RUN, see guard):
- `avatar3d::maya_is_default_and_saved_blob_or_unknown_restores_safely`
  (new: default Maya, saved Maya, saved Cloud exact, saved legacy
  Heart exact, unknown/empty -> Maya)
- `avatar3d::alternate_rotation_selects_only_v1_presets_across_ids`
  (renamed from new-agent default test)
- `profile::new_profile_and_bot_default_to_maya_custom_upload_unchanged`
  (new)
- `profile::avatar_import_is_cropped_and_can_be_reset`
  (reset now asserts Maya id + 3d_human)
- `profile::studio_new_selections_stay_in_v1_presets_but_legacy_restore_is_kept`
  (studio opens Maya, legacy choice stays Maya, Frog leaves Maya)
- `avatar_web::avatar_url_sanitizes_character_and_pose`
  (unknown/maya/empty -> human URL; explicit cloud -> blob URL)
- `avatar_web::embedded_assets_cover_page_renderer_vendor_and_glbs`
  and `embedded_human_assets_cover_maya_bust` (both allowlists)
- `storage::avatar_ids_colors_and_legacy_images_are_agent_scoped_on_restart`
  (Identity::Blob assertions; saved blob + custom restart)
- `app::one_live_avatar_tracks_selection_pose_and_pause`,
  `avatar_frame_budget_uses_live_focus_and_reduced_motion`,
  `avatar_host_visibility_pauses_and_restores_frame_budget`
  (explicitly select blob alternate before native poll assertions)
- `view::avatar_picker_keyboard_selection_and_legacy_note`,
  `avatar_studio_checked_radios_done_enter_space_and_focus_return`
  (saved-blob Identity fixtures)

Node tests to run by integrator: `assets/avatar-human/avatar-human.test.mjs`,
`prototypes/avatar-webgpu/gpu-tier.test.mjs`,
`avatar-materials.test.mjs`, `avatar-wiring.test.mjs`,
`frame-budget.test.mjs`.

Actually run here (light, nice -n 19): node human + gpu-tier =
22/22 PASS. `git diff --check` PASS. rustfmt parse check on
changed Rust files: no syntax errors; one new hunk formatted,
pre-existing avatar_web/app/dialogs formatting diffs left alone.
Cargo NOT_RUN: guard poll at 19:53-19:55 CST showed cargo active
in other lanes (2 cargo processes, then 1), load 6.94-8.99 rising,
MemAvailable 6985376 kB, SwapFree 4976496 kB, frr 13G free
(below 15G heavy floor). No sole slot claimed, nothing killed.

## Merge-tree vs live lead

Live lead at check: `integration/build-first` =
`9ccd08fb219dcb2f9fe514d8d4acf60d1ee37694` (moved from 5c00d13;
G2 CAS + avatar focus/test re-anchor + dialogs rustfmt).
`git merge-tree --write-tree --name-only integration/build-first HEAD`
-> tree `ccc88e93`, CONFLICT in exactly one file:
`src/ui/dialogs.rs`, one hunk at the studio open-button
(lead side: plain blob open; this branch: Maya/blob routing).
Resolution for integrator: keep this branch's Maya routing
(`open_human` when `avatar_studio.maya`, else blob open) and keep
lead's auto-merged focusable additions on Cancel/Done. All other
files auto-merge. Lead was not merged into and not merged from
beyond reading it for merge-tree.

Queue note: this branch already contains tier 6738bcc + Maya
724f19a, so it supersedes integrating those two separately for
the avatar lane; integrator should still follow the serial queue
order and re-run merge-tree against the then-live lead.

## Remaining blockers before any credit

1. Native Maya still/preview: `profile::default_avatar()` and
   AvatarStudio default bytes are still the Cloud blob still, so
   native surfaces where pixels are None do not yet show Maya.
   Labelled honestly in studio; identity/routing default is Maya,
   visual native default is not claimed. Needs Maya identity bake /
   native renderer + headed widget/studio screenshots.
2. Cargo focused tests (avatar3d/profile/avatar_web/storage/app/
   view/dialogs) under guard PASSx2 + sole slot, then headed
   Maya widget+studio and one blob-alternate screenshot.
3. Docs still say default Cloud in places (Native 3D Avatars,
   avatar-webgpu README, Three.js GLB doc); blob renderer
   prototypes still default cloud.glb as the alternate-companion
   renderer. Update docs in the integrating lane.
4. Pruned ICT buffers / Maya identity bake gaps carried from
   c552792/724f19a remain.

Next: sole integrator resolves the one dialogs hunk vs live lead,
runs the listed cargo + node tests under guard, headed proof,
then decides integration. Credit stays 0 until then.
