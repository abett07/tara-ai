# SR-190 — Product price and specification comparisons

Local supplied-offer comparison only (`src/product_comparison.rs`, test-registered): usable offers for one product key are ranked by checked total cost (price + known shipping), and a cheapest verdict is named only when every ranked offer is fresh, in stock, same-currency, carries an identical specification set including all required keys, and has no contradictory duplicate facts. Unknown shipping is never treated as free, unknown stock is never assumed available, differing specs yield a ranked list with no like-for-like verdict, and invalid public fields, stale/future/extreme timestamps (i128 age arithmetic), duplicate spec keys, and total overflow fail closed into explicit exclusions.

No live catalog or merchant fetch, cross-merchant normalization, cart, purchase, notification, UI wiring, or independent acceptance is claimed. SR-190 remains Partial; requirement counts unchanged.
