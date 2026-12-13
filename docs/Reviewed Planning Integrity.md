# Reviewed Planning Integrity

The content and prospect plan review panels issue fresh confirmation tokens for each exact local review. A stale confirmation cannot consume a replacement review; a valid confirmation consumes its own token before checking owner, chat, expiry, source revisions, title and input. Dismissal clears the token. Confirmation is a local UI fence, not a persistent external idempotency credential.

The backend independently recomputes the review and writes the table and receipt inside a savepoint. If receipt insertion fails, both the table and its revision history are rolled back, including when the calling transaction commits. These are inert local artifacts; no scheduling, publication, assignment, contact or send authority. Independent acceptance remains pending.
