"""Booking tools: read (search/list/get/spend), draft-first writes (hold/book/modify/cancel) and ONE
approval-gated apply. Safety lives here, not in adapters:
  off by default; writes_enabled switch; allow-lists; per-booking + daily spend caps; approval = literal True
  bound to the exact draft hash (price included); idempotency key per draft; price/policy re-confirmation
  right before the provider call; uncertain outcomes become "unknown" and are NEVER retried automatically;
  no card data accepted anywhere (opaque payment refs only); calendar output is a local draft."""
import json
import re
import secrets
import time
from datetime import datetime, timezone

from .calendar import calendar_event_draft
from .config import BookingConfig
from .drafts import Draft, DraftStore
from .errors import (ApprovalRequired, BadRequest, BookingError, CapExceeded, CardDataRejected, DraftStateError,
                     DuplicateBooking, FeatureDisabled, InvalidOffer, NotFound, OutcomeUnknown, PaymentDeclined,
                     PaymentRequired, PriceChanged, RateLimited, ServerError, TargetNotAllowed, TransportError,
                     Unsupported, WritesDisabled)
from .ledger import Ledger
from .model import (CAT_RE, ID_RE, CancellationPolicy, Offer, cancel_fingerprint, fmt_money, iso,
                    modify_fingerprint, parse_cancel_quote, parse_dt, parse_modify_quote)
from .sanitize import clean_text, contains_card_number, strip_invisible, wrap

_KEY_RE = re.compile(r"^[A-Za-z0-9_\-]{8,64}$")
_PM_RE = re.compile(r"^pm_[A-Za-z0-9]{4,40}$")
_BID_RE = re.compile(r"^bkg_[0-9a-f]{12}$")
_ACTIVE = ("confirmed", "requested")
_STATUSES = ("confirmed", "requested", "held", "cancelled", "unknown")
MAX_WINDOW_DAYS = 366


class BookingTools:
    def __init__(self, config, providers, ledger=None, drafts=None, payment=None, freebusy=None,
                 clock=time.time, sleep=time.sleep):
        self.cfg = config or BookingConfig()
        self.providers = dict(providers.items()) if isinstance(providers, dict) else {p.name: p for p in providers}
        self.clock, self._sleep = clock, sleep
        self.ledger = ledger or Ledger(self.cfg.ledger_path, clock, self.cfg.utc_offset_minutes)
        self.drafts = drafts or DraftStore(clock=clock, ttl=self.cfg.draft_ttl_seconds, max_drafts=self.cfg.max_open_drafts)
        self.payment, self.freebusy = payment, freebusy

    def close(self):
        self.ledger.close()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    # ------------------------------------------------------------------ guards
    def _enabled(self):
        if self.cfg.enabled is not True:
            raise FeatureDisabled("booking assistant is disabled (opt-in: enabled=True)")

    def _prov(self, name):
        if not isinstance(name, str) or name not in self.cfg.allowed_providers or name not in self.providers:
            raise TargetNotAllowed("provider is not allow-listed")
        return self.providers[name]

    def _category(self, cat):
        if not isinstance(cat, str) or not CAT_RE.match(cat):
            raise ValueError("invalid category")
        if cat not in self.cfg.allowed_categories:
            raise TargetNotAllowed("category is not allow-listed")
        return cat

    def _now(self):
        return datetime.fromtimestamp(self.clock(), timezone.utc)

    def _read(self, fn, *args):
        """Read-only provider call: honour Retry-After / back off on 429, 5xx and transport errors (bounded)."""
        attempt = 0
        while True:
            try:
                return fn(*args)
            except (RateLimited, ServerError, TransportError) as e:
                if attempt >= self.cfg.read_retries:
                    raise
                ra = e.retry_after
                delay = ra if isinstance(ra, (int, float)) and not isinstance(ra, bool) and ra >= 0 else 0.5 * (2 ** attempt)
                self._sleep(min(delay, self.cfg.max_retry_after))
                attempt += 1
            except BookingError:
                raise
            except Exception:
                raise TransportError("provider call failed") from None

    def _offer(self, provider, d):
        o = Offer.from_dict(provider, d, self.cfg.max_text_chars)
        if o.currency != self.cfg.currency:
            raise InvalidOffer("offer currency is not accepted (no FX): only %s" % self.cfg.currency)
        if o.category not in self.cfg.allowed_categories:
            raise TargetNotAllowed("category is not allow-listed")
        return o

    def _check_caps(self, spend):
        if spend <= 0:
            return
        c = self.cfg
        if spend > c.per_booking_cap_minor:
            raise CapExceeded("amount exceeds the per-booking cap", details={
                "amount_minor": spend, "per_booking_cap_minor": c.per_booking_cap_minor})
        if spend > c.daily_cap_minor or self.ledger.spent_today() + spend > c.daily_cap_minor:
            raise CapExceeded("amount would exceed the daily cap", details={
                "amount_minor": spend, "spent_today_minor": self.ledger.spent_today(),
                "daily_cap_minor": c.daily_cap_minor})

    def _text(self, notes):
        if notes is None:
            return None
        if not isinstance(notes, str):
            raise ValueError("notes must be a string")
        if contains_card_number(notes):
            raise CardDataRejected("notes look like they contain a card number; card data is never accepted here")
        notes = strip_invisible(notes)
        if len(notes) > self.cfg.max_notes_chars:
            raise ValueError("notes too long (max %d chars)" % self.cfg.max_notes_chars)
        return notes

    @staticmethod
    def _pm(ref):
        if ref is None:
            return None
        if not isinstance(ref, str) or not _PM_RE.match(ref):
            raise CardDataRejected("payment_method_ref must be an opaque reference like pm_abc123; never card data")
        return ref

    @staticmethod
    def _key(key):
        if key is None:
            return "idem_" + secrets.token_hex(12)
        if not isinstance(key, str) or not _KEY_RE.match(key):
            raise ValueError("idempotency_key must be 8-64 chars of A-Z a-z 0-9 _ -")
        return key

    @staticmethod
    def _party(n):
        if isinstance(n, bool) or not isinstance(n, int) or not 1 <= n <= 100:
            raise ValueError("party_size must be an integer 1..100")
        return n

    def _booking(self, booking_id, statuses):
        if not isinstance(booking_id, str) or not _BID_RE.match(booking_id):
            raise ValueError("invalid booking id")
        b = self.ledger.get_booking(booking_id)
        if b is None:
            raise NotFound("no such booking")
        if b["status"] not in statuses:
            raise DraftStateError("booking status is %s; not allowed for this action" % b["status"])
        if self.ledger.pending(booking_id=booking_id):
            raise OutcomeUnknown("an earlier operation on this booking has an unresolved outcome; reconcile it first")
        if parse_dt(b["start"]) <= self._now():
            raise DraftStateError("booking has already started")
        return b

    # ------------------------------------------------------------------ presentation
    def _public(self, b):
        try:
            pol = CancellationPolicy.from_dict(b["offer"].get("cancellation")).describe()
        except BookingError:
            pol = "unknown"
        return {"booking_id": b["booking_id"], "provider": b["provider"], "provider_ref": clean_text(b.get("provider_ref"), 80),
                "category": b["category"], "title": clean_text(b["title"], self.cfg.max_text_chars), "start": b["start"],
                "end": b["end"], "status": b["status"], "total_minor": b["total_minor"], "currency": b["currency"],
                "total": fmt_money(b["total_minor"], b["currency"]), "cancellation_policy": pol,
                "hold_expires": b.get("hold_expires")}

    def _summary(self, o, action, spend, extra=None):
        s = {"action": action, "item": o.title, "category": o.category, "provider": o.provider,
             "when": "%s to %s (UTC)" % (iso(o.start), iso(o.end)), "where": o.location,
             "party_size": o.party_size,
             "price": {"base": fmt_money(o.base_minor, o.currency), "taxes": fmt_money(o.taxes_minor, o.currency),
                       "fees": fmt_money(o.fees_minor, o.currency)},
             "total": fmt_money(o.total_minor, o.currency), "pay": {"none": "nothing to pay", "online": "paid online through the payment component",
                                                                     "at_venue": "paid at the venue"}[o.payment_mode],
             "counts_against_caps": fmt_money(spend, o.currency), "cancellation_policy": o.policy.describe()}
        s.update(extra or {})
        return s

    def _draft(self, action, payload, warnings=()):
        d = self.drafts.create(action, payload, warnings)
        return self._preview(d)

    def _preview(self, d):
        pv = d.preview("apply")
        pv["summary"] = d.payload.get("summary")
        pv["next"] = "Show this exact draft to the user; apply needs an approval token bound to payload_sha256."
        return wrap("booking:draft", **pv)

    def _conflict_warning(self, o):
        if self.freebusy is not None and not self.freebusy.is_free(o.start, o.end):
            return ["this time overlaps a busy time in your calendar"]
        return []

    # ------------------------------------------------------------------ reads
    def info(self):
        c = self.cfg
        return {"enabled": c.enabled, "writes_enabled": c.writes_enabled, "currency": c.currency,
                "providers": sorted(c.allowed_providers & set(self.providers)), "categories": sorted(c.allowed_categories),
                "per_booking_cap_minor": c.per_booking_cap_minor, "daily_cap_minor": c.daily_cap_minor,
                "payment_component": self.payment is not None, "approval_ttl_seconds": 600}

    def spend_status(self):
        self._enabled()
        spent, cap = self.ledger.spent_today(), self.cfg.daily_cap_minor
        return {"day": self.ledger.day_key(), "currency": self.cfg.currency, "spent_minor": spent,
                "daily_cap_minor": cap, "remaining_minor": max(0, cap - spent),
                "per_booking_cap_minor": self.cfg.per_booking_cap_minor,
                "unresolved_operations": self._unresolved()}

    def _unresolved(self):
        with self.ledger._lock:
            return self.ledger._db.execute("SELECT COUNT(*) FROM ops WHERE state IN ('sending','unknown')").fetchone()[0]

    def search_availability(self, category, start, end, provider=None, query=None, party_size=1,
                            max_price_minor=None, limit=10):
        self._enabled()
        self._category(category)
        s, e = parse_dt(start), parse_dt(end)
        if e <= s or (e - s).days > MAX_WINDOW_DAYS:
            raise ValueError("window must be positive and at most %d days" % MAX_WINDOW_DAYS)
        party_size = self._party(party_size)
        if query is not None and (not isinstance(query, str) or len(query) > 100):
            raise ValueError("query must be a string up to 100 chars")
        limit = max(1, min(int(limit), self.cfg.max_results))
        names = [provider] if provider else sorted(self.cfg.allowed_providers & set(self.providers))
        out, errors, skipped = [], [], 0
        for n in names:
            p = self._prov(n)
            if category not in p.categories:
                continue
            try:
                raw = self._read(p.search, category, iso(s), iso(e), strip_invisible(query) if query else None,
                                 party_size, limit)
            except BookingError as ex:
                if provider:
                    raise
                errors.append({"provider": n, "error": ex.code})
                continue
            for d in list(raw or [])[:limit]:
                try:
                    o = self._offer(n, d)
                except BookingError:
                    skipped += 1
                    continue
                if max_price_minor is not None and o.total_minor > max_price_minor:
                    continue
                cap_ok = o.total_minor == 0 or (0 < o.total_minor <= self.cfg.per_booking_cap_minor)
                out.append(dict(o.to_dict(), total=fmt_money(o.total_minor, o.currency), within_caps=cap_ok,
                                calendar_conflict=(None if self.freebusy is None else not self.freebusy.is_free(o.start, o.end)),
                                cancellation_policy=o.policy.describe()))
        out.sort(key=lambda x: (x["start"], x["total_minor"]))
        return wrap("booking:search", offers=out[:limit], count=len(out[:limit]), skipped_invalid=skipped, errors=errors,
                    note="Prices can change: a draft re-quotes, and apply re-confirms right before booking.")

    def list_bookings(self, status=None, limit=25):
        self._enabled()
        if status is not None and status not in _STATUSES:
            raise ValueError("status must be one of: " + ", ".join(_STATUSES))
        rows = self.ledger.list_bookings(status, max(1, min(int(limit), self.cfg.max_results)))
        return wrap("booking:ledger", bookings=[self._public(b) for b in rows], count=len(rows))

    def get_booking(self, booking_id):
        self._enabled()
        if not isinstance(booking_id, str) or not _BID_RE.match(booking_id):
            raise ValueError("invalid booking id")
        b = self.ledger.get_booking(booking_id)
        if b is None:
            raise NotFound("no such booking")
        return wrap("booking:ledger", booking=self._public(b))

    def calendar_draft(self, booking_id):
        self._enabled()
        b = self.ledger.get_booking(booking_id) if isinstance(booking_id, str) and _BID_RE.match(booking_id) else None
        if b is None:
            raise NotFound("no such booking")
        return wrap("booking:calendar-draft", draft=calendar_event_draft(dict(b, title=clean_text(b["title"], 200))))

    # ------------------------------------------------------------------ drafts
    def _new_offer_draft(self, action, provider, offer_id, party_size, payment_method_ref, notes, key, hold_id,
                         allow_duplicate):
        self._enabled()
        p = self._prov(provider)
        if not isinstance(offer_id, str) or not ID_RE.match(offer_id):
            raise ValueError("invalid offer_id")
        party_size, notes, pm, key = self._party(party_size), self._text(notes), self._pm(payment_method_ref), self._key(key)
        o = self._offer(provider, self._read(p.quote, offer_id, party_size))
        if o.offer_id != offer_id:
            raise InvalidOffer("provider returned a different offer")
        if o.start <= self._now():
            raise InvalidOffer("offer starts in the past")
        spend = 0 if action == "hold" else o.total_minor
        self._check_caps(spend)
        pay_online = action == "book" and o.payment_mode == "online" and o.total_minor > 0
        if pay_online and (pm is None or self.payment is None):
            raise PaymentRequired("this offer is paid online: a payment component and a payment_method_ref (opaque) are required")
        target = "%s|%s|%s" % (provider, o.offer_id, iso(o.start))
        booking_id, hold_ref = "bkg_" + secrets.token_hex(6), None
        if self.ledger.pending(target=target):
            raise OutcomeUnknown("an earlier attempt for this offer has an unresolved outcome; reconcile it first")
        if hold_id is not None:
            h = self._booking(hold_id, ("held",))
            if h["provider"] != provider or h["offer"].get("offer_id") != offer_id:
                raise BadRequest("hold belongs to a different offer")
            if h.get("hold_expires") and parse_dt(h["hold_expires"]) <= self._now():
                raise DraftStateError("hold expired")
            booking_id, hold_ref = hold_id, h["provider_ref"]
        elif action == "book" and not allow_duplicate and self.ledger.active_for(provider, offer_id):
            raise DuplicateBooking("you already have an active booking for this offer (allow_duplicate=True to override)")
        payload = {"action": action, "provider": provider, "booking_id": booking_id, "offer": o.to_dict(),
                   "party_size": party_size, "payment_method_ref": pm, "pay_online": pay_online, "notes": notes,
                   "idempotency_key": key, "hold_ref": hold_ref, "spend_minor": spend, "target": target,
                   "quote_fingerprint": o.fingerprint(),
                   "summary": self._summary(o, action, spend)}
        return self._draft(action, payload, self._conflict_warning(o))

    def draft_hold(self, provider, offer_id, party_size=1, idempotency_key=None):
        """LOCAL draft of a zero-cost hold. Nothing is reserved until it is applied with approval."""
        return self._new_offer_draft("hold", provider, offer_id, party_size, None, None, idempotency_key, None, True)

    def draft_booking(self, provider, offer_id, party_size=1, payment_method_ref=None, notes=None,
                      idempotency_key=None, hold_id=None, allow_duplicate=False):
        """LOCAL draft of a booking: exact item, time, price breakdown, cancellation policy, total. Nothing is booked."""
        return self._new_offer_draft("book", provider, offer_id, party_size, payment_method_ref, notes,
                                     idempotency_key, hold_id, allow_duplicate is True)

    def draft_modify(self, booking_id, new_offer_id, payment_method_ref=None, notes=None, idempotency_key=None):
        self._enabled()
        b = self._booking(booking_id, _ACTIVE)
        p = self._prov(b["provider"])
        if not isinstance(new_offer_id, str) or not ID_RE.match(new_offer_id):
            raise ValueError("invalid offer id")
        pm, notes, key = self._pm(payment_method_ref), self._text(notes), self._key(idempotency_key)
        q = parse_modify_quote(b["provider"], self._read(p.quote_modify, b, new_offer_id))
        o = self._offer(b["provider"], q["offer"].to_dict())
        if o.start <= self._now():
            raise InvalidOffer("new time is in the past")
        spend = q["charge_minor"]
        self._check_caps(spend)
        pay_online = o.payment_mode == "online" and spend > 0
        if pay_online and (pm is None or self.payment is None):
            raise PaymentRequired("a charge is due online: a payment component and a payment_method_ref are required")
        warnings = self._conflict_warning(o)
        if q["refund_minor"]:
            warnings.append("provider quotes a refund of %s; refunds are handled by the provider/payment component, not here"
                            % fmt_money(q["refund_minor"], o.currency))
        old = {"title": b["title"], "start": b["start"], "end": b["end"], "total_minor": b["total_minor"]}
        payload = {"action": "modify", "provider": b["provider"], "booking_id": booking_id, "provider_ref": b["provider_ref"],
                   "old": old, "offer": o.to_dict(), "charge_minor": spend, "refund_minor": q["refund_minor"],
                   "party_size": o.party_size, "payment_method_ref": pm, "pay_online": pay_online, "notes": notes,
                   "idempotency_key": key, "spend_minor": spend, "target": "%s|%s|%s" % (b["provider"], o.offer_id, iso(o.start)),
                   "quote_fingerprint": modify_fingerprint(dict(q, offer=o)),
                   "summary": self._summary(o, "modify", spend, {
                       "from": "%s %s (was %s)" % (old["title"], old["start"], fmt_money(old["total_minor"], o.currency)),
                       "charge_now": fmt_money(spend, o.currency), "refund_quoted": fmt_money(q["refund_minor"], o.currency)})}
        return self._draft("modify", payload, warnings)

    def draft_cancel(self, booking_id, idempotency_key=None):
        self._enabled()
        b = self._booking(booking_id, _ACTIVE + ("held",))
        p = self._prov(b["provider"])
        key = self._key(idempotency_key)
        q = parse_cancel_quote(self._read(p.quote_cancel, b))
        self._check_caps(q["fee_minor"])
        pol = CancellationPolicy.from_dict(b["offer"]["cancellation"])
        pct = pol.refund_pct(parse_dt(b["start"]), self._now())
        warnings = []
        if q["refund_minor"] != b["total_minor"] * pct // 100:
            warnings.append("provider's cancellation quote differs from the stored policy (%d%% would be %s); check before approving"
                            % (pct, fmt_money(b["total_minor"] * pct // 100, b["currency"])))
        cur = b["currency"]
        payload = {"action": "cancel", "provider": b["provider"], "booking_id": booking_id, "provider_ref": b["provider_ref"],
                   "item": {"title": b["title"], "start": b["start"], "end": b["end"], "total_minor": b["total_minor"], "currency": cur},
                   "fee_minor": q["fee_minor"], "refund_minor": q["refund_minor"], "forfeited_minor": q["forfeited_minor"],
                   "idempotency_key": key, "spend_minor": q["fee_minor"], "target": "cancel|" + booking_id,
                   "quote_fingerprint": cancel_fingerprint(q, b["total_minor"]), "pay_online": False,
                   "summary": {"action": "cancel", "item": b["title"], "when": "%s to %s (UTC)" % (b["start"], b["end"]),
                               "paid_total": fmt_money(b["total_minor"], cur), "cancellation_fee": fmt_money(q["fee_minor"], cur),
                               "refund_quoted": fmt_money(q["refund_minor"], cur), "forfeited": fmt_money(q["forfeited_minor"], cur),
                               "cancellation_policy": pol.describe(), "counts_against_caps": fmt_money(q["fee_minor"], cur),
                               "total": fmt_money(q["fee_minor"], cur)}}
        return self._draft("cancel", payload, warnings)

    def show_draft(self, draft_id):
        self._enabled()
        return self._preview(self.drafts.get(draft_id))

    def discard_draft(self, draft_id):
        self._enabled()
        return {"discarded": self.drafts.discard(draft_id)}

    # ------------------------------------------------------------------ apply
    def _approved(self, d, approval):
        if self.cfg.approver is None:
            return False
        try:
            return self.cfg.approver(d.id, approval, d.preview("apply")) is True
        except Exception:
            return False

    def _fail(self, d, key, err, state="failed"):
        self.ledger.finish(key, "failed", detail=err.code)
        d.state = state
        raise err

    def _unknown(self, d, key, detail, payment_ref=None):
        self.ledger.finish(key, "unknown", detail=detail, payment_ref=payment_ref)
        d.state = "unknown"
        raise OutcomeUnknown("outcome unknown (%s). NOT retried. Do not re-book: run reconcile first." % detail,
                             details={"draft_id": d.id, "idempotency_key": key})

    def _void(self, auth_ref, key):
        if auth_ref and self.payment is not None:
            try:
                self.payment.void(auth_ref, key + "-void")
            except Exception:
                return False
        return True

    def _requote(self, prov, p):
        """Fresh read-only quote -> (fingerprint, amount). Any difference from the draft means re-confirm."""
        act = p["action"]
        if act in ("book", "hold"):
            o = self._offer(p["provider"], self._read(prov.quote, p["offer"]["offer_id"], p["party_size"]))
            return o.fingerprint(), (0 if act == "hold" else o.total_minor)
        b = self.ledger.get_booking(p["booking_id"])
        if b is None or b["status"] not in _ACTIVE + ("held",) or b.get("provider_ref") != p["provider_ref"]:
            raise DraftStateError("booking changed since the draft was made")
        if act == "modify":
            q = parse_modify_quote(p["provider"], self._read(prov.quote_modify, b, p["offer"]["offer_id"]))
            return modify_fingerprint(q), q["charge_minor"]
        q = parse_cancel_quote(self._read(prov.quote_cancel, b))
        return cancel_fingerprint(q, b["total_minor"]), q["fee_minor"]

    def apply_draft(self, draft_id, approval=None):
        self._enabled()
        if self.cfg.writes_enabled is not True:
            raise WritesDisabled("writes are disabled (writes_enabled must be True)")
        d = self.drafts.get(draft_id)
        if d.state == "done" and d.result:
            return dict(d.result, replayed=True)
        if d.state in ("applying", "unknown", "price_changed"):
            raise DraftStateError("draft is %s; it cannot be applied again%s" % (
                d.state, " (reconcile it)" if d.state in ("applying", "unknown") else " (create a NEW draft and approve it)"))
        p = d.payload
        self._prov(p["provider"])
        if p["action"] != "cancel":
            self._category(p["offer"]["category"])
        self._check_caps_apply(p)
        if not self._approved(d, approval):
            raise ApprovalRequired("approval required: the user must approve this exact draft (price included)")
        key = p["idempotency_key"]
        target = p.get("target")
        status, row = self.ledger.reserve(key, d.id, d.sha256, p["action"], p["provider"], target, p["booking_id"],
                                          p["spend_minor"], self.cfg.daily_cap_minor, p)
        if status == "replay":
            d.state = "done"
            d.result = self._result(p["action"], self.ledger.get_booking(p["booking_id"]), True)
            return d.result
        if status == "blocked":
            d.state = "unknown"
            raise OutcomeUnknown("a previous attempt with this idempotency key did not finish; reconcile it, do not retry")
        d.state = "applying"
        return self._execute(d, key)

    def _check_caps_apply(self, p):
        spend = p["spend_minor"]
        if spend > 0 and (spend > self.cfg.per_booking_cap_minor or spend > self.cfg.daily_cap_minor):
            raise CapExceeded("amount exceeds a configured cap", details={"amount_minor": spend})

    def _result(self, act, booking, replayed):
        out = {"status": "done", "action": act, "replayed": replayed, "booking": self._public(booking),
               "spent_today_minor": self.ledger.spent_today()}
        out["calendar_draft"] = calendar_event_draft(dict(booking, title=clean_text(booking["title"], 200))) if act != "hold" else None
        return wrap("booking:apply", **out)

    def _execute(self, d, key):
        p, act = d.payload, d.payload["action"]
        prov = self._prov(p["provider"])
        try:
            fresh_fp, amount = self._requote(prov, p)
        except BookingError as e:
            self._fail(d, key, e)
        except Exception:
            self._fail(d, key, TransportError("re-quote failed; nothing was booked"))
        if fresh_fp != p["quote_fingerprint"]:
            self._fail(d, key, PriceChanged(
                "price, terms or availability changed since the draft; nothing was booked. Create a NEW draft and re-approve.",
                details={"draft_amount_minor": p["spend_minor"], "current_amount_minor": amount}), "price_changed")
        auth_ref = None
        if p.get("pay_online"):
            if self.payment is None:
                self._fail(d, key, PaymentRequired("no payment component configured"))
            try:
                res = self.payment.authorize(p["spend_minor"], p["offer"]["currency"], d.id, key + "-pay", p["payment_method_ref"])
            except BookingError as e:
                if e.uncertain:
                    self._unknown(d, key, "payment authorization uncertain")
                self._fail(d, key, e)
            except Exception:
                self._unknown(d, key, "payment authorization uncertain")
            st = res.get("status") if isinstance(res, dict) else None
            ref = res.get("auth_ref") if isinstance(res, dict) else None
            if st == "declined":
                self._fail(d, key, PaymentDeclined("payment declined; nothing was booked"))
            if st != "authorized" or not isinstance(ref, str) or not ref:
                self._unknown(d, key, "payment authorization unclear", ref if isinstance(ref, str) else None)
            auth_ref = ref
            self.ledger.finish(key, "sending", payment_ref=auth_ref)
        booking = self.ledger.get_booking(p["booking_id"]) if act in ("modify", "cancel") else None
        try:
            if act == "hold":
                r = prov.hold(p["offer"], key, p["party_size"])
            elif act == "book":
                r = prov.book(p["offer"], key, p["party_size"], auth_ref, p.get("hold_ref"))
            elif act == "modify":
                r = prov.modify(booking, p["offer"], key, auth_ref)
            else:
                r = prov.cancel(booking, key)
        except BookingError as e:
            if e.uncertain:
                self._unknown(d, key, "provider error: " + e.code, auth_ref)
            if auth_ref and not self._void(auth_ref, key):
                self.ledger.finish(key, "failed", detail=e.code + "; payment void FAILED, check manually", payment_ref=auth_ref)
                d.state = "failed"
                raise e
            self._fail(d, key, e)
        except Exception:
            self._unknown(d, key, "provider call raised unexpectedly", auth_ref)
        return self._record(d, key, r, auth_ref)

    def _record(self, d, key, r, auth_ref=None):
        """Validate the provider's success reply and write the ledger. Invalid reply = unknown (never guess)."""
        p, act = d.payload, d.payload["action"]
        ok_status = {"hold": ("held",), "book": ("confirmed", "requested"), "modify": ("confirmed", "requested"),
                     "cancel": ("cancelled",)}[act]
        try:
            if act == "hold":
                ref, status, exp = r["hold_ref"], "held", iso(parse_dt(r["expires"]))
            elif act == "cancel":
                ref, status, exp = p["provider_ref"], r["status"], None
            else:
                ref, status, exp = r["provider_ref"], r["status"], None
            if not isinstance(ref, str) or not ref or status not in ok_status:
                raise ValueError("bad reply")
        except (KeyError, TypeError, ValueError):
            self._unknown(d, key, "provider reply could not be validated", auth_ref)
        try:
            if act in ("hold", "book"):
                o = p["offer"]
                b = {"booking_id": p["booking_id"], "provider": p["provider"], "provider_ref": ref, "category": o["category"],
                     "title": o["title"], "start": o["start"], "end": o["end"], "currency": o["currency"],
                     "total_minor": o["total_minor"], "status": status, "offer": o, "hold_expires": exp}
            else:
                b = dict(self.ledger.get_booking(p["booking_id"]))
                b["status"] = status
                if act == "modify":
                    o = p["offer"]
                    b.update(provider_ref=ref, title=o["title"], start=o["start"], end=o["end"], total_minor=o["total_minor"], offer=o)
            self.ledger.put_booking(b)
            self.ledger.finish(key, "done", payment_ref=auth_ref, result={"booking_id": b["booking_id"], "status": status})
        except Exception:
            self._unknown(d, key, "provider succeeded but local recording failed", auth_ref)
        d.state = "done"
        d.result = self._result(act, self.ledger.get_booking(p["booking_id"]), False)
        return d.result

    def reconcile(self, draft_id=None, idempotency_key=None):
        """Resolve an 'unknown' (or stuck) operation by READ-ONLY lookup at the provider. Never re-sends the write.
        Works from a draft id, or (after a restart, when drafts are gone) from the idempotency key: the ledger
        stores the draft payload for exactly this purpose."""
        self._enabled()
        if (draft_id is None) == (idempotency_key is None):
            raise ValueError("give exactly one of draft_id or idempotency_key")
        if draft_id is not None:
            d = self.drafts.get(draft_id)
            key = d.payload["idempotency_key"]
            op = self.ledger.get_op(key)
        else:
            if not isinstance(idempotency_key, str) or not _KEY_RE.match(idempotency_key):
                raise ValueError("invalid idempotency key")
            key = idempotency_key
            op = self.ledger.get_op(key)
            if op is not None and op["state"] in ("unknown", "sending"):
                if not op.get("payload_json"):
                    return {"status": op["state"], "resolved": False, "note": "no stored payload; check the provider manually"}
                d = Draft(op["draft_id"], op["action"], json.loads(op["payload_json"]), self.clock())
        if op is None or op["state"] not in ("unknown", "sending"):
            return {"status": op["state"] if op else "no_operation", "resolved": op is not None and op["state"] == "done"}
        p = d.payload
        prov = self._prov(p["provider"])
        try:
            found, authoritative = self._read(prov.lookup, key)
        except BookingError as e:
            return {"status": "unknown", "resolved": False, "lookup_error": e.code}
        except Exception:
            return {"status": "unknown", "resolved": False, "lookup_error": "lookup_failed"}
        if found:
            try:
                return {"status": "done", "resolved": True, "result": self._record(d, key, found, op.get("payment_ref"))}
            except OutcomeUnknown:
                return {"status": "unknown", "resolved": False, "lookup_error": "reply_invalid"}
        if authoritative:
            self._void(op.get("payment_ref"), key)
            self.ledger.finish(key, "failed", detail="reconcile: provider has no record")
            d.state = "failed"
            return {"status": "failed", "resolved": True, "note": "provider confirms nothing was booked; spend released"}
        return {"status": "unknown", "resolved": False, "note": "provider could not confirm either way; check manually"}
