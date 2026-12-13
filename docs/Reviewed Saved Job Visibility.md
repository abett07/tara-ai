# Reviewed saved job visibility — queue #48

Library unsave/restore now selects an exact saved source observation and expected visibility revision for the active agent and nonarchived chat. A separate one-use five-minute nonce-bound confirmation rechecks the source and visibility inside the write transaction. No initial change from the review button. A new review, library refresh, relevant navigation or filter change discards the pending review. Wrong nonce, expired review, changed observation, foreign scope and old visibility revisions fail closed. Malformed visibility ownership is not interpreted as an unsaved default.

Only the local visibility row changes; source evidence and pinned application drafts remain. Both transitions advance the revision, so stale reviews cannot resurrect prior decisions. Matching pending shortlist selection is removed on successful change; no source re-fetch, employer contact or application action. The existing first-time save of approved source results is unchanged. No schema migration.

Synthetic exact source, scope, expiry, stale/replay, wrong token, navigation, unchanged pinned draft and reopen checks. Independent native/security acceptance pending; no live permissions or deployment.

Initial compile check found a listing-card reference mismatch; corrected before focused/full regression.
