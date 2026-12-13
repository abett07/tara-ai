"""Calendar output is a LOCAL DRAFT only. Creating the event is another component's approval-gated job
(e.g. tara_workspace). Nothing here calls any calendar API, and no guests are invited."""
from .model import fmt_money


def calendar_event_draft(booking):
    """booking: ledger row dict. Returns a draft dict (never sent anywhere)."""
    cancelled = booking.get("status") == "cancelled"
    desc = "Booking %s (%s), provider ref %s. Status: %s. Total %s." % (
        booking["booking_id"], booking["provider"], booking.get("provider_ref") or "n/a", booking["status"],
        fmt_money(booking["total_minor"], booking["currency"]))
    return {"kind": "calendar_event_draft", "operation": "remove_suggested" if cancelled else "create_suggested",
            "summary": booking["title"], "start": booking["start"], "end": booking["end"],
            "location": (booking.get("offer") or {}).get("location"), "description": desc,
            "attendees": [], "send_updates": "none",
            "note": "LOCAL DRAFT ONLY. Nothing was created in any calendar; the calendar component must "
                    "apply it with its own approval."}
