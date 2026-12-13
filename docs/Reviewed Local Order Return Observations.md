# Reviewed Local Order Return Observations

The local report review/save flow accepts explicitly selected complete owned structured observation blocks for an order or return. It compares supplied chronology, status and expected delivery or return dates against an explicit as-of date. Refund requested and received amounts remain unknown when omitted; supplied observations are not verified transactions or merchant promises.

Review binds the exact inputs and source revision/content digests to the existing scoped five-minute nonce. Save produces an inert local document and metadata receipt. Source edits invalidate stale reviews. No carrier or merchant lookup, live tracking, eligibility determination, payment, refund execution, return initiation or message sending occurs.

Existing input, report and receipt bounds apply. This is partial local requirement evidence; independent native/security acceptance and requirement reclassification remain pending.
