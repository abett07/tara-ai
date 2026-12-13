# Reviewed local sales performance

In Spaces, choose Local sales performance from Reviewed local reports. Each selected row identifies an owned structured document and an exact complete JSON observation block. The block contains one explicitly named segment, currency and prior/current period objects with inclusive dates and supplied gross, refunds, cost and order count (integer minor units/counts or null). Dates must be ordered, not overlapping; one row per segment and no cross-currency or cross-segment total. Inputs are user supplied, not verified CRM or accounting records.

The preview computes net sales (gross less refunds), a supplied contribution proxy (net less supplied cost, not net profit), amount and order changes, and rounded percentage change only with positive prior net sales. Missing inputs remain unknown; no normalization for different period lengths. The existing structured report receipt binds exact selected source revision/digest and exact input/content digests. A changed source or draft invalidates save. Native save captures the actual review nonce and expires after five minutes; an old callback cannot confirm a newer review. Receipt and report write are atomic even if an outer caller catches a failure.

No provider calls, forecasts, live CRM, tax inference, payments or external actions. Independent acceptance remains open.
