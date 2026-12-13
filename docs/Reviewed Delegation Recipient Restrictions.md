# Reviewed delegation recipient restrictions — queue #37

Connectors adds a selected source-agent restriction for a distinct local recipient agent, across all recipient chats. Five-minute exact owner/chat/policy-revision review; both restrict and restore atomically invalidate matching unclaimed delegation proposals and queued approvals, and disable affected automatic team-batch progression. The same policy checks raw proposal and canonical stored recipient identities before proposal, preflight, approval and claim. Foreground and supervised batch progression also precheck ready recipients. Restoration never restores revoked approvals or automatically restarts a held batch.

This is an additive eligibility fence, not authorization. The recipient still requires its own independently reviewed Reason proposal. Previously transferred task text and already-created recipient runs remain separate and are not recalled; group discussions and other context-sharing contracts unchanged. No recipient permission or remote action granted. At most 64 historical recipient restrictions per source agent.

Synthetic scope, stale revision, matching cancellation/revocation and independent approval/claim denial. Existing team regression included. Additive table migration; matched worker/app required. No live permissions or deployment; independent native/security acceptance pending.

Initial compile check found a Connection/Transaction ownership-helper signature mismatch; corrected before regression. Existing team batch tests pass; dedicated restricted-batch automation integration test remains outstanding.
