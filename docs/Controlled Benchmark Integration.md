# Controlled benchmark runtime integration

Port of a2e26f9 with additive durable Store tables. Creating a benchmark
transactionally creates one baseline and one assisted ordinary Reason proposal
per case; every arm remains awaiting its own existing exact approval. They
execute through the existing pause-fenced worker/provider runtime. No new
provider, authorization or promotion path is introduced.

Each case has a stable content ID and exact source/input. The skill comes from
an exact existing immutable Procedure ID/revision/body hash, read-only. Assisted
payload contains that body and the identical case input. Context snapshots must
match across both arms; query-dependent retrieval that differs rejects the
whole creation transaction. The configuration digest binds all paired contexts.
Existing Reason execution invalidates approvals if provider/context changes.
Runs and outputs are resolved from the authoritative run store, never supplied
as completed evidence by callers. Missing, denied, cancelled, failed, unknown
and unreviewed outcomes remain distinct from zero scores.

Owner-only Store methods: create_benchmark, benchmark_summary, score_benchmark.
These are backend integration points for the lead's native review UI, not a
new application surface. The trusted owner boundary must authenticate reviewer
identity; scores require an explicit reviewer/evidence/rubric/output hash.
The executor identity is refused as a reviewer. No model creates scores.
The helper is independent of registry writes, selection and promotion tables.

Verification: four focused tests pass, including real Store/run queue separate
approvals, wrong owner rejection, explicit synthetic test scores and restart
persistence. Test scores are synthetic fixtures only, not skill evaluation
results. No inference request or promotion was performed. SSD evidence:
`evidence/integration-20261212/benchmark-tests.log`.

Lead overlaps: storage.rs additive migration/methods, lib.rs module registration,
runs.rs visibility of existing context serializer. New benchmark_store.rs and
skill_benchmark.rs own backend state. Native create/score UI remains lead-owned.
