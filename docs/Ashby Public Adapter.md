# Ashby public job-board adapter

Backend branch feat/backend-ashby-public, based on 84b48b4. Ownership is src/records.rs,
src/search.rs and this note. Lead owns app help/UI and Store integration. No schema
migration or provider change is required. This is a public board adapter through the
existing tool/run pipeline, not a new Jobs application.

## Implemented contract

An explicit /jobs ashby BOARD command resolves only to
https://api.ashbyhq.com/posting-api/job-board/BOARD. Board tokens use the existing bounded
ASCII token contract. Canonical round-trip URL matching rejects extra query parameters,
credentials, custom ports and lookalike hosts. No compensation query is requested.
The existing FetchWebsite operation still needs the owner's exact approval and its
DNS-pinned public HTTPS transport disables proxies and redirects.

Response parsing accepts apiVersion "1", at most 200 jobs, and at most 256 KiB. Only
isListed true records enter discovery; direct-link-only records are skipped. Missing
or malformed listing visibility fails closed. IDs derive from the supplied canonical
jobs.ashbyhq.com/BOARD/ID link, never an invented posting. URLs outside that board,
application paths, malformed IDs and duplicates are refused. Missing location remains
unknown. Record fields and observation/body digests use the existing source-record
contract, explicit owner save, completed-run approval receipt and completion ordering.
Duplicate save remains refused. Search hits on the Ashby host can produce an inert
board handoff requiring separate retrieval review.

The six-hour search cache and its exact pinned effective-query contract are unchanged.
The external search bridge still needs its owner's separately reviewed site-filter update
before claiming broad Ashby search coverage. No live board retrieval, automated application,
resume disclosure, login or CAPTCHA interaction was performed.

## Evidence

Three focused Ashby tests pass: canonical/bounded parsing, discovery handoff, and actual
native command -> awaiting approval -> exact claim -> synthetic completed receipt ->
owner-scoped deduplicated save. Other-agent save is rejected. The payloads are explicitly
synthetic. Evidence:
 /run/media/gypsy/frr/tara-build/evidence/backend-20261212/ashby-tests.log.

Lead integration should add Ashby to the existing /jobs help and review these two source
files against concurrent changes. Preserve the existing approval, ownership and cache
checks. See [[Upstream Job Extraction Assessment]] for current source and license review.

The public interface and listing-visibility meaning were checked against Ashby's
official documentation on 2026-12-12. [Ashby Job Postings API](https://developers.ashbyhq.com/docs/public-job-posting-api)
