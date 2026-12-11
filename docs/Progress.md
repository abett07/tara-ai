# Progress — 2026-12-11

## Verified checkpoints before documentation update
| Workstream | Evidence | Status |
|---|---|---|
| Stable native frontend | QA branch 40b0c64; 26 Nextest tests passed, 11 live Inspector transitions, earlier 174 renders | Working local baseline, not exhaustive parity |
| Coverage | 86.73% lines, 76.95% functions, 85.78% regions | Measured on QA baseline |
| Mutation testing | 3 detected / 5 selected | Two survivors; see [[Napkin]] |
| Agent catalog | a3c1f31; pinned metadata catalog, 268 templates / 18 divisions | Validated data; picker/import UI and execution open |
| Job Buddy | dcbd02c; 5 standalone Rust lifecycle tests | In-memory core only; no live jobs, resume import, durable worker, or submissions |
| Desktop QA | Dogtail packages and WayDriver checkout downloaded | Accessibility/compositor verification open |

## Next acceptance slice
Native agent catalog picker and import, with read-only review and no granted capabilities; then Job Buddy native workspace and local persistence. Preserve full source feature scope and route all external actions through shared permissions. Strengthen the two missed mutation tests before a release.

## Documentation
Created Git-backed Obsidian vault in docs; source requirements reproduced with 262 IDs, plus existing parity matrix. The two old registered vault directories were absent; no existing notes were overwritten. Update this note with each verified milestone, including exact commit and test results.

## Documentation and verification checkpoint
- Obsidian vault notes, 262-ID source register, master spec, process and curated Napkin are created and linked.
- Karpathy, Napkin and 100x reference checkouts pinned; useful practices adapted in AGENTS.md. No external hooks installed.
- Job Buddy core: 6/6 isolated Rust tests pass, including a new matrix checking seven operations against ten reachable status fixtures (70 cases). Full platform-suite rerun is not established by this targeted test.
- Exact Pigtail source is unresolved. Obsidian folder exists and is ready to open as a vault; the previous registrations referenced missing folders.
