# Shared local development infrastructure — 2026-12-12

Owner requested PostgreSQL, Redis, SearXNG, Ollama and a noVNC/Playwright Linux
desktop for the six references. Prepared a separate directory
`~/Documents/Projects/tara-local-infra` on the owner laptop. This is not a
native application backend migration. No native app credentials or user
database were accessed.

Laptop inventory: Ubuntu 26.04.1, approx. 14 GiB usable RAM, RTX 4050 Laptop GPU
with 6141 MiB VRAM, 47 GB system drive free and 421 GB secondary drive free at
inspection. Docker/Podman/Ollama not found on PATH. Existing Qwen4-Strata launcher
left untouched. Docker package installation was submitted through the
Desktop Commander confirmation panel; no confirmation or installed runtime
observed at this checkpoint.

Prepared Compose stack: Postgres 17 and Redis 8.4 with generated local passwords,
SearXNG with JSON enabled; optional Ollama CPU profile and NVIDIA GPU overlay
( toolkit not configured ); optional pinned Playwright 1.64.1 desktop with
Xvfb, Openbox, x11vnc, noVNC and browser server. Model storage on
`/run/media/gypsy/frr/tara-local-infra-models`. Loopback-only host ports,
private generated config, bounded memory/CPU and separate networks. Browser
has internal fixture-only network, nonroot runtime, official pinned seccomp
profile, requested Chromium sandbox and no privileged fallback. Real browsing,
per-agent session isolation, hardened egress and login takeover remain gated.

Static YAML, shell/Node syntax, private directory permissions and seccomp
schema validated; no container builds or endpoint smoke tests completed because
Docker is not installed. SearXNG and Ollama rolling tags need actual digests
locked during deployment. Full app integrations, model download, GPU toolkit,
authentication/tenancy, queue workers, private connectors and runtime acceptance
are separate. Runbook and smoke scripts in the infrastructure directory.
No secrets copied into this vault. See [[Six Product References]].

## Owner update — browser proxy working; remote inference selected

Supersedes the installation/runtime and local-model assumptions above. Owner
reports Docker installed and the complete `./smoke --desktop` passing:
authenticated PostgreSQL SQL, Redis password/PING, SearXNG HTTP, noVNC HTTP
and adequately sandboxed fixture browser. Owner reports PostgreSQL/Redis/
browser healthy and search/proxy up. Assistant independently confirmed the
on-disk Compose topology, successful Compose configuration validation, HTTP
200 at SearXNG and noVNC, and TCP reachability at 6080, 8080 and 9223. Direct
Docker inspection/repetition of container smoke is blocked by the current
shell's Docker socket permissions. Host TCP 5432 and 6379 refused connections
despite the reported in-container database checks; native host clients need a
separately verified local transport or an authorized worker on the data network.
No service restart or firewall/network permission change performed.

The browser stays on the internal desktop network, without published ports
or direct internet egress. Owner added a pinned socat browser-proxy on the
desktop and default networks, publishing only loopback 6080/9223. Its
filesystem is read-only, UID/GID 65534, all capabilities dropped and
no-new-privileges. The browser requests its sandbox with pinned seccomp,
the tara-browser AppArmor profile and SYS_CHROOT added to an otherwise
dropped capability set. This is a useful fixture-runtime milestone, not
proof of safe browsing of arbitrary live sites or per-agent isolation.
Hardened selective egress, independent checks, authenticated sessions,
takeover and external-action approval remain separate acceptance gates.

Owner explicitly selected Google Gemini SDK and OpenAI/ChatGPT SDK/API
integration instead of Ollama. Removed residual Ollama definition, inference
network, active model environment entries and AI smoke option from the local
infrastructure; retired the GPU overlay and updated its runbook. Existing
model files and other service definitions preserved. No Ollama listener on
11434. The native app retains Rust/Rune/SQLite and its existing official
Sign in with ChatGPT provider. Future Google integration uses a shared
provider adapter; SDK use in separate workers must respect existing
credential, scope, consent, review and data-minimization contracts. Standard
API-key billing is separate from subscription sharing. No provider accounts
or credentials created, installed or changed in this update. Inference now
requires a remote provider; the infrastructure is local, not wholly offline.
No new live inference, external actions or independent release certification.
