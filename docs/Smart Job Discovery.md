# Smart job discovery — scoped six-hour cache

Base 45547ae (ST-01/ST-02 developer repairs), branch feat/smart-job-discovery.
JB10 gains durable local cache evidence; no full parity closure.

Use /jobs search QUERY to prepare a reviewed exact-query request. After
approval, reuse a matching completed same-agent search for strictly less
than six hours, or use the reviewed live SearXNG transport if no eligible
entry exists. /jobs refresh QUERY always requests live search. Both policies
are part of the immutable approval payload; the native cache field is
stripped only after validating the exact pinned search definition, and is
not sent to SearXNG or the MCP bridge. Old unmarked runs retain their original
uncached behavior. Scout/general web searches remain live.

SQLite job_search_cache contains only bounded origin pointers and integrity
digests, not additional query/body copies: maximum 128 entries per agent,
512 workspace-wide. Entries are scoped by bot and exact canonical request
including tool definition. Original completed approved run, owner,
receipt, result digest, mode/query, expected effective query, bounded
deduplicated ATS URLs and zero unresponsive engines are checked. Freshness
uses the local remote-completion timestamp; reuse never extends it.
Cache results preserve original retrieval time and carry a local origin
and age-at-reuse marker. Remote results cannot supply this marker.
Approval denial/revocation and persistent-workspace rules still apply.
Freshness does not mean a vacancy is still open. Failed/partial refreshes
do not advance cache time; a still-fresh last successful entry may be
reused later. Expired entries cannot be used; bounded cache cleanup does
not delete run history. No provider, candidate profile or memory sent.

Existing Greenhouse/Lever source ingestion remains separate reviewed work.
Workable/Wellfound currently have discovery hits only, not direct board
adapters. Full description/location fit and unsave/filtering are next
milestones. No browser or PostgreSQL/Redis changes.

Verification: 157/157 offline Rust tests passed (2 live skipped), including
exact six-hour boundary, same-agent restart reuse, denial, cross-agent
isolation, partial results, forced refresh, altered prior result and
forged local provenance. Separate native QA script exercises approved
search reuse across restart and verifies no upstream call on a cache hit.
See target/job-cache-tests.log, job-cache-clippy.log, job-cache-native.log.
Independent acceptance remains HOLD. See [[Shared Tools Acceptance Repairs]].

Native isolated build SHA-256:
07101fc78557e50439f6856fff3d7f991dbf32fa5c7eb28564f113634d6e91db.
Actual native shared-tools QA passed denied search, separate board handoff,
Scout, real isolated Playwright fixture, restart, approved cache hit with
zero upstream requests and explicit refresh with one request. No live
public search or ATS action in this cache retest. Strict all-target Clippy
and formatting passed. Codex read-only advisory review found no actionable
correctness issues; it did not rerun compilation/tests. No new independent
Muse/Dot verdict. Evidence: target/job-cache-native.log,
target/job-cache-native-build.log, target/job-cache-codex.log.
