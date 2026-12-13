# tara_cloud - T.A.R.A. SR-038 "cloud" (ASSUMED SCOPE)

> **ASSUMPTION - please read first.** The exact text of requirement SR-038 was NOT available to the author (the T.A.R.A.
> repo is private/unreadable). The only wording is Muse's "038 cloud", and our ranking described it as "cloud
> (infra/sync/packaging)". This package therefore implements an ASSUMED scope: a **privacy-first cloud/sync layer for
> running T.A.R.A. across the user's own devices (Linux laptop, Raspberry Pi 4, phone) over Tailscale**: client-side
> encrypted sync/backup of T.A.R.A. state to a **pluggable, self-hosted storage backend** (local dir, WebDAV, S3-compatible
> such as MinIO on the Pi; public clouds are disabled stubs), content-addressed chunks, versioned manifests, conflict
> detection, restore, retention/pruning, plus **deployment packaging helpers** (systemd unit, Dockerfile, docker-compose
> text, health-check endpoint). Muse: please map this to the real SR-038 text and tell us what "cloud" must cover
> (e.g. VM/hosting, offline mode, a specific provider). No other requirement IDs are claimed.

Stdlib-only core (Python >= 3.9). **No telemetry. No live call to any service was ever made**: all tests use fakes,
temp dirs and mocks (a test even patches sockets to prove the push/restore cycle opens none).

## Encryption: what is and is not claimed

* The standard library has **no authenticated cipher (no AES)**. This package ships **no homemade cipher** and does not
  claim stdlib-only encryption. It defines the `Cipher` interface and an optional `AesGcmCipher` that needs the third-party
  `cryptography` package (**recommended: `pip install cryptography`**). Without it, constructing a Sealer fails (CipherUnavailable); nothing is ever
  uploaded unencrypted. A Sealer self-test rejects identity ciphers, fake names ("none", "xor", ...) and ciphers that do not
  authenticate the aad.
* What the stdlib does provide, and this package uses: HKDF-SHA256 subkeys (enc / mac / id), scrypt passphrase stretching,
  **keyed chunk ids** (HMAC-SHA256, so the server cannot confirm known files), and an **Encrypt-then-MAC envelope**
  (HMAC-SHA256 over header + location + ciphertext, verified *before* decrypting). HMAC gives integrity/authenticity only.
* Every object (chunk, manifest, head) is bound to its location by the aad, so the server cannot swap objects. Head objects
  carry a sequence number and the client remembers the highest seen: a replayed older head is reported as a rollback.
* File names, sizes and the file tree live only inside the sealed manifest. The backend sees object count and sizes.

## How it works

Backend layout (all objects sealed): `<ns>/chunks/<2hex>/<chunkid>`, `<ns>/manifests/<snapshotid>`, `<ns>/head`.
* **Snapshot** = full manifest (path -> size, keyed file digest, mode, chunk ids) with seq, parents, device, key check value.
* **Push** = plan (local scan vs remote head, base = last synced snapshot) -> draft -> approval -> upload missing chunks, write
  manifest, publish head by **compare-and-swap** (If-Match / If-None-Match). A lost race is a ConflictError; nothing is published.
* **Conflicts**: 3-way merge at manifest level (base / local / remote). One-sided changes merge; both-sided edits or
  delete-vs-edit are reported and need an explicit strategy: keep_local, keep_remote or keep_both (local copy saved as
  `name.conflict-<device>`). A new device with existing local files conflicts instead of overwriting.
* **Restore** = plan lists files to create/overwrite -> draft -> approval -> verify every chunk + file digest, then atomically
  replace. Overwritten files move to `.tara_cloud_trash/<timestamp>/` (never deleted).
* **Retention**: keep newest N + within D days + head + last synced; GC removes only chunks unreferenced by any kept manifest and
  older than a grace period; unreadable manifests are never deleted and disable chunk GC; apply never deletes more than was approved.

## Safety model

| Rule | Where |
|------|-------|
| Off by default: `enabled=True` (literal True); mutations need a 2nd switch `writes_enabled=True` | config.py, tools.py |
| Only allow-listed relative `sync_paths` under `sync_root` are read; none configured = nothing may leave; symlinks never followed; secret-looking names excluded (best effort, not DLP) | config.py, index.py |
| Push, restore, prune and delete-snapshot are ALL local drafts + approval-gated apply: approver must return literal True; reference gate tokens are bound to draft id + content hash + action, expire after 600 s, single use, not consumed by a mismatch | tools.py, drafts.py |
| Drafts show what would leave the device / be overwritten / be deleted; apply re-checks local digest, remote head, targets right before acting | engine.py |
| Uncertain remote outcome (network error/5xx on a head write) -> draft state "unknown", never auto-retried; 429 honours Retry-After (capped) | http.py, tools.py |
| Hosts must be on `allowed_hosts`; http only to loopback/private/tailnet hosts; public-cloud hosts need `allow_public_cloud=True`; no redirects; no credentials in URLs | http.py, config.py |
| Keys/credentials only from env var or chmod-600 regular file owned by you (symlink / loose perms refused), never logged; errors and logs redacted | crypto.py, redact.py |
| Remote data is untrusted: manifests validated strictly (paths, sizes, chunk counts), XML parsed with DTD/entities refused, results wrapped `untrusted: true`, control/bidi chars stripped | manifest.py, sanitize.py, webdav.py, s3.py |
| Size caps: file, total, file count, manifest, object, list results, deep-verify bytes, preview items | config.py |
| Restore targets must be inside sync_root or `restore_targets`; traversal/symlink parents refused | index.py |
| Packaging helpers return TEXT only, validate every value (no directive injection), bind to loopback/tailnet only, never inline secrets | packaging.py |

## Layout

```
tara_cloud/  config errors redact sanitize crypto state manifest drafts http backends webdav s3 index engine
             health healthd packaging tools registry
tests/       helpers crypto config manifest backends http_backends index sync_push restore_prune tools_safety
             packaging_health e2e_misc
```

## Usage

```python
from tara_cloud import (CloudConfig, CloudTools, SyncEngine, Sealer, AesGcmCipher, load_key, LocalDirBackend,
                        make_backend, build_tool_registry, call_tool)
cfg = CloudConfig(enabled=True, writes_enabled=True, namespace="tara", device_id="laptop",
                  sync_root="/home/me/.tara", sync_paths=["memory", "notes"], approver=my_ui_approver,
                  allowed_hosts=["pi.tailXXXX.ts.net"], state_path="/home/me/.config/tara/cloud_state.json")
sealer = Sealer(load_key(), AesGcmCipher())            # TARA_CLOUD_KEY (base64, >=32 bytes) or TARA_CLOUD_KEY_FILE (chmod 600)
backend = make_backend("s3", cfg, endpoint="http://pi.tailXXXX.ts.net:9000", bucket="tara", credentials=my_cred_fn)
# or LocalDirBackend("/mnt/ssd/tara-backup"), or make_backend("webdav", cfg, url="https://pi.../dav", credentials=fn)
tools = CloudTools(cfg, SyncEngine(cfg, backend, sealer))
registry = build_tool_registry(tools)                   # include_writes=False for a read-only tool set
call_tool(registry, "cloud_status")
```
Tools: cloud_info, cloud_status, cloud_list_snapshots, cloud_verify, cloud_packaging, cloud_health_config (read);
cloud_draft_push, cloud_draft_restore, cloud_draft_prune, cloud_draft_delete_snapshot, cloud_show_draft,
cloud_discard_draft, cloud_apply_draft (drafts + gated apply). Generate a key once with `KeyMaterial.generate_text()`
and keep a copy offline: **lose the key = lose the data** (there is no recovery by design).

Wiring into T.A.R.A.: register the tool dict in the existing tool router; the UI shows the draft preview and, on the user's
click, calls `gate.grant(draft_id, payload_sha256, action)` (the model never sees grant()). Plug a G2 routine to *draft* a push on a
schedule; the approval step stays human. Optionally pass `HealthState(path)` to CloudTools and run
`python3 -m tara_cloud.healthd --bind <tailnet-ip>` (or the generated systemd/compose files).

Run tests: `python3 -m unittest discover -s tests -t .` (also clean under `python3 -W error`). AES-GCM tests skip if `cryptography` is absent.

## Open issues / assumptions (estimates are labelled)

1. Real SR-038 text is unknown (see top). Backend choice (self-hosted first, public clouds as stubs) is OUR assumption.
2. `AesGcmCipher` needs the optional `cryptography` package and random 96-bit nonces (fine below ~2^32 objects per key).
   Key rotation / re-encryption is NOT implemented. No key escrow or multi-user sharing.
3. WebDAV and S3 request/response handling is written from the specs and fakes, **not verified against a live Nextcloud/MinIO**.
   SigV4 is checked against AWS's published test vectors only. Conditional writes (If-Match / If-None-Match) depend on server support
   (recent MinIO/S3); WebDAV needs ETags. The MinIO compose healthcheck (`mc ready local`) is unverified. A backend without working CAS can lose a
   concurrent head update; use LocalDirBackend (flock) or a server with conditional writes.
4. Fixed-size chunking only (no content-defined chunking), so inserting bytes early in a big file re-uploads its later chunks. No compression.
5. Deleted/overwritten local files in the sync set are protected by the trash folder, but the trash is never auto-emptied.
6. Phone: only works where Python runs (e.g. Termux); a native Android client is out of scope. No background daemon: pushes are
   always user-approved drafts; `healthd` only serves a status file. Health endpoint has no TLS (bind to loopback/tailnet).
7. GC relies on object mtime from the backend; objects with unknown age are never deleted. Concurrent pushes from many devices
   during a prune are protected only by the grace period (default 24 h).
8. File metadata kept: mode and mtime only (no owner, xattrs, ACLs, hard links). Symlinks are skipped, not stored.
9. Same-process thread safety only (RLock); multiple processes rely on the backend's CAS.
