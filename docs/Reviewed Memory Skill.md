# Reviewed memory-to-skill and SkillLens integration

Base 3c1153c; isolated feat/reviewed-memory-skill worktree on SSD.
No production install, real workspace migration, provider request or new dependency.

## Contract

- Native Memories: explicit agent-owned accepted memory, owner-authored general
  instruction text, exact five-minute review, source revision and pause fence.
  Personal, pending, forgotten and suppressed memory sources cannot convert.
  Save local candidate only; name lineage and duplicate checks.
- Durable memory_skill_sources and memory_skill_runs bind exact source revision,
  content/skill/payload digests and (for reuse) preferred-selection event.
  Source edits, forgetting and related source suppression block future
  evaluation, promotion and reuse. Existing candidate/history retained; this
  is not physical erasure or recall of text previously sent to a provider.
- Derived SkillLens pairs use matching isolated Reason contexts without Soul,
  private memory or personal context, differing by the reviewed skill.
  Both arms require separate approval. Manual promotion cannot bypass the
  existing controlled live-execution and explicit scoring gate.
- Preferred derived skill reuse creates a separately reviewed Reason proposal,
  not an unbound chat draft. Approval, dispatch, worker heartbeat and completion
  recheck the source/selection. Lost authority fences late completion as
  unknown, not proof a provider was cancelled. Recursive extraction and
  supported team-AI reuse of derived run results restricted.
- Existing ordinary skill and memory contracts retained. General instruction
  text is user-authored, not automatically redacted; the review warns against
  private facts. No claim that manual copying or already dispatched data can
  be recalled. Client execution observation is not independently attested
  provider model identity or measured token usage.

## Verification

SSD evidence/lead-memory-skill: final-check.log, full-lib.log (623/623,
6 opt-in skipped), node-tests.log (24/24), build.log, focused.log (15/15).
Four new synthetic tests: exact source review and ownership/pause fencing;
isolated pairs and stale cancellation; manual promotion rejection, fixture
controlled activation/reuse and lost authority; native conversion and
related-source suppression. Positive activation uses synthetic fixture
observations, NOT a live provider evaluation.
Initial full run found a legacy migration test missing the new component
tables; corrected fixture, reran full suite. Initial native QA query used
mixed-case topic despite existing normalization; corrected. Screenshot path
was rejected by Rune's output boundary; reran from SSD evidence directory
without weakening the boundary. Actual native inspector conversion passed,
with no proposals or preferred selection created; two PNGs and semantic
tree in native-capture/, native-capture.log. Debug UI timing warnings remain;
independent visual/performance review pending.

No deployment or merge. Next: Muse independent review; three reviewed
benchmark cases/rubrics and owner approval before any real provider calls.
Release HOLD.
