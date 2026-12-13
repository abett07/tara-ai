# Return/Refund Eligibility (SR-198, Muse2 slice)

`src/return_refund_eligibility.rs` adds the eligibility determination the
order/return observation flow explicitly lacked. From supplied order facts,
supplied merchant-policy facts, item condition, and reason it computes the
return deadline (delivery- or purchase-based window), a verdict
(Eligible / EligibleWithConditions / Ineligible / UnknownNeedsFacts),
conditions, missing facts, an evidence checklist, an estimated refund when
amount and restocking fee are both supplied, and an inert draft request.

Unknown facts stay unknown: a missing delivery date, unknown restocking fee,
or unknown return-shipping payer is reported, never assumed. Final-sale,
opened/used restrictions, buyer-caused damage, and expired windows are
reported as supplied; merchant-fault reasons (defective, damaged in transit,
wrong item sent, never arrived) are flagged for separate-remedy verification
instead of being silently denied.

No live policy fetch, merchant/carrier contact, return initiation, payment,
or message sending occurs. The module is registered for tests only and is
not wired into dispatch or UI yet; the coordinator integrates. SR-198
remains Partial pending live merchant/carrier workflows and independent
acceptance. Requirement counts unchanged.

Lead audit hardens the test-only candidate: validated date fields cannot be constructed directly, a supplied delivery after the explicit as-of date is rejected, raw item-name controls are rejected, and refund arithmetic uses a widened intermediate to avoid overflow at i64::MAX. Two additional boundary tests. Still no production UI, provider connection, external effects, or requirement closure.
