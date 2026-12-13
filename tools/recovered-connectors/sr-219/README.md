# tara_onedrive - T.A.R.A. SR-219 "OneDrive/SharePoint" (ASSUMED SCOPE)

> **ASSUMPTION - please read first.** The exact text of requirement SR-219 was NOT available to the author (the T.A.R.A.
> repo is private/unreadable). The only wording is Muse's title "OneDrive/SharePoint". This package therefore implements an
> ASSUMED scope: a **privacy-first, opt-in Microsoft Graph v1.0 connector for OneDrive (personal and business) and SharePoint
> document libraries**, with **delegated OAuth through a token-provider interface** (the host supplies the token; no OAuth flow
> here). **Read-first**: list drives/libraries, find sites, list folders, metadata, search, **download to a local directory with
> size caps**, and **delta tracking** (what changed since last time). **Upload, create folder, rename, move, share link and
> delete are LOCAL drafts that only run after an approval** (approver must return literal True). **Delete goes to the recycle
> bin only.** **No anonymous share links by default.** **Throttling (429 + Retry-After) is handled.** Muse: please map this to
> the real SR-219 text and tell us what to add or drop (e.g. app-only access, Teams file shares, large-file upload sessions,
> specific-people sharing, a specific tenant setup). No other requirement IDs are claimed.

Stdlib-only core (Python >= 3.9). **No telemetry. No live call to Microsoft or any other service was ever made**: all tests use
a fake transport and temp dirs (one test even booby-traps the socket module to prove the full read->draft->approve->apply flow
opens none).

## Safety model

* **Off by default.** enabled and writes_enabled must each be exactly True. Writes also need a non-empty write allow-list
  (allowed_write_drive_ids). Optional read allow-list (allowed_drive_ids; 'me' = the user's own OneDrive).
* **Request allow-list** (scopes.py): https://graph.microsoft.com/v1.0 only, 15 endpoint shapes, per-endpoint method, path regex,
  query-parameter names (and pinned values). Not present at all: permanentDelete, copy, restore, invite/permissions,
  upload sessions, any write to the drive root, any /content PUT that could replace a file (conflictBehavior=replace is refused;
  only fail or rename are accepted, tools always send fail). The delegated permission each endpoint needs is checked against
  granted_scopes BEFORE a token is requested.
* **Drafts + approval.** Every change is a local draft (drf_ id + SHA-256 of its content). onedrive_apply_draft is the only
  tool that changes OneDrive/SharePoint. The approver is called with (draft_id, approval, preview); only the literal True
  approves. The reference ApprovalGate issues tokens bound to draft id + content hash + action, valid 600 s, single use, not
  consumed by a mismatching attempt. enabled / writes_enabled / scope / allow-list are checked before any token is consumed.
* **No blind retries of writes.** 429 is retried (Graph did not execute it, Retry-After honoured). Any other uncertain failure
  (5xx, network) marks the draft outcome unknown and it is never auto-retried; 4xx (409 name exists, 412 eTag changed) means not
  executed, retry needs a new approval. Rename/move/delete send If-Match with the eTag seen at draft time.
* **Uploads**: new files only (never overwrite), source must be inside upload_dir (no symlinks, no .., regular file, size cap,
  secret-looking names such as .env, id_rsa, *.pem refused). The draft stores the file's SHA-256; apply re-reads and refuses if it
  changed, and sends exactly the bytes it hashed.
* **Deletes**: DELETE on a driveItem = recycle bin per the Graph docs; the drive root can not be targeted; folders are flagged in
  the draft ("everything inside goes with it").
* **Sharing**: default view + organization scope. Anonymous (anyone with the link) needs allow_anonymous_links=True in config,
  acknowledge_anonymous=True in the call, and expires_days <= max_anonymous_days (default 7). Always retainInheritedPermissions=true
  (existing permissions are never stripped). The returned link is a secret: flagged sensitive and redacted from logs.
* **Downloads**: only into download_dir (created 0600, O_EXCL, never overwrites, symlinks not followed, name sanitised), only
  plain files, size checked before and after against max_download_bytes, sha1 verified when Graph supplies it. The 302 target
  (pre-authenticated URL) is fetched with NO Authorization header, https only, host suffix allow-list, redirects refused. The
  URL is never returned or logged. Content is never opened, parsed or executed.
* **Untrusted content.** Every result with drive content is wrapped {untrusted: true, source, notice}; names are cleaned of
  control/bidi/zero-width characters and truncated; e-mail addresses are dropped (display names only); downloadUrl and webDavUrl
  are never passed on.
* **Secrets.** Tokens only from a provider you pass in (env var or chmod-600 file helpers). Config repr hides it. Logs carry
  endpoint names only, plus a redacting filter (tokens, JWTs, approval tokens, download/share URLs, e-mail addresses). Error text
  from Graph is redacted. Delta tokens live in a 0600 file or memory and are never returned.

## Tools (19, via build_tool_registry; one write tool)

read: onedrive_list_drives, onedrive_find_sites, onedrive_site_drive, onedrive_list_children, onedrive_get_item, onedrive_search.
local effect (flagged side_effecting): onedrive_download (writes a file in download_dir), onedrive_delta, onedrive_delta_commit.
no network: onedrive_status, onedrive_draft_upload, _draft_create_folder, _draft_rename, _draft_move, _draft_share_link,
_draft_delete, onedrive_show_draft, onedrive_discard_draft. **write: onedrive_apply_draft** (the only one, write=True).

## Delta tracking

First onedrive_delta enumerates the drive (or from_now=True records only a baseline token). Later calls return changes since the
committed token, deleted items flagged. The token is committed only after the LAST page was returned (commit=False stages it until
onedrive_delta_commit, for at-least-once processing). Partial pages resume with the pending token. 410 Gone clears local state and
raises resync_required (the next call starts over). Only the opaque token is taken from nextLink/deltaLink; the URL is rebuilt from
our own allow-listed endpoint, so a hostile link can not redirect a request.

## Graph caveats (read from the Graph docs on 2026-12-13; NOT verified live)

* Permissions per endpoint are in scopes.py; admin consent, tenant sharing policy and licensing are not modelled.
* Personal Microsoft accounts: no site search, no organization-scope links (so the default share scope fails there; the user must
  deliberately enable anonymous links), password links not supported here.
* Simple PUT upload only. Graph documents up to 250 MB; this package caps at max_upload_bytes (default 4 MB, hard cap 64 MB).
  Larger files need an upload session (not implemented).
* Recycle-bin retention depends on the tenant and is not verified here. Shared-drive recycle bins can differ.

## Wiring into T.A.R.A.

    from tara_onedrive import (OneDriveConfig, create_onedrive, env_token_provider, ApprovalGate, FileDeltaStore)
    cfg = OneDriveConfig(enabled=True, token_provider=env_token_provider(), granted_scopes=["Files.Read.All", "Sites.Read.All"],
                         download_dir="/home/me/tara-downloads", delta_store=FileDeltaStore("/home/me/.tara/od-delta.json"))
    od = create_onedrive(cfg)
    reg = od.registry                      # {name: spec}; call_tool(reg, name, args) maps errors to {"isError": ...}
    # G2 routines: register_with_routines(reg, routines_registry, permanent_error=tara_routines.PermanentError, prefix="od.")

To allow changes later: writes_enabled=True, allowed_write_drive_ids=["me"], upload_dir=..., and an approver that shows the
user the draft preview and returns literal True only after an explicit yes (ApprovalGate.grant(...) is called by that UI, never by
the model). Getting the delegated token (device-code or auth-code + PKCE, refresh) is the host's job; the provider may accept
refresh=True and is called again once after a 401.

## Tests

    python3 -m unittest discover -s tests -t .        (also: python3 -W error -m unittest discover -s tests -t .)

## Open issues

1. Nothing verified against a live tenant: endpoint shapes, permission names, delta link forms (query token, $skiptoken, and
   the delta(token=..) path form), If-Match on DELETE/PATCH and the download host suffixes are from docs and fakes only.
2. No OAuth flow or token refresh logic (host supplies provider); no MSAL integration; no app-only access.
3. No large-file upload session, no overwrite/replace, no copy, no permanent delete, no restore, no specific-people sharing
   (invite), no permission listing/removal, no sensitivity-label handling.
4. Delta covers the drive root only (no folder-scoped delta) and does not reconcile a local mirror for you.
5. Drafts and approval tokens live in memory (lost on restart). No approver UI. Not wired to G2 routines or G1/M3 yet.
6. Search is Graph's search (eventually consistent, restricted query characters); no local index.
7. Throttling: Retry-After is honoured per request; no global request budget or SharePoint resource-unit accounting.
8. Untrusted-content wrapping is a convention for the caller, not something the library can enforce on a model.
