# tara_booking - T.A.R.A. SR-211 booking assistant (ASSUMED SCOPE)

> **ASSUMPTION - please read first.** The exact text of requirement SR-211 was NOT available to the author (the
> T.A.R.A. repo is private/unreadable and no mailbox message defined it). The only thing known is Muse's wording
> "211 booking" and our ranking note "money, irreversible; keep approval-gated, last". This package therefore
> implements an ASSUMED scope: a **provider-neutral booking assistant for appointments, reservations and travel**
> (search availability, hold, book, modify, cancel, list my bookings). Muse: please map this to the real SR-211 text
> and say what to change. No other requirement ID is claimed.

## What it is

Stdlib-only Python (>=3.9). **Off by default.** Nothing here makes a network call: adapters are injectable and the
shipped ones are local or stubs.

Adapters (BookingProvider interface, provider.py):
- **LocalRequestsProvider** (local.py): offers come from a slot list you configure, minus busy times read from a local
  iCal file (ics.py keeps only busy INTERVALS, never titles/attendees). "Booking" = a REQUEST row in local SQLite
  (status "requested"). Nothing is sent: export_request_text() renders text for the USER to send.
- **ExternalApiStub** (stubs.py): hotel/restaurant/flight placeholders. No keys, no transport; every method raises
  FeatureDisabled("nothing was called"). A real adapter later plugs in here with an injectable transport + token
  provider (env var or chmod-600 file), like the sibling packages.
- **PaymentComponent** (provider.py): interface to a SEPARATE checkout/payment component. This package never sees,
  stores or logs card data. It passes an opaque payment_method_ref (pm_...) and gets an opaque auth_ref back.

## Flow (every money/irreversible step is a draft first)

    search_availability  (read-only, untrusted-wrapped, flags caps + calendar conflicts)
      -> draft_hold | draft_booking | draft_modify | draft_cancel   (LOCAL drafts, nothing happens)
           the draft shows: exact item, time, location, price breakdown (base/taxes/fees), TOTAL, payment mode,
           cancellation policy, what counts against the caps, warnings (calendar clash, odd cancel quote)
      -> the USER sees that exact draft; the approval UI grants a token
      -> apply_draft(draft_id, approval)
           1. enabled + writes_enabled (literal True) + allow-lists + caps re-checked
           2. approver(draft_id, approval, preview) must return the literal True
           3. ledger.reserve(idempotency_key): atomically claims the key + reserves spend against the daily cap
           4. RE-QUOTE (read-only): any change in price, taxes, fees, times or cancellation policy -> PriceChanged,
              nothing is booked, the draft is dead, spend released. Make a NEW draft and approve it again.
           5. online payment: PaymentComponent.authorize() (declined -> stop; unclear -> "unknown", nothing booked)
           6. provider call with the idempotency key; success reply validated; ledger + booking row written
      -> calendar_draft(booking): a LOCAL calendar-event draft (no guests, send_updates none). Creating the event is
         another component's approval-gated job.

## Safety model

- Off by default; writes need a second switch (writes_enabled); provider + category allow-lists (empty = nothing).
- Caps: per_booking_cap_minor and daily_cap_minor default to 0 = no paid booking allowed until you set them. One
  currency only (no FX). Spend counts every operation that is sending, unknown or done; only a definite failure
  releases it. Counted at draft time, again at apply (atomically, in SQLite BEGIN IMMEDIATE).
- Approval: literal True only (truthy strings/1/lists refused; a raising approver = denied). Reference ApprovalGate:
  600 s expiry, single use, bound to the draft id AND the SHA-256 of the WHOLE payload (price, policy, idempotency
  key included), so any price change makes an old approval useless; a mismatching attempt does not consume it.
- Idempotency: each draft carries a key (random, or caller-supplied). The ledger refuses a second use of a key for
  different content, replays a finished one (no second provider call, no second payment) and blocks a
  sending/unknown one. Retry = re-apply the SAME draft.
- Uncertain outcomes (timeouts, 5xx, transport errors, unexpected exceptions, malformed success replies, unclear
  payment status, local write failure after success) become state "unknown": NEVER auto-retried, payment NOT voided,
  spend stays reserved, new drafts for the same offer/booking are refused. reconcile() does a READ-ONLY provider
  lookup by idempotency key and only resolves on an authoritative answer. It works after a restart because the ledger
  stores the draft payload. Definite failures (provider says no, 429) void the payment auth and release spend; a 429
  on a write is NOT retried either (retry_after is returned).
- Reads (search/quote/lookup) honour Retry-After (capped at max_retry_after) and back off on 429/5xx/transport errors.
- No card data, ever: payment_method_ref must look like pm_xxxx; notes are Luhn-checked and refused if they hold a card
  number (the error never echoes it); provider text has card-like numbers masked; redact() masks tokens, e-mails and
  card numbers in logs/errors.
- Untrusted-content wrapping + invisible-character stripping + length caps on everything a provider returns.
  Offers must carry a cancellation policy, an explicit UTC offset and prices as integer minor units, or they are
  dropped (total must equal base + taxes + fees).
- Privacy: no telemetry, no analytics, no cloud processing. The ledger is a local SQLite file created chmod 600.

## Wiring into T.A.R.A.

    from tara_booking import (BookingConfig, BookingTools, LocalRequestsProvider, FreeBusy, ApprovalGate,
                              build_tool_registry, call_tool)
    fb = FreeBusy.from_file("/path/to/calendar.ics")            # optional, local
    prov = LocalRequestsProvider(slots=[...], freebusy=fb, path="/path/requests.db")
    cfg = BookingConfig(enabled=True, writes_enabled=False,      # flip writes_enabled only when the approval UI exists
                        approver=my_ui_approver,                 # callable(draft_id, approval, preview) -> True
                        allowed_providers=["local_requests"], allowed_categories=["appointment"],
                        currency="USD", per_booking_cap_minor=0, daily_cap_minor=0, ledger_path="/path/ledger.db")
    tools = BookingTools(cfg, {"local_requests": prov}, payment=None, freebusy=fb)
    registry = build_tool_registry(tools)                        # booking_search, booking_draft_book, ... (MCP-style specs)
    call_tool(registry, "booking_search", {...})

my_ui_approver must be a HUMAN-facing step: show preview["summary"] (item, time, price, total, cancellation policy)
and only then return True / grant a token. The model must never be able to call grant().
G2 (routines) must NOT call apply_draft unattended. G1 (workspace) applies the calendar draft with its own approval.

## Tools

booking_info, booking_search, booking_list, booking_get, booking_spend_status, booking_calendar_draft (read-only);
booking_draft_hold, booking_draft_book, booking_draft_modify, booking_draft_cancel, booking_show_draft,
booking_discard_draft, booking_apply_draft, booking_reconcile (writes registry only with include_writes=True).

## Tests

    python3 -W error -m unittest discover -s tests -t .      # 169 mocked tests, no network, no real service

## Open issues / not verified

- The real SR-211 text; which providers/categories T.A.R.A. should really target; whether holds are wanted.
- No real external adapter: stub adapters only. Real booking-API payload shapes, auth, rate limits, cancellation
  semantics are UNVERIFIED (nothing was called).
- Money is integer minor units with 2-decimal formatting (JPY-style 0-decimal currencies would display wrong).
  Single currency, no FX. Day boundary = fixed UTC offset (no DST handling).
- Refunds: the provider/payment component performs them; this package only shows the quote and never moves money.
  Cancel fees count toward the caps, refunds do not reduce spent_today (conservative).
- The payment component interface is a proposal; it is not built here. Voiding an auth after a definite provider
  failure is best effort (a failed void is recorded in the ledger detail for manual follow-up).
- ApprovalGate tokens and drafts are in memory (lost on restart); the ledger persists. A human approval UI is not built.
- ICS: recurring events are NOT expanded (warning only); floating times are read as UTC; no CalDAV network client.
- Provider text card masking is Luhn-based: a long provider reference that happens to pass Luhn is masked too.
- Reconcile can only resolve what the provider's lookup() can answer; providers without an idempotency lookup stay
  "unknown" until a human checks. Single-process locking only (RLock + SQLite transactions); no multi-process test.
- The calendar draft is a plain dict; mapping it onto tara_workspace's calendar draft is not done.
