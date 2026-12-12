# Owner-ready infrastructure and security acceptance

Base 23bb3cf (engineering ff1d995), isolated feat/codex-owner-ready.
Existing Codex shell retains older supplementary groups; normal owner-authorized
Remote Desktop Commander session includes docker (116) and has working socket
access. Container checks use that normal session. No sudo, group/socket change,
no-new-privileges bypass, container restart or security option change was used.

Actual ./smoke --desktop passed: authenticated PostgreSQL, Redis password
checks, SearXNG endpoint, noVNC, actual Chromium synthetic interaction and
chrome://sandbox namespace/seccomp assertions. No live website/account accessed.

Additional actual Playwright acceptance in the existing browser container passed:
- PID/network namespaces, Seccomp-BPF, no-new-privileges, no --no-sandbox flag.
- Exact local ATS origin http://ats-fixture:8090; service DNS resolved on the
  internal desktop network. Fixture /apply loaded successfully.
- Default-deny method/resource/path policy rejects other origins, loopback,
  metadata-address URLs, credentials, query/fragment tricks and all subresources.
- A controlled synthetic redirect to TEST-NET was denied, as were injected
  image/frame subresource requests. Service workers/downloads remain blocked.
- Fresh contexts have separate synthetic cookie and localStorage state.
- A bounded TCP probe to documentation TEST-NET address 192.0.2.1:443 failed.

Docker inspection: pwuser, privileged=false, tara-browser AppArmor,
cap_drop=ALL, only CAP_SYS_CHROOT added, seccomp and no-new-privileges retained,
only internal tara-local_desktop network. Only VNC/Playwright runtime secrets
are mounted; no host HOME, application database or Docker socket mount.
Docker's CAP_SYS_CHROOT spelling was normalized after the first audit assertion
expected SYS_CHROOT; observed capability is the same, no policy changed.

Evidence on SSD: evidence/owner-ready-20261212/security-acceptance.log and
Docker-boundary JSON. Script tools/browser/security-acceptance.cjs uses only
synthetic state and never prints credentials, cookies or control endpoints.

This authorizes no real-site automation. It verifies a narrow isolated local
fixture path, not arbitrary Internet DNS/egress, persistent authenticated
profiles, WebRTC/active scripts or adversarial sites. Real-site navigation
remains disabled. Only the owner's local ATS fixture may be used for initial
review/upload/submission acceptance, with separate exact approvals and verified
receipts. No actual employer submission is part of this checkpoint.
