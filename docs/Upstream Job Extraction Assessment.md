# Upstream job extraction assessment

Read-only upstream assessment on 2026-12-12. Public GitHub API metadata, pinned README,
license, package metadata and selected entry-point source files are retained on the
secondary SSD under tara-build/evidence/backend-20261212/upstream. Nothing was installed
or executed. Pin references below identify exactly what was assessed.

## JobSpy

Commit c1be997b61d6acefec8328f5f56c968ceef7e28a, MIT.
Python jobspy.scrape_jobs returns a DataFrame and accepts site selection, search term,
location and result limits. The current source also exposes proxies and optional detail
fetching; a CLI and optional MCP are documented. Useful ideas are typed query/result fields
and separate per-source errors. T.A.R.A retains its own Rust contracts and approved public
fetcher. Adapter support does not grant site access. Rate-limit or blocked responses must
surface for review, with no proxy rotation or login import adopted. No code is vendored.
[Source and interface](https://github.com/speedyapply/JobSpy/tree/c1be997b61d6acefec8328f5f56c968ceef7e28a)
[License](https://github.com/speedyapply/JobSpy/blob/c1be997b61d6acefec8328f5f56c968ceef7e28a/LICENSE)

## ATS scrapers

Commit bddf5c0fa9505063e60914a4fe3d00d30f1f0184, MIT, Python >=3.11.5.
The package exports get_scraper_for_url, per-ATS fetchers, typed Job data and a separate
hosted dataset client. Useful scope is public official ATS field interpretation.
Its optional scraper dependencies include browser fingerprinting and a separate patched
browser download; these fall outside this assignment's security boundary. Hosted dataset
access would need separate provenance and redistribution review. The official Ashby API
was implemented independently in Rust; no hosted dataset or browser extension was enabled.
[Source](https://github.com/kalil0321/ats-scrapers/tree/bddf5c0fa9505063e60914a4fe3d00d30f1f0184)
[License](https://github.com/kalil0321/ats-scrapers/blob/bddf5c0fa9505063e60914a4fe3d00d30f1f0184/LICENSE)

## Scrapling

Commit d36a41dcd85902b546d896a5497804ee33f1ff8f, BSD-3-Clause.
The current interface separates parsing, HTTP Fetcher sessions, browser fetchers and spiders.
Its source advertises stealth and challenge-solving, which are excluded here. A future
explicit public-document parser could be evaluated separately with bounded untrusted input,
but no fetcher, browser, proxy, challenge solver or Python dependency was imported.
T.A.R.A's pinned native UI, default-deny execution and DNS-pinned fetch boundary remain
authoritative.
[Source](https://github.com/D4Vinci/Scrapling/tree/d36a41dcd85902b546d896a5497804ee33f1ff8f)
[License](https://github.com/D4Vinci/Scrapling/blob/d36a41dcd85902b546d896a5497804ee33f1ff8f/LICENSE)

## Agent-Reach

Commit 3bf3f00078d32d023b3ee150906e7cd006312e8a, MIT, Python >=3.10.
The CLI delegates to a channel runtime, with channel/action commands and URL-selected
reading. The English README distinguishes default and optional channels, some requiring
login, and describes managed private tools/settings. Useful design is explicit per-channel
capability reporting. Installing its tool/logins manager or importing its credentials
would create an unreviewed boundary, so no dependency or installer was adopted.
Public job reads and authenticated searches require separate source-specific review.
[Source](https://github.com/Panniantong/Agent-Reach/tree/3bf3f00078d32d023b3ee150906e7cd006312e8a)
[License](https://github.com/Panniantong/Agent-Reach/blob/3bf3f00078d32d023b3ee150906e7cd006312e8a/LICENSE)

## Access and adoption decision

Repository licenses govern repository code; they do not establish permission to collect
third-party account content or redistribute upstream datasets. Site-specific authorization,
terms, rate limits and robots restrictions still need verification for each new live
source. This assessment authorizes no new login, bypass, bulk crawl or submission.
Only Ashby's documented public endpoint is added to the existing reviewed board adapter.
Other projects remain assessed candidates with the boundaries above.
