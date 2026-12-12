# Authenticated native viewer integration

Based on integrated application 37237bd and browser checkpoint d0f2231.
The existing Rust Computer viewer now uses a dedicated bearer credential,
fresh request IDs and verified receipts binding owner, action and request.
No provider or website credential is used by the Rust viewer. Invalid,
missing or uncertain receipts stop the viewer without reconnecting.

Owner setup: run the application with
`--setup-native-viewer-auth /absolute/private-directory/native-viewer`.
The directory must be owner-only 0700, the new file 0600, regular and
single-link. Existing files are never overwritten. Set the same absolute
`TARA_NATIVE_AUTH_FILE` for the application and Node fixture bridge.
The bridge additionally rejects equality with its Playwright credential.
Do not copy either credential into source, logs, run history or model context.
Restart the bridge to deliberately rotate transport lifetime/receipt capacity.

Only inert synthetic fixtures are supported. Session ownership, takeover,
frame sequencing, quarantine and cleanup are enforced by the bridge; the
native viewer bounds responses, PNG decoding and its command/frame queues.
Real-site access remains disabled. The fixture route aborts all subresources,
blocks service workers/downloads and starts without browser storage.

Verification: 17 Node behavior tests, 2 Rust viewer tests, 1 credential
filesystem test passed. Evidence is on the secondary SSD under
`evidence/integration-20261212`. These are transport/behavior tests, not
actual Chromium acceptance or visual acceptance.

Blocker: Docker socket access is denied because this process lacks its
registered Docker group. Normal `sudo -n -g docker` is denied by the current
no-new-privileges flag; sg/newgrp are unavailable. No restriction was changed.
A normally authorized host login/session with Docker access must execute the
existing infrastructure synthetic smoke check. Container sandbox and egress
acceptance is still required before real-site enablement.

Integration overlaps: src/lib.rs (one module plus setup switch),
src/desktop_live.rs and tools/browser/* only. Lead app/storage changes are
untouched. Cherry-pick into the lead checkout only after ownership review;
no merge or push has been performed.

## Authorized local credential setup completed
The cumulative binary's dedicated setup command successfully created
`/run/media/gypsy/frr/tara-build/private-native-viewer-20261212/credential`.
Metadata verified: parent owner gypsy/mode 0700; regular file owner gypsy/mode
0600. Contents were not displayed or read into tool output, and are outside Git.
Set TARA_NATIVE_AUTH_FILE to this path in both foreground app and bridge launches.
No infrastructure or shell-global configuration was changed. No browser/provider
credential was reused. This does not resolve the separate Docker restriction.
From a normally authorized host login, the existing infrastructure command
`./smoke --desktop` in tara-local-infra is the next sandbox/fixture acceptance
step. No no-new-privileges, socket ownership or approval setting may be changed
just to make this process pass.
