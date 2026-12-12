# Historical partial requirement closure program

Owner requests build-first completion of the 108 historically partial requirements with ChatGPT, Codex, Dot and Muse. Baseline f6e7734/79778b4. Recovered all four original audit slices from tara-analysis-worktrees/req-a..d/ANALYSIS-req-*.md; counts 27 + 32 + 33 + 16 = 108. Historical status is not a fresh current classification. Eleven domain entries had weak evidence per reconciliation. Preserve full source wording in Requirements.md. Do not mark completed until integrated requirement-specific evidence, with independent acceptance deferred to stabilization. Some requirements depend on authorization, hosted/team services or unsupported external APIs; never substitute a stub.

## Workstream counts

| Workstream | Historical partial IDs |
|---|---:|
| Agent intelligence and orchestration | 26 |
| Computer and local files | 8 |
| Routines, notifications and activity | 10 |
| Connectors and domain research | 29 |
| Native artifacts and structured workflows | 21 |
| Job Buddy | 1 |
| Security, access and deployment | 13 |

## Closure ledger

| ID | Historical requirement | Workstream | Historical next step (audit) | Current closure |
|---|---|---|---|---|
| SR-001 | Always-on personal AI assistance | Agent intelligence and orchestration | No installed service/always-on presence; needs approved background service or hosted worker | Reconcile against current code; open for closure |
| SR-002 | Autonomous multi-step task execution | Agent intelligence and orchestration | No model-generated adaptive planning or autonomous execution; approval-gated only | Reviewed model planning/replanning, two-agent reasoning and opt-in dependency progression; full autonomy/live acceptance open |
| SR-003 | Background processing between conversations | Agent intelligence and orchestration | Worker creates review proposals only, never invokes provider/tools; GUI must approve/execute | Reconcile against current code; open for closure |
| SR-005 | Persistent agent identity across devices | Agent intelligence and orchestration | Single-device only; cross-device sync unimplemented (`docs/Requirements.md` SR-005 row) | Reconcile against current code; open for closure |
| SR-007 | Learning preferences and working styles | Agent intelligence and orchestration | No automatic learning; inferences require opt-in + human review, working-style model absent | Reviewed AI skill extraction, owner-scored evidence and preferred revision selection/restore; controlled evaluation/automatic learning open |
| SR-008 | Remembering projects, responsibilities, goals | Agent intelligence and orchestration | No first-class project/responsibility entities; goals only, sharing is per-revision grant | Reconcile against current code; open for closure |
| SR-009 | Personalized recommendations/suggestions | Agent intelligence and orchestration | Suggestions are bundled constants, not generated from user context; `generate_feed_preview` `src/app.rs:955` only bumps a counter | Reconcile against current code; open for closure |
| SR-015 | Proactive research/discovery | Agent intelligence and orchestration | Nothing proactive/autonomous; user must supply exact URL and approve; no search | Reconcile against current code; open for closure |
| SR-016 | Proactive identification of tasks needing attention | Agent intelligence and orchestration | No attention-detection engine over mail/calendar/goals; only user-created schedules surface | Reconcile against current code; open for closure |
| SR-017 | Long-term goal planning/progress tracking | Agent intelligence and orchestration | Progress = done flag + plan step state; no milestones, dates, or progress analytics | Plan/batch progress, editable trackers and numeric previews; milestone history open |
| SR-018 | Breaking goals into actionable steps | Agent intelligence and orchestration | Breakdown is manual; model-generated adaptive planning unimplemented (`README.md`) | Reviewed editable AI goal decomposition and team dependency plan generation; live inference/native acceptance pending |
| SR-019 | Coordinating responsibilities across conversations | Agent intelligence and orchestration | No responsibility registry or cross-conversation coordinator; context sharing only | Persistent team assignments and explicit exact recipient excerpts; broader responsibility registry open |
| SR-020 | Connected-application context awareness | Agent intelligence and orchestration | No real app connectors (Gmail/Calendar/Drive/GitHub are directory rows); MCP is loopback-only | Reconcile against current code; open for closure |
| SR-022 | Primary agent as central coordinator | Agent intelligence and orchestration | No coordinator dispatching/monitoring specialists; user initiates each handoff | Reviewed AI specialist recommendations and editable team dependency plans; explicit acceptance and manual queue; full autonomous coordination open |
| SR-027 | Agent-to-agent communication/collaboration | Agent intelligence and orchestration | No dialogue, negotiation, shared workspace, or iterative collaboration | Reviewed AI team plans, persistent handoffs, explicit shared excerpts and AI synthesis; iterative collaboration open |
| SR-031 | Creating/importing/sharing agent templates | Agent intelligence and orchestration | Sharing/export of templates still open (`docs/Progress.md` marketplace milestone); no user template import from file | Reconcile against current code; open for closure |
| SR-044 | Website navigation and interaction | Computer and local files | No in-app navigation, DOM, or interaction; launch receipt does not prove page load | Native live-refreshing isolated synthetic session and human fixture control; real-site live desktop open |
| SR-046 | Online searches and information extraction | Connectors and domain research | No search engine/query; extraction is raw text/HTML/JSON only | SearXNG and Greenhouse/Lever/Workable public adapters; Workable live verification and full research scope open |
| SR-047 | Downloading/uploading files via websites | Computer and local files | No website download/upload; local file in/out only | Bounded native fixture PNG frames and takeover transitions; arbitrary input and live sites open |
| SR-052 | Local computer access with authorization | Computer and local files | Only 3 allowlisted apps + loopback MCP; no general desktop control; actual desktop launch not independently tested | Temporary per-agent synthetic contexts with expiry and owned closure; persistent authenticated desktops open |
| SR-053 | Local file/folder access with authorization | Computer and local files | No folder browsing or arbitrary path access; snapshots only, bounded text/image | Reconcile against current code; open for closure |
| SR-054 | Local browser use when cloud unsuitable | Computer and local files | Handoff only; agent cannot see or drive the local browser | Reconcile against current code; open for closure |
| SR-060 | Create/read/edit/rename/organize files | Computer and local files | No edit/rename/organize of real files; secure file/folder editing is a remaining gate | Dot-01 guarded local Library rename wired; broader file management open |
| SR-061 | One-time scheduled tasks | Routines, notifications and activity | Due time creates an approval proposal only (note/checklist/reason); no autonomous task execution, delay-seconds only | Future one-time edit and dry-run preview integrated; native QA pending |
| SR-062 | Recurring automated workflows | Routines, notifications and activity | Recurring proposals, not workflows; each occurrence needs approval; tool ops cannot be scheduled | Recurring edit, preview and history-preserving rules integrated; unattended execution remains open |
| SR-063 | Time-based triggers | Routines, notifications and activity | Relative delay only; no wall-clock/calendar/timezone triggers | Future schedule validation and editing integrated; other trigger forms remain open |
| SR-064 | Interval-based routines | Routines, notifications and activity | Bot routine text `src/app.rs:1080 start_bot_routine` is a saved description, explicitly not connected (`src/ui/bots.rs:424 routine`); real routines are schedule proposals only | Recurring interval edit and preview integrated; calendar/timezone work remains open |
| SR-069 | Routine testing before deployment | Routines, notifications and activity | Add pre-deploy dry-run with fixtures, expected outputs, no side effects | Opt-in automatic dependency proposal progression, unknown/denied pause; full automation open |
| SR-070 | Reusable automation skills/workflows | Agent intelligence and orchestration | Save/name/version/share user workflows; import/export tests | Versioned workflow/skill references, exact-evidence preferred revision and restoration; automatic activation open |
| SR-071 | Built-in skills for common tasks | Agent intelligence and orchestration | Broaden built-ins beyond note/checklist/reason; acceptance per skill | Owner-scored evaluation and reviewed preferred skill selection; controlled benchmark/built-in skill coverage open |
| SR-072 | Custom tools/workflow development | Agent intelligence and orchestration | Tool definition/validation/packaging lifecycle | Reconcile against current code; open for closure |
| SR-073 | API-based integrations | Connectors and domain research | Generic scoped API connector framework + auth | Reconcile against current code; open for closure |
| SR-074 | MCP integrations | Connectors and domain research | Authenticated/hosted MCP, pagination, transport coverage | Reconcile against current code; open for closure |
| SR-075 | Custom connectors for external software | Connectors and domain research | Connector SDK, credential scoping, install/revoke | Reconcile against current code; open for closure |
| SR-076 | Connecting authorized third-party apps | Connectors and domain research | Real OAuth connectors beyond provider/MCP | Reconcile against current code; open for closure |
| SR-077 | Reading/updating permitted app data | Connectors and domain research | Per-app read/write adapters with permission tests | Reconcile against current code; open for closure |
| SR-078 | Daily personalized briefings | Routines, notifications and activity | Daily briefing composition from live sources + delivery | Reconcile against current code; open for closure |
| SR-079 | Recurring reminders/notifications | Routines, notifications and activity | Reminder model + OS/push delivery, timezone | Reconcile against current code; open for closure |
| SR-080 | Monitoring deadlines/responsibilities | Agent intelligence and orchestration | Deadline entities, escalation, calendar import | Reconcile against current code; open for closure |
| SR-081 | Following up unresolved commitments | Agent intelligence and orchestration | Commitment extraction, ageing, follow-up drafts | Reconcile against current code; open for closure |
| SR-082 | Monitoring project progress | Agent intelligence and orchestration | Project model, progress signals, status reports | Reconcile against current code; open for closure |
| SR-083 | Monitoring business opportunities | Connectors and domain research | Live opportunity sources, dedup, alerting | Reconcile against current code; open for closure |
| SR-084 | Tracking news/industry developments | Connectors and domain research | Source subscriptions, change detection, citations | Reconcile against current code; open for closure |
| SR-085 | Preparing drafts/research ahead of tasks | Agent intelligence and orchestration | Pre-task prep policy, context assembly, delivery | Reconcile against current code; open for closure |
| SR-086 | Push notifications | Routines, notifications and activity | OS/push notification service + preferences | Reconcile against current code; open for closure |
| SR-087 | Activity and task history | Routines, notifications and activity | Unified real task/activity timeline incl. events | Reconcile against current code; open for closure |
| SR-089 | Separate side conversations | Routines, notifications and activity | Define side vs main, branching/context rules | Reconcile against current code; open for closure |
| SR-090 | Ideas/workflow discovery interface | Agent intelligence and orchestration | Generated/personalized ideas from context, ranking | Reconcile against current code; open for closure |
| SR-091 | Library for artifacts/files | Computer and local files | Artifact generation -> library, search, versions | Guarded Library rename and safe export filename; broader file workflows open |
| SR-092 | Web and desktop interfaces | Security, access and deployment | Web client or explicitly scope desktop-only | Reconcile against current code; open for closure |
| SR-116 | Email summarization/organization | Connectors and domain research | Mailbox-connected summarize/label/archive | Reconcile against current code; open for closure |
| SR-117 | Drafting email replies/follow-ups | Connectors and domain research | Thread-aware draft creation in mailbox | Reconcile against current code; open for closure |
| SR-126 | Comprehensive online research | Connectors and domain research | Search, browsing, source management, citations | Reconcile against current code; open for closure |
| SR-127 | Research across sources/connected apps | Connectors and domain research | Cross-source research orchestration | Reconcile against current code; open for closure |
| SR-128 | Compiling research into reports | Connectors and domain research | Report format, citations, library artifact | Reconcile against current code; open for closure |
| SR-129 | Fact-checking/comparing information | Connectors and domain research | Claim extraction, source verification, verdicts | Reconcile against current code; open for closure |
| SR-130 | Market/competitor research | Connectors and domain research | Market sources, competitor tracking, reports | Reconcile against current code; open for closure |
| SR-131 | Monitoring industry news/market changes | Connectors and domain research | Monitor definitions, diff/alert pipeline | Reconcile against current code; open for closure |
| SR-132 | Business strategy development | Connectors and domain research | Strategy pack: inputs, frameworks, artifacts | Reconcile against current code; open for closure |
| SR-133 | Business plans and proposals | Native artifacts and structured workflows | No business-plan schema, financials, or proposal workflow; add structured template plus acceptance test | Reconcile against current code; open for closure |
| SR-134 | Professional document creation and editing | Native artifacts and structured workflows | Plain-text note/chat/export only; no rich document model, formatting, versioning, or in-place edit | Reconcile against current code; open for closure |
| SR-136 | Spreadsheet creation and editing | Native artifacts and structured workflows | CSV/JSON text import and text-table draft only; no cells, formulas, workbook read/write | Text-cell editing, A1 range selection and reviewed TSV paste, CSV import/export; full grid and formulas open |
| SR-137 | Budget and operational model creation | Native artifacts and structured workflows | Budget draft from supplied facts only; no calculable model, scenarios, or validation | Reconcile against current code; open for closure |
| SR-139 | Data collection, cleaning and analysis | Native artifacts and structured workflows | One public HTTPS text fetch or bounded text import plus reasoning; no dataset pipeline, cleaning, or statistics engine | Table sort/filter/summary plus selected-range numeric summaries and local dashboard cards; broader analytics open |
| SR-140 | Data visualization, charts and reports | Native artifacts and structured workflows | Text metric report only; no chart rendering or data-bound visualization | Local numeric/magnitude-bar cards and range summaries; broader interactive visualization open |
| SR-143 | Custom artifacts, planners and trackers | Native artifacts and structured workflows | Note/checklist artifacts, plans and workspace items exist; generated artifact UI explicitly not connected (product.rs:918) | Local tables, cell ranges, tracker and dashboard cards; full artifact engine open |
| SR-145 | Habit trackers | Native artifacts and structured workflows | Goals/workspace items/schedule proposals can list habits; no habit records, streaks, or completion history model | Reconcile against current code; open for closure |
| SR-146 | Expense trackers | Native artifacts and structured workflows | Expense lists/drafts only (Ideas src/ui/product.rs:336); no ledger, categories, totals, or import reconciliation | Reconcile against current code; open for closure |
| SR-147 | Fitness trackers | Native artifacts and structured workflows | Goal/plan/checklist only; no workout, health-device, or metric tracking | Reconcile against current code; open for closure |
| SR-148 | Meal planners | Native artifacts and structured workflows | Plan/checklist draft only; no recipes, nutrition, grocery, or calendar integration | Reconcile against current code; open for closure |
| SR-149 | Travel planners | Native artifacts and structured workflows | Itinerary draft from supplied/fetched text; no booking, maps, prices, or live travel data | Reconcile against current code; open for closure |
| SR-152 | Study planners and learning trackers | Native artifacts and structured workflows | Goals, ordered plans, checklists and schedules; no curriculum, progress/mastery, or spaced repetition | Reconcile against current code; open for closure |
| SR-154 | Writing articles, scripts, reports, promotional copy | Native artifacts and structured workflows | Provider/reason text drafting and export; no dedicated writing workspace, citations, or document lifecycle test | Reconcile against current code; open for closure |
| SR-155 | Editing, rewriting and repurposing content | Native artifacts and structured workflows | Read imported text snapshot then reason/rewrite; no tracked changes, diff, or write-back to source | Reconcile against current code; open for closure |
| SR-160 | Writing and modifying code | Native artifacts and structured workflows | Code can be drafted/revised as text from imported snapshot; no repository access, patch apply, diff, or formatter | Reconcile against current code; open for closure |
| SR-165 | Marketing campaign research and planning | Connectors and domain research | Public-page fetch plus campaign-plan draft; no market data sources, campaign management, or execution | Reconcile against current code; open for closure |
| SR-166 | Advertising performance analysis | Connectors and domain research | Analysis of user-supplied metrics only; no ad-platform data connector | Reconcile against current code; open for closure |
| SR-167 | Content calendar creation | Connectors and domain research | Calendar-shaped plan/note and schedule proposals; no publishing calendar, channels, or posts | Reconcile against current code; open for closure |
| SR-168 | Social media content preparation | Connectors and domain research | Draft copy only; no platform formats, media, scheduling, or posting | Reconcile against current code; open for closure |
| SR-177 | Sales lead and prospect research | Connectors and domain research | Scout qualifies supplied records and drafts table; explicitly no discovery (src/workflows.rs:15-16) | Reconcile against current code; open for closure |
| SR-178 | Personalized sales proposals and outreach drafts | Connectors and domain research | Outreach/proposal draft from approved facts; no send, tracking, or CRM record | Reconcile against current code; open for closure |
| SR-180 | Customer-service response preparation | Connectors and domain research | Response draft only; no inbox, ticket system, customer history, or send | Reconcile against current code; open for closure |
| SR-181 | Sales trend and performance reporting | Native artifacts and structured workflows | Report draft from supplied data; no sales data source, trend computation, or refresh | Table-based numeric series preview; full generative live dashboards open |
| SR-183 | Financial organization and expense reporting | Native artifacts and structured workflows | Organize/report supplied CSV/text expenses as draft; no accounts, transactions, or reconciliation | Reconcile against current code; open for closure |
| SR-184 | Invoice and financial report preparation | Native artifacts and structured workflows | Invoice/report text draft and export; no invoice numbering, tax, ledger, PDF, or payment link | Reconcile against current code; open for closure |
| SR-186 | Identifying potential cost savings | Native artifacts and structured workflows | Analysis of supplied expenses; no transaction/bill data or verified savings tracking | Reconcile against current code; open for closure |
| SR-187 | Business administration and operational reporting | Native artifacts and structured workflows | Operational report/checklist/plan drafts; no business systems data or recurring report generation | Reconcile against current code; open for closure |
| SR-188 | Project management and task coordination | Agent intelligence and orchestration | Goals, ordered approved plans, schedules, delegation, workspace tasks and Activity exist; no project entity, dependencies beyond step order, resources, or team coordination | Reconcile against current code; open for closure |
| SR-189 | Product discovery and shopping research | Connectors and domain research | Fetch one reviewed public product page and draft research; no product search/catalog/comparison engine | Reconcile against current code; open for closure |
| SR-190 | Product price and specification comparisons | Connectors and domain research | Compare supplied/fetched page text in a draft table; no structured extraction, normalization, or source coverage | Reconcile against current code; open for closure |
| SR-191 | Personalized product recommendations | Connectors and domain research | Reasoning with scoped goals/memory context; no product catalog, ranking, or purchase history | Reconcile against current code; open for closure |
| SR-198 | Refund and return assistance | Connectors and domain research | Guidance/letter draft and public policy-page fetch; no merchant account action, return label, or status tracking | Reconcile against current code; open for closure |
| SR-206 | Personal and household responsibility management | Agent intelligence and orchestration | No household members/shared responsibilities, chores, or household data model; generic goals/plans/schedules only | Reviewed AI-generated team task graphs, persistent dependencies, bounded parallel claims and synthesis; live/native and autonomous coordination open |
| SR-214 | Job opportunity research and application preparation | Job Buddy | No live job discovery, resume/profile persistence, ATS/browser submission; in-memory core + starter only (docs/JOB_BUDDY_PARITY.md:58) | Workable adapter integrated with existing resume, search, cache, saved jobs and reviewed local drafts; real ATS automation remains open |
| SR-229 | Custom database and enterprise application integrations | Connectors and domain research | Trusted loopback MCP only: no custom DB/enterprise app adapters, hosted connectors, MCP auth/transports/pagination, credential passing | Reconcile against current code; open for closure |
| SR-230 | Secure credentials vault | Security, access and deployment | ChatGPT OAuth tokens only, protected plaintext — not encrypted/OS-keyring general credentials vault (docs/Development Checkpoint.md:31) | Reconcile against current code; open for closure |
| SR-232 | Secure Credentials Store | Security, access and deployment | Same single-provider plaintext store; no general Secure Credentials Store UI/API, encryption, or website credentials | Reconcile against current code; open for closure |
| SR-233 | Authentication flows that protect supported passwords from direct model access | Security, access and deployment | Only ChatGPT sign-in protected; no general website password sign-in flow. Live refresh/revocation unverified | Reconcile against current code; open for closure |
| SR-235 | Configurable action approval boundaries | Security, access and deployment | Boundaries are hard-coded, not user-configurable approval settings/policies | Reconcile against current code; open for closure |
| SR-239 | Restricting and revoking connected application access | Security, access and deployment | No connected third-party apps exist to restrict/revoke; no per-app scopes. Remote revocation live-unverified | Reconcile against current code; open for closure |
| SR-240 | Revoking authorized local computer access | Computer and local files | No standing local-computer grant/device pairing to revoke; actual desktop launch not independently tested (docs/Authorized Tools and Scheduling.md:11) | Reconcile against current code; open for closure |
| SR-241 | Pausing or stopping agent activity | Security, access and deployment | No global pause/stop-all agent activity switch; running external outcome may stay unknown | Reconcile against current code; open for closure |
| SR-242 | Agent deletion and applicable stored-context controls | Security, access and deployment | No agent/bot deletion or full stored-context purge; archive is not deletion; logical forget cannot recall transcripts/provider data | Reconcile against current code; open for closure |
| SR-247 | Team-agent access and group permissions | Security, access and deployment | Agent-level only: no teams, groups, group permissions, multi-user access | Reconcile against current code; open for closure |
| SR-248 | Shared team knowledge | Security, access and deployment | No shared team knowledge base/team directory; explicit per-agent grants only, no global sharing | Reconcile against current code; open for closure |
| SR-249 | Enterprise activity and audit logs | Security, access and deployment | Local single-user activity/audit only; no enterprise audit log export, retention, admin visibility | Reconcile against current code; open for closure |
| SR-251 | Private inference configurations and inference hooks | Security, access and deployment | No private-inference enterprise config or inference hooks/interceptors | Reconcile against current code; open for closure |
| SR-252 | Workspace administration and usage management | Security, access and deployment | No workspace/org administration, seats, quotas or usage management; single local workspace | Reconcile against current code; open for closure |

## Wave 1

Lead: integrate Workable branch 0e72f9b (cherry-pick dd45443), wire schedule preview/edit into Activity and existing Store. Codex: schedule contract on feat/schedule-edit-contract (SR-061–064, SR-069 and SR-088 adjacent). Dot: [[assignments/Dot-01]] safe local Library rename. Muse: [[assignments/Muse-01]] bounded table/CSV artifact primitive. Dot and Muse assignments prepared, not directly dispatched; owner sends them. Neither contributor independently certifies code they authored. No push or merge to main.

Wave 1 implementation evidence: Workable integration dd45443; Codex schedule backend 29a7d68; lead Store/Activity integration and relative-delay dry run. Combined all-target offline check passed and 13/13 focused schedule/Workable tests passed (155 not selected). No fresh native UI, live Workable, full regression suite or independent acceptance. No source requirement is marked fully closed on this evidence.

## Small-task batch 02

See [[assignments/Dot-Batch-02]] and [[assignments/Muse-Batch-02]] for twenty independently scoped new modules at fc4bc79. No requirement is closed by assignment alone. MUSE-01 local editor integration passed focused checks; full native verification remains open.

## Coordinator-next implementation

See [[Reviewed Team Assistance]] and [[Live Fixture Viewer and Native Tables]]. All eight owner priorities advanced, with 45 focused Rust tests, 9 Node tests and actual synthetic Playwright transport smoke. No full closure or independent acceptance.
