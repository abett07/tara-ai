# Development process

1. Read AGENTS.md, [[Master Spec]], relevant requirements, [[Napkin]], and current Git status.
2. Define one small testable slice, assumptions and acceptance evidence. Avoid speculative abstractions or unrelated edits.
3. Create or use the relevant Git branch/worktree; do not modify the stable QA worktree for platform changes.
4. Add failing tests for bug fixes or invariant tests for new functionality, then implement the smallest correct change.
5. Run formatting, compile, targeted tests, full suite, Clippy, Rune Inspector/Runtime and visual renders as relevant. Use coverage and sampled mutation testing to identify weak tests, not as proof of correctness. For critical state machines, enumerate invalid transitions and test approval/receipt boundaries.
6. Review the diff, update requirement status/evidence, record reusable lessons in [[Napkin]] and append progress to [[Progress]]. Commit code and docs together; report untested boundaries, failures and blockers.
7. Do not auto-push or merge; use explicit review and protect user data. No raw resumes, keys, private captures, DB files, or runtime artifacts in Git.

The vault lives in the project docs folder. Updating these Markdown files updates Obsidian directly after the folder is opened as a vault. A separate progress service is unnecessary.

## Temporary owner-directed build phase

2026-12-12: prioritize feature implementation with Codex; defer full review, broad regression/visual QA and independent Dot/Muse acceptance to stabilization. Continue compilation, focused invariants, commits and evidence. No release PASS, no weakened runtime approval or isolation. See [[Build Phase and Research Tools]].

## Four-contributor build phase

Owner updated build-first sequencing: Dot and Muse may now implement narrow isolated modules, in addition to Codex and lead engineering. Explicit file ownership and small assignments; no shared-worktree edits. Lead integrates, checks compilation and focused invariants. Later independent reviewers must not certify their own authored code. See [[Historical Partial Closure]].

Owner follow-up: send Dot and Muse batches of ten simple, independently bounded tasks, sequentially within separate worktrees. One summary per batch; report and skip blockers, no full build or broad review. Lead retains integration and runtime ownership.

## OWN build-first integration directive — 2026-12-12 (STATE rev12)

OWN authorizes integrating the candidate chain into an isolated integration branch and completing all features, source requirements and master spec before the broad independent testing/code-review stabilization phase. Keep per-slice compile, focused positive/negative invariant tests, evidence, regression checks as applicable and commit hygiene. The requested full integration regression is an explicit checkpoint, not final release acceptance. Default-deny external capability boundaries, separate approval requirements, real-data/provider restrictions and production review gate remain mandatory. Integration does not authorize installation, merge into deployed branch or live external execution.
