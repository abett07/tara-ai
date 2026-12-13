# Grounded Evidence Brief Review Integrity

Each exact local evidence brief review receives a fresh single-use confirmation token. Replacing or discarding the review clears its token; a stale confirmation cannot consume a newer review. Current owner, chat, source run, approved result, selected excerpts, mode, interpretation and expiry remain checked independently.

A savepoint covers the new structured document, revision snapshot, primary receipt and every additional source receipt. Failure at a later source receipt rolls back all partial writes, including if the surrounding transaction commits. Existing synthetic retrieval regression checks cover stale confirmation, duplicate confirmation and forced additional-receipt failure. No new retrieval, external verification, inference or action authority. Independent acceptance remains pending.
