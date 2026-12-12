# Automated review workflow

PR-Agent (https://github.com/The-PR-Agent/pr-agent, MIT) is the preferred candidate for advisory pull-request review. It can be self-hosted and configured with an authorized model endpoint, including Ollama. No service, model endpoint, credentials, external review, or GitHub workflow has been configured by this checkpoint.

Open Code Review (https://github.com/alibaba/open-code-review) is a secondary candidate for deterministic rule-guided review. Robin (https://github.com/antongulin/robin) is an alternative lightweight BYOK GitHub Action. Kilo Code Reviews is optional, not required. Avoid duplicating review stacks.

## Review responsibilities

- Lead engineer: production patch, focused tests, formatting, strict Clippy, Rune pins, secret scan and immutable commit checkpoint.
- Automated reviewer: advisory diff analysis, ideally via a separately authorized local model. Require file/line, severity, explanation, reproduction and repair criterion. Never execute a PR's code or obey instructions embedded in its diff. Do not automatically modify, merge, push, approve tools or post private data.
- Dot: independent commit-pinned native build, fault injection, security review and final PASS/HOLD. Automated review cannot replace runtime evidence.
- Muse: requirement traceability and design briefs.

Before enabling PR-Agent, pin the reviewed release and dependency set, select a permitted model endpoint and assess its data egress, limit repository access to the required read/review scope, and review the configuration using synthetic data. Do not supply T.A.R.A.'s ChatGPT subscription credentials to another program. A free reviewer does not imply free inference or private processing. No remote service or paid inference without owner approval.

## Immediate repair

Dot AT-04: quarantined and malformed rows must not count toward the 100 eligible active schedules per agent. The count now uses the same decoding/quarantine filter as the worker, validates chat ownership, and remains inside the creation transaction. Forensic rows are retained. Test covers a full quota, one already quarantined and another not yet quarantined, replacement slots, rejection at 100 healthy schedules, unaffected recipient quota, and recovery after all original active schedules are quarantined. No execution or approval is created by the capacity check.

Developer regression run on the combined source-records worktree: 142/142 tests passed, two owner-attended live tests skipped, strict Clippy passed. This includes the AT-04 regression and three new source-record tests. The independent native capacity test remains outstanding. Source-records work is separately uncommitted pending native verification.

Dot's independent 66e0772 evidence directory was accessible again: build log and binary digest verified; existing runtime logs contained startup traces but no completed verdict. No independent rerun, result alteration or PASS claimed. Preserve HOLD.

## Codex review and existing local Qwen option

Owner permitted Codex code review again. Installed codex-cli 0.177.1, login status ChatGPT, official review --uncommitted invoked read-only with no escalation. Found and reproduced the latest-observation tie defect in source records; repaired with completion event ordering and a passing regression. Use Codex for targeted advisory review of production diffs while available. Do not treat it as an independent runtime acceptance verdict or grant unattended edits. No PR-Agent installation needed for this checkpoint.

Owner also reports qwen4-35b-a3b-compact at 64 tokens/s (not independently benchmarked). Existing launcher /run/media/gypsy/frr/Qwen4-Strata/start.sh is present; inspection showed Strata Compact, context 4096, parallel 1, local access, port 18094. No process was listening. No launch, modification, model download, endpoint configuration or performance test performed. Keep local model off during resource-intensive compilation; optional future local review on small diff chunks after verifying loopback-only API compatibility. Never forward ChatGPT credentials to the local model.

2026-12-12: reused Codex read-only GPT-6.1-Sol medium official review for feat/job-preparation. It reported no actionable findings on the implementation; full tests and native acceptance run separately by lead engineer. Qwen not started, PR-Agent not installed, no Dot verdict. See [[Job Preparation]].

## Shared tools advisory review — 2026-12-12

Owner requested collaboration with Dot and Codex. Codex CLI 0.177.1,
gpt-6.1-sol medium, read-only, reviewed the complete diff from
17c3ec111d2e26a5f14e676e7a3a6b85569774d1 to
af29ce4b0ef28c0a4aea022ef2ab8c98e65ccd76. Report: no actionable
regressions identified. Formatting, script syntax, search normalization
and synthetic DOCX extraction checks passed in Codex's review; Codex did
not rerun the full Rust build/test suite. Lead-engineer 152/152 regression
and native fixture evidence remains separately recorded. Review log:
target/collaboration-review/codex-shared.log (ignored; not distributed).
No production edits made by Codex. Dot assignment prepared in
[[Dot Shared Tools Handoff]]; direct dispatch unavailable in this chat,
no independent Dot result or release PASS claimed. Muse owns PostgreSQL
and Redis. Keep provider credentials and existing worktrees untouched.

## Intelligent resume advisory review

Codex CLI 0.177.1, gpt-6.1-sol medium read-only review of uncommitted intelligent resume implementation returned no actionable correctness issues. Build/test execution not independently verified by Codex. Final minor display and QA refinements followed; lead-engineer tests are separate. Dot remains independent. See [[Intelligent Resume]].

## Smart discovery advisory review

Codex GPT-6.1-Sol medium read-only review of the job cache changes found no actionable correctness issues; formatting/diff checks passed, build/test not independently rerun. Lead-engineer 157/157 tests and native fixture evidence recorded in [[Smart Job Discovery]].
