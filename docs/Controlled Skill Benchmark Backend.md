# Controlled skill benchmark backend

Owned files are src/skill_benchmark.rs and tests/skill_benchmark.rs, independent of
the lead's skill registry, promotion UI and application storage. Base is 84b48b4.
This is a validated evidence-comparison library. It does not execute inference, score
outputs, update procedures, promote a skill or persist application records.

## Bounded evidence model

A benchmark freezes 1–50 cases, each with unique stable label, exact input bytes and
a provenance reference. Inputs are <=32 KiB each and <=1 MiB in total. Length-prefixed
domain-separated SHA256 hashes produce deterministic case IDs and input digests.
The manifest hash is stable under case reordering and binds the skill ID/revision/body
digest, reviewed provider/model/parameters configuration digest and rubric digest.
Baseline and assisted arms must refer to the identical input/configuration. Only the
assisted arm may bind the exact reviewed skill revision.

Runs are explicit positive IDs with executor identity and case/input/configuration
binding. IDs cannot be reused across cases or arms. Reattaching an identical run is
idempotent; a conflicting arm requires a new benchmark. Pending outcomes can transition
once to missing, failed, unknown or completed. Unknown cannot become success or be
replayed. Completed outcomes need an output digest and an evidence reference. The backend
does not read arbitrary evidence paths or include secrets, private files or profile data.

Reviews bind the exact run output digest and rubric. Reviewer identity must differ from
both paired executors. The host must authenticate that identity and resolve completed-run
evidence from its authoritative run store. Merely supplying these structs is not proof of
independence or authorization. Scores are reviewer-supplied integer basis points 0..10000;
no model-generated scores or implicit zero values are added. Accepted reviews are immutable.

## Deterministic comparison

The summary separately counts missing outcome pairs and complete-but-unreviewed pairs.
Only two independently reviewed complete outputs contribute wins, ties, losses and
the exact integer sum of score differences. Divide by paired for the mean in basis
points; paired=0 means no mean. Exact output-digest equality is descriptive, not a score.
Ordering uses sorted stable case IDs. A later paired author matching an earlier reviewer
invalidates that pair's review contribution. Serialize evidence records through serde;
construct the Benchmark through its validating constructor and mutation methods.

## Integration and focused acceptance

Lead may add the module declaration and adapt separately approved baseline/skill run IDs
into these records. Each arm still follows the normal exact individual approval and
official subscription-backed provider path. It must use the same case and reviewed model
settings, retain missing outcomes, and resolve source/result references before attachment.
Run orchestration, durable manifest storage, authenticated reviewer resolution and UI
remain lead integration work. This helper never grants those authorities.

Three focused tests pass for stable manifests, mismatched provenance, duplicate run/arm
refusal, missing/unknown outcomes, immutable terminal outcomes/reviews, independent-score
gating, rubric/output binding and deterministic paired summaries. All numerical examples
are synthetic test assertions, not real evaluation results. Evidence:
 /run/media/gypsy/frr/tara-build/evidence/backend-20261212/benchmark-tests.log.
Independent acceptance and actual skill effectiveness remain unverified.
