# T.A.R.A. external research B — Xboard, Crusoe, JARVIS + shared-capabilities synthesis

Date: 2026-12-11 (CST). Read-only audit. Baseline examined on the laptop:
`~/Documents/Projects/tara-authorized-tools` at `f6e7734` on
`feat/authorized-tools` (docs checkpoint over tested `79778b4`). Analysis
worktree created: `~/Documents/Projects/tara-analysis-worktrees/research-b`
(branch `analysis/research-b`). No production code, installs, credentials,
pushes, or merges were touched.

## 0. Executive summary

1. **In this project, Xboard / Crusoe / JARVIS are capability-pack codenames,
   not products to clone.** `docs/AGENT_PLATFORM.md` defines them in one line
   each, and `src/workflows.rs` implements them only as editable
   note/checklist/reason starter plans. The correct deliverable is therefore
   three shared capability services inside the one native Rust/Rune app —
   exactly the treatment Job Buddy already received.
2. **Xboard** = native typed widget schema + dashboards + recurring refresh +
   usage accounting. Build a small, closed, versioned widget-spec language
   rendered by Rune; do **not** embed Grafana/Superset/a web dashboard.
   The best-known external "Xboard" (cedar2025/Xboard, a V2board-derived
   proxy-subscription admin panel) is almost certainly *not* the referent;
   only its generic lessons (metric cards, usage/traffic accounting, plugin
   panels) transfer. Flagged ambiguous — see §2.1.
3. **Crusoe** = optional schema-constrained model evaluation / fine-tuning
   pipeline, explicitly "not required for base app". This maps cleanly onto
   the real Crusoe Cloud (Intelligence Foundry serverless fine-tuning,
   generally available in 2026). Recommendation: build the **evaluation half
   first, natively** (it gates every other pack), and treat fine-tuning as a
   later, opt-in, sidecar/API job — never a dependency of the base app.
4. **JARVIS** = voice mode + consent-based voice preferences + action
   previews + reminders. There is no single external JARVIS product; it is
   the generic voice-assistant archetype (dozens of unrelated OSS projects
   share the name). Recommendation: push-to-talk dictation + spoken replies
   first via a local sidecar (whisper.cpp / sherpa-onnx + Kokoro/Piper),
   wake-word and full-duplex last, and voice must never bypass the existing
   approval boundary — it is another input modality into the same typed
   run registry.
5. **Build-once priority across all seven packs** (Job Buddy, Scout, Groovy,
   Orbit, Xboard, Crusoe, JARVIS): (a) typed command/approval/run registry
   extensions, (b) source-ingestion + record store with provenance/dedup,
   (c) browser automation sidecar with approvals, (d) scheduling/timezone +
   durable worker, (e) notifications, (f) memory retrieval upgrade,
   (g) widget/dashboard rendering, (h) voice I/O, (i) evaluation harness.
   Detail and sequencing in §6.

## 1. Baseline: what already exists (fit constraints)

From `Cargo.toml`, `docs/Master Spec.md`, `docs/AGENT_PLATFORM.md`,
`docs/Authorized Tools and Scheduling.md`, `docs/JOB_BUDDY_PARITY.md`,
`src/workflows.rs`:

- **Stack:** Rust edition 2024, pinned Rune + Rune Kit (git rev), SQLite via
  `rusqlite` (bundled), `tokio` (rt/time/sync/macros only — no `net`),
  `reqwest` (rustls, JSON), `serde_json` (note: **no `serde` derive** in the
  manifest), `image`, `ring`, `zeroize`, `directories`, `base64`, `rustix`.
  No charting, schema, audio, cron-expression, timezone, or embedding crates
  yet. Every recommendation below is sized against that: prefer std +
  existing deps, add at most one small crate per slice, feature-gate
  anything heavy, and put Python/Node/GPU/audio stacks behind a sidecar
  process boundary rather than linking them.
- **Already implemented (per docs, schema v11):** persistent identity/Soul,
  scoped memory with provenance/revisions/grants, goals/preferences and
  ordered plans, typed run registry with immutable approval receipts and
  claim protocol, unknown-outcome = no blind replay, reviewed public HTTPS
  text retrieval (pinned DNS, bounded), fixed desktop/browser launchers,
  trusted loopback MCP (Streamable HTTP 2025-11-25, tools/list + tools/call),
  one-shot/recurring schedules that create *awaiting-approval proposals*
  (headless `--scheduler-worker` creates proposals only), recipient-scoped
  delegation, seven editable workflow starters.
- **Explicitly not implemented:** interactive browser/computer control,
  search, arbitrary file editing, event triggers, OS notifications,
  installed daemon, parallel coordination, model-selected tool proposals,
  ATS/lead/CRM adapters, generative UI, analytics sync, fine-tuning, voice
  (voice is a UI preview dialog only). Release is HOLD.
- **Design rules that bind all three packs:** one cohesive app; capability
  packs, not screens/dashboards/navigation; typed commands/events; agents
  never render arbitrary executable UI (validated native schemas only);
  default-deny permissions; preview + exact approval for consequential
  actions; stop/revoke; honest disabled states instead of fake integrations.

## 2. Xboard

### 2.1 Identity and ambiguity

Project definition (`docs/AGENT_PLATFORM.md` §6): *"Xboard: native typed
widget schema, dashboards, recurring refresh, usage accounting."* Starter
(`src/workflows.rs`): "Metric definitions and review brief from supplied
data… Do not claim live dashboard data."

External candidates:

| Candidate | What it is | Fit to project definition |
|---|---|---|
| cedar2025/Xboard (GitHub, MIT, Laravel 11 + React/Vue, last push 2026-11-02, no tagged releases, "light maintenance") | Admin/user panel for V2board-derived proxy subscription services: nodes, plans, users, traffic/income metric cards, revenue charts | **Weak.** It is a dashboard with usage accounting, but its domain (proxy nodes/subscriptions) appears nowhere in T.A.R.A. docs. Adopting it would import a PHP/MySQL/Redis web stack, violating the native-app rule. |
| GNU XBoard | Chess GUI | None. |
| Generic "board" products (kanban/analytics) | Various | Name only. |

**Verdict: ambiguous name, unambiguous intent.** Treat Xboard as an internal
codename for the typed-widget/dashboard/usage capability. If the owner meant
cedar2025/Xboard specifically, the only transferable capabilities are:
at-a-glance metric cards, time-series revenue/traffic charts, per-user usage
quotas, and a plugin/panel extension model — all of which the design below
covers natively. Do not port its stack, schema, or interface. **Owner
confirmation requested** (one question: codename vs that panel?).

### 2.2 Capabilities / workflows (capability level, no interface copying)

1. **Widget spec authoring:** an agent (or user) proposes a dashboard as
   *data* — a versioned, closed-schema JSON document naming widget types
   (metric card, line/bar series, table, checklist status, text brief),
   data bindings, units, time range, and refresh cadence. The user reviews
   and approves the spec before it renders or refreshes. This is the same
   "model output is data, not authority" rule as the run registry.
2. **Data bindings, tiered by trust:** (a) local SQLite aggregates over
   T.A.R.A.'s own records (runs, schedules, applications, leads, usage);
   (b) imported snapshots (Library files, CSV/JSON the user selected);
   (c) approved public HTTPS JSON endpoints (reuse the existing pinned-DNS
   retrieval); (d) later, connector/MCP query tools. No arbitrary SQL from
   the model: bindings reference *named, parameterized queries* registered
   in Rust.
3. **Recurring refresh:** reuse the existing schedule machinery — a refresh
   is a scheduled proposal/run that re-executes approved bindings, stores a
   timestamped snapshot, and marks stale/failed widgets honestly
   (unavailable ≠ zero, per the starter text).
4. **Usage accounting:** append-only ledger of metered events (provider
   tokens/calls where the provider reports them, tool calls, browser
   minutes, job applications vs quota JB25/JB26, fine-tune tokens, voice
   minutes) with per-agent/per-pack attribution, budgets, and threshold
   alerts. This is shared infrastructure: Job Buddy credits, Crusoe job
   cost, JARVIS voice minutes, and Orbit routine logs all read from it.
5. **Briefs:** a scheduled metric-review brief (the starter's end state)
   generated from stored snapshots with definitions and missing-data
   callouts, delivered via notifications (§6).

### 2.3 Shared-capability mapping

Xboard is mostly a *consumer* of shared services and the *provider* of two:
widget rendering (also serves Orbit's typed generative UI and every pack's
contextual cards) and the usage ledger (serves Job Buddy quotas, Crusoe
cost, JARVIS minutes, Groovy routine accounting). It consumes scheduling,
ingestion, notifications, and approvals. Building Xboard's spec/renderer
early therefore de-risks Orbit; building its ledger early de-risks billing
and cost caps everywhere.

### 2.4 Architecture (Rust fit)

- `src/widgets_spec.rs` (new): closed enum of widget kinds + binding kinds,
  hand-rolled validation over `serde_json::Value` (no new dep needed;
  optionally add `schemars` to *publish* the schema to models/MCP clients
  and `jsonschema` to validate — see table). Specs are immutable,
  content-hashed, revisioned like approvals.
- Renderer: native Rune components per widget kind (extend
  `src/ui/components.rs` patterns). Charts drawn with Rune primitives
  (polyline/rects) for line/bar/sparkline — sufficient for personal
  dashboards; avoid a charting crate until a real need (axes/zoom) appears.
  `plotters` (MIT, 0.3.7, Sep 2024 — aging) only if PNG/SVG export is
  wanted; `plotly` crate (MIT, 0.14.1 Feb 2026) is Plotly.js, i.e. a web
  view — rejected under the no-WebView rule.
- Query registry: named Rust functions `fn(&Connection, params) ->
  WidgetData` with declared parameter schema, cost class, and required
  permission scope. Model proposes `{query_id, params}`; host validates.
- Refresh executor: a new typed operation in the run registry
  (`RefreshDashboard { spec_rev }`) so approvals, claims, receipts, and
  unknown-outcome handling come for free. Headless worker may refresh
  *local-only* bindings under a standing, revocable, budget-capped policy
  approval; network bindings stay proposal-only until the durable-worker
  gate (§6) is approved.
- Usage ledger: append-only table + rollup queries; writes happen in the
  same transaction as the metered run's terminal event where possible.

### 2.5 OSS / API options (maintenance evidence, Dec 2026)

| Option | Role | License | Latest release / activity | Verdict |
|---|---|---|---|---|
| Own spec + Rune renderer | Widget schema/render | — | — | **Recommended.** Only option consistent with native/no-WebView/validated-schema rules. |
| schemars | Generate JSON Schema from Rust types for model/MCP consumption | MIT | 1.2.3, 2026-10-12 | Adopt when publishing the spec schema; small, maintained. |
| jsonschema (Stranger6667) | Validate specs/datasets against JSON Schema | MIT | 0.65.0, 2026-12-07 | Adopt if hand-rolled validation grows; also serves Crusoe dataset validation. |
| Grafana | Reference for dashboard/alert UX patterns only | AGPL-3.0 | v13.4.0, 2026-12-08; pushes 2026-12-11 | Do not embed (AGPL + Go web stack). Pattern reference. |
| Apache Superset | Reference for BI exploration patterns | Apache-2.0 | 6.1.0, 2026-05-13 (7.0.0 RCs Oct–Nov 2026); pushes 2026-12-11 | Do not embed (Python web stack). Pattern reference; permissive license if a hosted BI sidecar is ever wanted. |
| cedar2025/Xboard | Namesake candidate | MIT | No releases; last push 2026-11-02; light maintenance | Do not adopt; see §2.1. |

### 2.6 Permissions

- Spec creation/edit: user-approved revision; agent-proposed specs are
  inert until approved (like memory suggestions).
- Binding scopes: `dashboard.read_local`, `dashboard.read_import:<id>`,
  `dashboard.fetch:<host>` (exact host, reusing HTTPS retrieval policy),
  `usage.read`, `usage.budget_write` (user only).
- Refresh policy: standing approval must name spec revision, bindings,
  cadence floor, and monthly cost cap; any spec/binding change revokes it
  (consistent with "regranting identical content is a new authorization").
- Cross-agent: a dashboard belongs to an owner agent/workspace; sharing is
  an explicit grant of a spec revision + snapshot read, never live query
  rights by default.

### 2.7 Data model (SQLite additions)

- `dashboards(id, owner_agent, title, current_rev, created, archived)`
- `dashboard_specs(dashboard_id, rev, spec_json, spec_hash, approved_by,
  approved_at, PRIMARY KEY(dashboard_id, rev))`
- `dashboard_snapshots(id, dashboard_id, spec_rev, run_id, taken_at,
  status, payload_json, error)` — payload bounded (e.g. ≤256 KiB, matching
  existing retrieval bound); prune by retention policy.
- `usage_events(id, ts, agent_id, pack, meter, quantity, unit, run_id,
  provider, cost_estimate_micro, meta_json)` append-only;
  `usage_budgets(id, scope, meter, period, limit_qty, alert_pct, hard_stop)`
- `query_registry` is code, not a table; specs reference query IDs +
  registry version.

### 2.8 Acceptance tests

- Spec validation: unknown widget/binding/query, oversize payload, bad
  units/time range, and script-like strings all rejected inertly; valid
  spec round-trips and renders from fixture snapshots (Rune Inspector +
  pixel check per Napkin rules).
- Missing vs zero: binding returning no rows renders "unavailable", never 0.
- Refresh: approved spec refreshes local bindings after restart; changed
  spec revokes standing policy; network binding without approval sends
  nothing (assert with loopback fixture); failed refresh keeps last good
  snapshot with staleness badge.
- Usage: concurrent metered runs cannot overspend a hard-stop budget
  (atomic reservation, mirroring JB26); ledger is append-only (trigger);
  rollups match hand-computed fixtures across timezone boundaries.
- Isolation: agent B cannot read agent A's dashboard/snapshots/usage
  without a grant; revocation takes effect on next refresh.

### 2.9 Sequencing / effort

1. Usage ledger + budgets (1–2 wks) — unblocks Job Buddy credits, Crusoe
   cost caps, voice minutes.
2. Widget spec + validator + 4 widget kinds + local bindings (2–3 wks).
3. Snapshot refresh via schedules + staleness UI (1–2 wks).
4. Imported-data and approved-HTTPS bindings (1 wk); briefs via
   notifications (depends §6.5).

### 2.10 Risks

- Scope creep into a BI tool — cap widget kinds; no ad-hoc SQL, no joins
  beyond registered queries.
- Model-generated specs as an exfiltration channel (binding params encoding
  data into a fetch URL) — host allowlist, param schema, no free-form URLs.
- Snapshot storage growth — bounds + retention from day one.
- Usage numbers from providers are estimates; label them as such, never
  present as billing truth.

## 3. Crusoe

### 3.1 Identity and ambiguity

Project definition (`docs/AGENT_PLATFORM.md` §5): *"Crusoe: optional
schema-constrained model evaluation/fine-tuning pipeline; not required for
base app."* Starter: "Evaluation and engineering review plan; no training
job… Do not claim a model was trained."

External identity is **not ambiguous**: Crusoe (Crusoe Cloud / Intelligence
Foundry) is a real AI-infrastructure company whose **Serverless
Fine-Tuning** reached general availability in 2026: choose an open base
model (Qwen, DeepSeek, Llama, Gemma, gpt-oss, GLM…), upload JSONL/Parquet
(≤3 GB, chat `messages` format, assistant-turn loss masking), LoRA training
with automatic validation loss/early stopping, checkpoints in object
storage, deploy to self-serve inference or download safetensors weights,
full lineage (dataset/config/eval), token-based pricing, customer-managed
keys, OpenAI-compatible API/SDK/UI. Evaluation is built into each run;
LLM-as-judge scoring was in preview. That is precisely "schema-constrained
evaluation/fine-tuning pipeline", so the codename almost certainly
references this capability shape (whether or not the owner intends to use
Crusoe the vendor).

**Design consequence:** implement Crusoe as a *provider-neutral* eval +
fine-tune job pipeline with Crusoe Cloud as one possible backend, alongside
local sidecar training and other APIs. The base app must run fully without
any of them.

### 3.2 Capabilities / workflows

1. **Evaluation first (the valuable half):** versioned eval suites —
   datasets of cases (input, expected properties, deterministic assertions,
   optional judge rubric), run against a named model/provider/prompt/Soul
   revision, scored, compared to a frozen baseline, with regression gates.
   This directly serves the project's existing QA culture (nextest,
   mutation sampling, independent verification) and every pack: Job Buddy
   answer-grounding, Scout dedup/outreach quality, Groovy routine safety,
   Orbit spec validity, Xboard brief accuracy, JARVIS command parsing.
2. **Dataset curation with consent:** build training/eval sets only from
   explicitly approved sources (user-selected Library items, exported
   transcripts the user reviews, synthetic generation labeled as such).
   Never silently train on memory/chat history. Schema-validate every
   record (JSONL `messages` shape) before any upload — "schema-constrained"
   in the project definition.
3. **Fine-tuning jobs (opt-in):** submit LoRA job to a backend (Crusoe API,
   local Axolotl/TRL sidecar, or another provider), track status/cost/
   checkpoints, download adapter, register it as a candidate model.
4. **Promotion gate:** a fine-tuned adapter becomes selectable only after
   passing the same eval suite vs baseline + explicit user approval;
   rollback = reselect previous model revision. No auto-promotion.
5. **Lineage & reproducibility:** every run records dataset hash, config,
   base model + revision, seed where supported, code/tool versions, cost,
   and eval results — mirroring Crusoe's own lineage pitch and the
   project's evidence discipline.

### 3.3 Shared-capability mapping

Crusoe consumes: ingestion/record store (datasets), scheduling + durable
worker (long jobs), usage ledger (token/GPU cost), notifications (job
done/regression), approvals (upload, spend, promotion), memory grants
(dataset consent). It provides: the eval harness every pack needs before
its model-facing behavior can be trusted, and the model-registry/promotion
contract Orbit/Groovy/JARVIS consume when they pin a model.

### 3.4 Architecture (Rust fit / sidecar rationale)

- **Native Rust:** eval suite/case/result store, deterministic assertion
  engine (exact/contains/regex/JSON-schema/tool-call-shape checks),
  baseline diffing, job state machine in the typed run registry
  (`EvalRun`, `FineTuneJob` operations with unknown-outcome semantics —
  a timed-out submit is reconciled by provider job ID, never blindly
  resubmitted), dataset validator (reuse `jsonschema` crate if adopted),
  cost estimation + budget reservation via Xboard ledger.
- **Sidecar (Python) for training/eval frameworks:** TRL/PEFT/Axolotl and
  Inspect/promptfoo are Python/Node ecosystems; linking them into the Rust
  binary is neither possible nor desirable. Run them as separately
  provisioned, version-pinned, loopback-only workers speaking the same
  pattern as the existing trusted MCP loopback boundary: explicit port,
  bounded JSON, no credentials passed through the model, telemetry disabled
  by environment (Axolotl and HF libraries phone home by default — set
  `AXOLOTL_DO_NOT_TRACK=1`, `HF_HUB_DISABLE_TELEMETRY=1`).
- **API backend:** Crusoe (and OpenAI-compatible fine-tuning APIs) via
  existing `reqwest`/rustls; API key in the credential store, never in
  prompts, datasets, or logs. Upload is a consequential action: approval
  binds dataset hash + destination + estimated cost cap.
- **Local inference for eval:** existing provider adapters first; optional
  llama.cpp/mistral.rs sidecar later if offline eval of local models is
  needed. Do not add a Rust ML framework (candle/burn) for training —
  ecosystem gravity is Python/CUDA; Rust orchestrates.

### 3.5 OSS / API options (maintenance evidence, Dec 2026)

| Option | Role | License | Latest release / activity | Verdict |
|---|---|---|---|---|
| Crusoe Serverless Fine-Tuning API | Hosted LoRA fine-tune + eval + deploy/download | Commercial API (weights downloadable, safetensors) | GA 2026; docs current Dec 2026 | **Recommended hosted backend candidate** — matches codename; verify pricing/region/terms at adoption; owner account + spend approval required. |
| Inspect AI (UK AISI + Meridian) | Agent/model eval framework, sandboxed solvers/scorers, 200+ evals | MIT | 0.3.292, 2026-11-23 (releases ~weekly; 0.3.291 2026-11-17) | **Recommended sidecar** for serious agent evals. |
| promptfoo | YAML prompt/app regression tests + red-teaming, CI-friendly | MIT (part of OpenAI since Mar 2026 acquisition; remains MIT) | 0.126.0, 2026-11-18 | **Recommended sidecar** for lightweight prompt regression; note ownership change. |
| lm-evaluation-harness (EleutherAI) | Academic model benchmarks | MIT | v0.4.13, 2026-08-31 | Optional; only for base-model comparison, not app behavior. |
| Axolotl | YAML-config LoRA/QLoRA/full FT + preference tuning | Apache-2.0 | 0.21.1, 2026-10-27 | **Recommended local training sidecar** (reviewable YAML fits approval model); disable telemetry. |
| TRL + PEFT (Hugging Face) | Trainer/adapter libraries under most toolkits | Apache-2.0 | TRL 1.20.0, 2026-12-09; PEFT 0.22.0, Nov 2026 | Use via Axolotl; direct use only for custom objectives. |
| LLaMA-Factory | Low-code FT breadth | Apache-2.0 | 0.9.5, 2026-05-30 | Alternative; slower cadence than Axolotl. |
| Unsloth | Fast single-GPU LoRA | Apache-2.0 core, AGPL-3.0 Studio UI | 2026.12.4 (PyPI) | Optional; mind split license + telemetry default. |
| MLflow | Experiment tracking/eval observability | Apache-2.0 | 3.16.1, 2026-09-16 | Optional sidecar; native SQLite lineage may suffice — avoid a second store of record. |

### 3.6 Permissions

- `eval.run:<suite>` (local, deterministic — low risk), `eval.judge`
  (spends provider tokens; budget-capped), `dataset.export:<hash>`
  (consequential; exact-hash approval), `finetune.submit:<backend>`
  (spend + data-egress approval with cost cap), `model.promote`
  (user-only), `model.select` per agent.
- Datasets derived from memory/transcripts require the same explicit,
  revision-specific grants as memory sharing; revoking a grant blocks
  future dataset builds and flags derived datasets.
- Training sidecar: no network except declared model/dataset endpoints,
  no access to the main SQLite DB or credential store; receives a
  content-addressed dataset file + config, returns checkpoints + metrics.

### 3.7 Data model

- `eval_suites(id, name, rev, spec_json, spec_hash)`,
  `eval_cases(id, suite_rev, input_json, assertions_json, tags)`
- `eval_runs(id, suite_rev, subject_json /*model/prompt/soul revs*/,
  run_id, status, started, finished, cost_micro)`,
  `eval_results(id, eval_run_id, case_id, output_json, scores_json, pass)`
- `datasets(id, name, rev, source_grants_json, record_count, sha256,
  schema_id, created)`, records as content-addressed files in Library-style
  storage, not blobs in SQLite.
- `finetune_jobs(id, backend, base_model, dataset_id, config_json,
  config_hash, provider_job_id, status, cost_micro, checkpoint_refs_json,
  run_id)`; `model_registry(id, name, kind /*provider|adapter|local*/,
  ref, lineage_json, eval_run_id, promoted_at, retired_at)`

### 3.8 Acceptance tests

- Deterministic suite runs offline against scripted inference; identical
  inputs ⇒ identical scores; baseline diff flags a planted regression and
  passes a planted fix.
- Judge scoring is labeled non-deterministic, budget-capped, and never the
  sole gate for promotion.
- Dataset validator rejects malformed JSONL, non-`messages` records,
  oversize files, and records containing credential-shaped strings;
  export without exact-hash approval sends nothing (loopback fixture).
- Fine-tune submit timeout ⇒ status `unknown`, reconciled by provider job
  ID, no duplicate job (fixture server); cost cap reservation blocks
  overspend under concurrency.
- Promotion requires passing eval + user approval; rollback restores prior
  model; unpromoted adapter is not selectable by any agent.
- Sidecar isolation: training worker cannot read main DB/credentials
  (fixture), telemetry env vars set, version pinned and recorded.

### 3.9 Sequencing / effort

1. Native eval core (suites, assertions, baseline diff) — 2–3 wks.
   Immediately useful for all packs; no external account.
2. promptfoo/Inspect sidecar adapter (import/export results) — 1–2 wks.
3. Dataset curation + validator + consent grants — 1–2 wks.
4. One fine-tune backend behind approval (Crusoe API *or* Axolotl local,
   owner chooses) + model registry/promotion — 2–4 wks + account/GPU.

### 3.10 Risks

- Fine-tuning on personal data: memorization/leakage, consent revocation
  cannot un-train weights — warn explicitly, prefer eval + prompting/RAG
  first (fine-tuning teaches format/tone, not facts).
- Judge-model bias/cost; benchmark contamination (Crusoe's own launch
  noted regressions likely from contamination) — keep private held-out
  cases, never publish the full suite.
- Provider lock-in/pricing changes; adapter portability (safetensors/GGUF
  export) as an adoption criterion.
- GPU sidecar operational weight on a 14 GB laptop-class machine — hosted
  backend or small-model QLoRA only; serialize heavy jobs.

## 4. JARVIS

### 4.1 Identity and ambiguity

Project definition (`docs/AGENT_PLATFORM.md` §8): *"JARVIS: voice mode,
consent-based voice preferences, action previews, reminders."* Starter:
"Personal assistant checklist and reminder design; no audio service."
Current code: voice is a preview dialog ("Voice recording and selection
require a connected audio provider"); mic button is labeled "UI preview
only".

External identity: **generic archetype, not a product.** "JARVIS" is the
fictional assistant name reused by dozens of unrelated projects (e.g. an
Android accessibility voice assistant, GPL-3.0, updated 2026-12-09; several
Python/PyPI "project-jarvis"/"personal-jarvis" packages; HUD-style desktop
toys). None is a canonical referent, and none should be adopted wholesale —
several are copyleft, phone-accessibility-based, or immature. The
capability set is the standard voice-assistant loop: wake/push-to-talk →
STT → intent/action preview → approval for consequential actions → TTS
reply, plus reminders and per-user voice preferences. Trademark note: keep
"JARVIS" as an internal codename; ship under T.A.R.A. branding.

### 4.2 Capabilities / workflows

1. **Push-to-talk dictation (first):** hold mic → local STT → transcript
   lands in the composer for review/edit → normal send path. No new
   authority; fixes the current preview-only mic honestly.
2. **Spoken replies:** optional TTS for assistant messages with per-agent
   voice preference (consent-based: user picks voice, rate, language;
   no voice cloning of real people without their consent — default off).
3. **Voice commands with action previews:** transcript → typed command
   proposal (same registry as text) → on-screen + spoken preview →
   explicit confirmation for anything consequential. Voice is an input
   modality, never an approval bypass. Low-confidence transcripts must
   ask, not act.
4. **Reminders:** voice-created reminders ride existing schedules;
   delivery via notifications (§6.5) with optional spoken announcement
   when the app is foregrounded.
5. **Wake word (last, opt-in):** always-listening is a privacy posture
   change: off by default, local-only detection, visible listening
   indicator, hard mute, no audio leaves the device before wake + consent
   to the chosen STT backend.
6. **Full-duplex conversation (optional, hosted):** realtime speech-to-
   speech via provider API for users who opt in, with per-minute cost
   shown from the usage ledger and a hard session cap.

### 4.3 Shared-capability mapping

JARVIS consumes: approvals/run registry (action previews), scheduling
(reminders), notifications, memory/goals context, usage ledger (voice
minutes), provider adapters. It provides: the audio I/O layer (capture,
VAD, STT, TTS) reusable by meeting notes, voice notes as task instructions
(SR-097), and accessibility dictation everywhere in the app.

### 4.4 Architecture (Rust fit / sidecar rationale)

- **Native Rust:** audio capture/playback via `cpal` (actively maintained;
  ALSA/PipeWire/PulseAudio/CoreAudio/WASAPI backends), VAD via `earshot`
  (pure Rust, Apache-2.0 OR MIT, 2.0.0 2026-11-28) or Silero VAD model,
  session state machine, transcript→command proposal glue, preferences UI.
- **STT sidecar or linked engine:** `sherpa-onnx` Rust crate (Apache-2.0,
  2.0.3 2026-11-22) gives offline STT/TTS/VAD/wake-word in one runtime —
  best single dependency; alternatively `whisper-rs` (Unlicense bindings
  over MIT whisper.cpp, 0.16.0 2026-03-12) for Whisper quality. Models are
  downloaded artifacts with their own licenses — pin + hash + consent
  before download, store outside the DB.
- **TTS:** Kokoro-82M (Apache-2.0 code+weights) via sherpa-onnx/ONNX for
  quality; Piper (GPL-3.0 engine — sidecar process only, never link;
  voice datasets vary, some CC BY) as lightweight fallback. Check voice
  dataset license per voice.
- **Wake word:** openWakeWord-style local model via sherpa-onnx keyword
  spotting; avoid proprietary wake-word SDKs for the base app.
- **Hosted realtime (optional):** OpenAI Realtime / GPT-Live class APIs
  (~$0.05/min + backend model for GPT-Live-1 as of late 2026; Realtime
  audio token pricing higher and cache-sensitive) behind explicit opt-in,
  ephemeral credentials, and ledger caps. Pipecat (BSD-2-Clause, v1.18.0
  2026-12-05) or LiveKit Agents (Apache-2.0, 1.9.1 2026-12-02; turn-detector
  weights restricted to LiveKit use) only if telephony/multi-party voice
  becomes a requirement — both are Python server stacks, i.e. sidecars,
  and overkill for a desktop companion's first voice slice.

### 4.5 OSS / API options (maintenance evidence, Dec 2026)

| Option | Role | License | Latest release / activity | Verdict |
|---|---|---|---|---|
| sherpa-onnx (Rust crate) | Offline STT/TTS/VAD/keyword spotting | Apache-2.0 | crate 2.0.3, 2026-11-22 | **Recommended** primary voice runtime. |
| whisper.cpp / whisper-rs | Whisper STT | MIT / Unlicense bindings | whisper-rs 0.16.0, 2026-03-12; whisper.cpp frequent releases | Recommended alternative/complement for STT quality. |
| Kokoro-82M | TTS voices | Apache-2.0 (code+weights) | Current in 2026 voice stacks | **Recommended** default TTS. |
| Piper | Lightweight TTS | GPL-3.0 engine; per-voice dataset licenses | 1.4.2 engine referenced Nov 2026 | Sidecar-only fallback; license-check each voice. |
| earshot | Pure-Rust VAD | Apache-2.0 OR MIT | 2.0.0, 2026-11-28 | Recommended if VAD needed outside sherpa-onnx. |
| cpal | Audio I/O | Apache-2.0 | Active; updated Dec 2026 | **Recommended** capture/playback. |
| Pipecat | Voice-agent pipeline framework | BSD-2-Clause | v1.18.0, 2026-12-05 | Later, only for telephony/streaming scale. |
| LiveKit Agents | Voice agents + media/SIP stack | Apache-2.0 (turn models restricted) | 1.9.1, 2026-12-02 | Later, only if calls/multi-party required. |
| OpenAI Realtime / GPT-Live API | Hosted speech-to-speech | Commercial API | GPT-Live-1 GA 2026-09-10, ~$0.05/min + backend | Optional opt-in; cost/privacy disclosure required. |

### 4.6 Permissions

- `audio.capture` (OS mic permission + in-app toggle; indicator while
  live), `audio.wake_word` (separate opt-in), `voice.tts`,
  `voice.cloud_stt:<provider>` / `voice.realtime:<provider>` (audio egress
  consent, per provider), `voice.clone` (default deny; requires documented
  consent of the voice owner).
- Transcripts are user data: stored only if the user sends/saves them;
  raw audio retained only on explicit opt-in with retention limit.
- Voice-initiated consequential actions require the same exact approval
  as typed ones; spoken "yes" alone is insufficient for high-risk actions
  (require on-screen confirmation) — protects against TV/other-speaker
  false accepts.

### 4.7 Data model

- `voice_preferences(agent_id, voice_id, rate, language, tts_enabled,
  wake_enabled, stt_backend, cloud_consent_json)`
- `voice_sessions(id, agent_id, started, ended, backend, minutes_metered,
  transcript_saved)` — audio itself not in SQLite.
- Reminders reuse `scheduled_proposals/occurrences`; no parallel table.
- Model artifacts registry: `voice_models(id, kind, name, version, sha256,
  license, path)` shared pattern with Crusoe's model registry.

### 4.8 Acceptance tests

- Push-to-talk with fixture audio files (no live mic in CI): transcript
  accuracy on a small golden set per language; silence/noise ⇒ no command
  proposed; barge-in/stop halts TTS within a bounded time.
- Command preview: voice-proposed consequential action cannot execute
  without on-screen approval; low-confidence transcript asks clarification;
  revoked mic permission degrades to honest disabled state.
- Privacy: wake-word off ⇒ no capture (assert no audio stream opened);
  local STT mode makes zero network calls (loopback fixture);
  cloud mode sends only after consent and meters minutes to the ledger.
- Preferences persist across restart; per-agent voices don't leak across
  agents; reminder created by voice fires through the normal schedule path.

### 4.9 Sequencing / effort

1. Push-to-talk dictation (cpal + sherpa-onnx/whisper) into composer —
   2–3 wks including model download/consent UX.
2. TTS replies + voice preferences — 1–2 wks.
3. Voice command proposals + previews + voice reminders — 2 wks
   (depends on model-proposed typed tools, a known open gate).
4. Wake word (opt-in) — 1–2 wks + privacy review.
5. Hosted realtime conversation — 2–3 wks + provider account/cost policy.

### 4.10 Risks

- Always-listening privacy/trust — default off, local only, visible state.
- False accepts executing actions — preview + on-screen confirm; never
  voice-only approval for consequential actions.
- Model/voice licensing traps (GPL engine, CC-BY voices, restricted turn
  models) — registry records license per artifact.
- Latency/quality on laptop CPU — small models first, measure on target
  hardware, degrade honestly.
- Accessibility expectations — dictation must work with keyboard-only
  flow and screen-reader labels, per existing QA practice.

## 5. Cross-cutting note on the other four packs (for §6)

From project docs: **Job Buddy** — profile/resume parsing, job discovery
(Greenhouse/Lever/Workable/Wellfound adapters, Brave Search), matching,
ATS form detection, missing-info review, approval-before-submit, durable
status, quotas/billing (34-point parity register). **Scout** —
source-grounded research, deduplication, lead review, draft outreach.
**Groovy** — configurable specialist bots, UTC scheduling with IANA
timezone, run/pause/resume/edit lifecycle. **Orbit** — typed generative UI,
per-agent tool sessions, persistent cloud desktop, routine logs. Current
state for all: starters + (Job Buddy) in-memory guarded lifecycle core;
no live adapters.

## 6. Shared capabilities to build once across all seven (prioritized)

Priority = (number of packs unblocked × risk retired) ÷ effort, respecting
the project's HOLD/evidence discipline. "Build once" means one typed
service + data model + approval contract consumed by every pack; packs add
only domain logic.

### P0 — foundations (build first, in this order)

1. **Typed command / approval / run-registry completion.** Extend the
   existing registry with: model-proposed typed tool calls (proposals, not
   execution), per-operation permission scopes, budget reservation hooks,
   and structured result/evidence payloads. *Serves: all 7.* This is the
   seam every pack's consequential action must pass through; without it,
   each pack invents its own unsafe path. Effort 3–5 wks. Acceptance:
   denied/stale/revoked approval, unknown-outcome, and cross-agent
   isolation tests per operation type.
2. **Source ingestion + record store with provenance & dedup.** One
   pipeline: fetch (public HTTPS today; connectors/MCP later) → normalize
   to typed records (job, lead, metric snapshot, dataset record, document)
   → content hash + source URL + fetched-at + extractor version → dedup
   (exact hash + fuzzy key) → review queue. *Serves: Job Buddy (jobs),
   Scout (leads), Xboard (metric data), Crusoe (datasets), Orbit
   (research), Groovy (routine inputs), JARVIS (reminder context).*
   Job-board reality check (Dec 2026): Greenhouse, Lever, Ashby, and
   Workable all expose public, unauthenticated JSON job-board endpoints
   per company token — ingestion can start read-only with zero accounts,
   respecting rate limits/terms and caching (JB10's six-hour cache).
   Effort 3–4 wks for core + first two adapters.
3. **Scheduling completion: IANA timezone + durable worker policy.**
   Current schedules are interval/seconds-based and proposal-only. Add:
   cron-expression parsing with timezone/DST correctness (evaluate
   `croner`; note `tokio-cron-scheduler` 0.15.1, Oct 2025, MIT/Apache-2.0
   has a known timezone-offset staleness behavior — the existing SQLite
   occurrence engine is better; add parsing, don't replace the engine),
   calendar rules (weekday/time), missed-run policy, and a *standing-policy*
   approval class for low-risk recurring execution with budget caps and
   instant revoke. *Serves: Groovy (core), Xboard refresh, Job Buddy
   search, Scout monitoring, JARVIS reminders, Crusoe eval cadence, Orbit
   routines.* Effort 2–4 wks. This is also the gate for any "always-on"
   claim — no daemon/hosted worker until owner approves deployment shape.
4. **Notifications.** One service: in-app inbox (exists in embryo), OS
   desktop notifications (`notify-rust`, Apache-2.0 OR MIT — verify current
   version at adoption), optional push via ntfy-style relay later;
   per-agent/pack preferences, quiet hours, dedup/coalescing, deep links
   to the exact approval/run. *Serves: all 7* (approvals waiting, job
   matches, refresh failures, eval regressions, reminders, routine
   results). Effort 1–2 wks for desktop + preferences.

### P1 — high leverage

5. **Browser automation sidecar with approvals.** Isolated browser
   profile per agent/task, deterministic steps where possible,
   model-guided `act/observe/extract` where not, live preview + user
   takeover (login/CAPTCHA), replay/evidence capture, domain allowlists,
   and the existing rule: submit/send/purchase only on exact approved
   payload. Options (Dec 2026): Playwright (Apache-2.0, v1.65.x Nov 2026)
   as the deterministic substrate; Stagehand (MIT, actively releasing —
   3.7.5 on 2026-12-11) for schema-validated AI primitives on Playwright;
   browser-use (MIT, 1.0.x Nov 2026) for autonomous loops — higher risk,
   constrain heavily. All are Node/Python ⇒ sidecar process, loopback
   control channel, no credential access. *Serves: Job Buddy (ATS),
   Scout (research/outreach prep), Orbit (cloud desktop precursor),
   Groovy (web routines), Xboard (authenticated sources), JARVIS
   (voice-initiated web tasks).* Effort 4–6 wks to a safe v1. Biggest
   single risk surface — sequence after P0.1/P0.4 so approvals and
   notifications exist first.
6. **Memory retrieval upgrade.** Current: scoped memories + lexical
   retrieval. Add hybrid search inside SQLite: FTS5 (built-in) +
   `sqlite-vec` (MIT/Apache-2.0; v0.1.9 2026-03-31, crate alpha line —
   pin carefully, extension-loading is a security boundary) with local
   embeddings, keeping provenance/grants/revocation semantics identical.
   *Serves: all 7* (profile facts for Job Buddy, lead context for Scout,
   preferences for JARVIS/Groovy, dataset consent for Crusoe). Effort
   2–3 wks. Do not adopt a separate vector DB for a single-user local app.
7. **Widget/dashboard rendering (Xboard core, §2).** *Serves: Xboard,
   Orbit (typed generative UI = same spec/renderer with interactive
   bindings), and contextual cards for Job Buddy/Scout/Groovy/Crusoe.*
   Effort per §2.9.
8. **Usage ledger + budgets (Xboard §2.2.4).** *Serves: Job Buddy
   credits, Crusoe cost, JARVIS minutes, Groovy/Orbit routine accounting,
   provider spend generally.* Effort 1–2 wks. Build before any paid
   backend is connected.

### P2 — differentiating, after P0/P1

9. **Evaluation harness (Crusoe §3.2.1).** Gates model-facing behavior in
   every pack; also the regression net for prompt/Soul/model changes.
   Effort per §3.9.
10. **Voice I/O layer (JARVIS §4).** Dictation/TTS first. *Serves:
    JARVIS, accessibility everywhere, voice notes (SR-097), meeting
    capture later.* Effort per §4.9.
11. **Connector hub hardening: MCP via official `rmcp`.** Current MCP is a
    hand-rolled restricted loopback client. The official Rust SDK `rmcp`
    (Apache-2.0; 3.12.1 on 2026-12-02, 3.13.0 reported 2026-12-09) is
    Tier-1 and fast-moving — adopt behind the existing permission model
    when authenticated/remote MCP, pagination, or stdio servers are
    required; pin exact versions and re-audit on upgrade (protocol
    revisions are landing frequently). *Serves: all 7* integrations.
    Effort 2–3 wks.
12. **Document generation** (reports/resumes/briefs: PDF/spreadsheet/
    slides from typed data). *Serves: Job Buddy (resume), Scout
    (outreach/research reports), Xboard (briefs), Crusoe (eval reports).*
    Start with Markdown/HTML-free native export + one PDF path; defer
    full office formats. Effort 2–4 wks.

### Explicitly not build-once (pack-local or deferred)

- ATS submission logic, lead scoring, fine-tuning backends, wake word,
  cloud desktop, hosted billing/multi-tenancy: pack-local or
  owner-decision-gated; shared services above are their substrate.
- Separate dashboards/navigation per pack: rejected by project rules.
- A general workflow-automation clone (n8n-style canvas): Groovy routines
  on the typed plan/run registry cover the need without a second engine.

### Suggested sequence (single-team, evidence-gated)

1. P0.1 registry completion + P0.8 usage ledger (parallelizable).
2. P0.2 ingestion + Job Buddy/Scout read-only adapters (public ATS JSON,
   search) — first visible user value, zero submission risk.
3. P0.3 scheduling/timezone + P0.4 notifications — Groovy becomes real;
   Xboard refresh and JARVIS reminders ride along.
4. P1.7 widget spec/renderer (Xboard v1, Orbit precursor).
5. P1.5 browser sidecar (Job Buddy preparation → approved submission;
   Scout research) — only with approvals/notifications/ledger live.
6. P1.6 memory hybrid retrieval; P2.9 eval harness (start earlier in
   parallel if a second engineer exists — it de-risks everything).
7. P2.10 voice dictation/TTS; Crusoe fine-tuning backend; JARVIS wake
   word/realtime; Orbit cloud desktop — each behind its own owner gate.

## 7. Ambiguities and owner decisions needed

1. **Xboard referent:** internal codename (assumed) vs cedar2025/Xboard
   proxy panel. If the latter, scope changes entirely (and conflicts with
   native-app rules) — confirm before building.
2. **Crusoe backend:** hosted Crusoe API (account + spend + data egress)
   vs local Axolotl sidecar (GPU time) vs eval-only for now (recommended
   start).
3. **JARVIS privacy posture:** push-to-talk only (recommended start) vs
   wake word; local STT/TTS vs cloud; any voice-cloning (recommend no).
4. **Always-on execution:** installed daemon / hosted worker is the gate
   for Groovy/Xboard/JARVIS reminders firing with the app closed —
   deployment shape + cost need explicit approval (already flagged in
   project docs).
5. **Browser automation risk appetite:** read-only research first
   (recommended) vs form-filling/submission, and which domains are
   allowlisted.

## 8. Sources

Project (laptop, baseline `f6e7734`): `docs/AGENT_PLATFORM.md`,
`docs/Master Spec.md`, `docs/Napkin.md`, `docs/Parallel Development
Handoff.md`, `docs/JOB_BUDDY_PARITY.md`, `docs/Authorized Tools and
Scheduling.md`, `PRODUCT_RECONSTRUCTION.md`, `Cargo.toml`,
`src/workflows.rs`.

Web (accessed 2026-12-11; release/license facts as reported then):

- Xboard candidate: https://github.com/cedar2025/Xboard ;
  https://nitpicks.net/github/repos/cedar2025-xboard
- Crusoe: https://www.crusoe.ai/resources/blog/crusoe-introduces-serverless-fine-tuning ;
  https://docs.crusoe.ai/serverless-fine-tuning/fine-tune-a-model/index.html
- Eval frameworks: https://sdclabs.com/blog/ai-testing-tools/ ;
  https://www.evalshift.dev/blog/open-source-llm-evaluation-frameworks ;
  http://dev.to/shubhampalriwala/best-llm-evaluation-frameworks-2026-deepeval-vs-ragas-vs-trulens-vs-promptfoo-vs-inspect-3hfk
- Fine-tuning frameworks: https://indexagentica.com/compare/fine-tuning-frameworks/ ;
  https://ia-on-prem.damien.becherini.fr/en/03-stack-logicielle/local-fine-tuning/
- Voice: https://ml-rust.github.io/categories/speech-audio/ ;
  https://www.vaquill.ai/blog/open-source-voice-ai-agent-frameworks ;
  https://www.aivoicebase.com/blog/open-source-models-for-voice-agents ;
  https://github.com/RustAudio/cpal
- Dashboards: https://osssoftware.org/compare/apache-superset-vs-grafana/ ;
  https://kxdevelopers.com/blogs/best-open-source-bi-dashboard-tools-2026
- Schema crates: https://crates.io/crates/jsonschema ;
  https://crestoftech.com/packages/crates/schemars
- Browser automation: https://gettoolfinder.com/blog/browser-use-vs-stagehand-vs-skyvern ;
  https://www.harness-hub.org/projects/stagehand ;
  https://browsebench.com/tools/
- Job-board APIs: https://kossinlabs.com/greenhouse-lever-ashby-jobs-api/ ;
  https://dev.to/publicjobfeeds/build-a-job-postings-feed-from-public-ats-job-board-apis-52ll
- Scheduling/MCP/memory: https://lib.rs/crates/tokio-cron-scheduler ;
  https://cronuru.com/guides/tokio-cron-scheduler-vs-apalis ;
  https://ml-rust.github.io/categories/agent-frameworks/ ;
  https://www.arewelearningyet.com/retrieval/ ;
  https://xerj.tech/compare/vectorchord-alternatives-2026
- Realtime voice pricing: https://ravoid.com/blog/openai-realtime-api-pricing/

Note: several web sources are secondary comparisons that themselves cite
GitHub/PyPI/npm/crates.io checks in Nov–Dec 2026; re-verify version,
license, and pricing at adoption time and pin exact versions.
