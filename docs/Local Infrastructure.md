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
