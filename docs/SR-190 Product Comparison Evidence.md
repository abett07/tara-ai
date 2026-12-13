# SR-190 — Product price and specification comparisons

Local supplied-offer comparison only (`src/product_comparison.rs`, test-registered): usable offers for one product key are ranked by checked total cost (price + known shipping), and a cheapest verdict is named only when every ranked offer is fresh, in stock, same-currency, carries an identical specification set including all required keys, and has no contradictory duplicate facts. Unknown shipping is never treated as free, unknown stock is never assumed available, differing specs yield a ranked list with no like-for-like verdict, and invalid public fields, stale/future/extreme timestamps (i128 age arithmetic), duplicate spec keys, and total overflow fail closed into explicit exclusions.

No live catalog or merchant fetch, cross-merchant normalization, cart, purchase, notification, UI wiring, or independent acceptance is claimed. SR-190 remains Partial; requirement counts unchanged.

## Dot bounds repair (base 0136f61)

Dot independent QA (big-rev400, 19 pass / 2 fail) found
SR190-DOT-REQUIRED-BOUND (65 required spec keys accepted against a
64-spec offer cap) and SR190-DOT-RAW-LABEL-BOUND (1 MiB
whitespace-padded spec value accepted after trim despite the 128-byte
label limit). Required keys above `MAX_SPECS` are now rejected before
iteration, and raw spec keys/values plus raw required keys are capped
at `MAX_LABEL_BYTES` before any trim/lowercase copy; exactly-128-byte
raw labels remain valid. Evidence:
`evidence/muse2-sr190-bounds-repair/`. Still Partial, counts
unchanged, no live catalog/cart/purchase, independent Dot rerun
pending.
