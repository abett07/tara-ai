# Saved job controls

Base 752ee99. Adds reversible unsave/restore on existing Library records.
A separate bounded-by-record-count visibility table binds stable record ID,
agent owner, hidden flag and monotonically increasing revision. Existing
source observation history and pinned drafts are retained; unsave is not
deletion or cancellation. Old records default to saved. New board
observations preserve visibility. Restore via Include unsaved listings;
stale record or visibility revision fails closed. New draft creation checks
visibility transactionally. Existing drafts remain visible and unchanged.
Location substring and title-skill overlap filters are local only; no
description-based fit score or inferred geographic eligibility. Full
description/location-aware matching remains open. JB12 and JB11 partial.
All-target offline check and one focused revision/ownership/history test
passed. No native visual QA or full suite in this build-only checkpoint;
independent release HOLD. See [[Build Phase and Research Tools]].
