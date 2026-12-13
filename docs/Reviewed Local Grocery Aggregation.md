# Reviewed local grocery aggregation — queue #30

The shared Spaces local report panel accepts 1–200 explicitly supplied ingredient rows with recipe label, ingredient name, unit label and nonnegative integer quantity or null. Exact case-sensitive name/unit pairs only; repeated rows are additive. Register and reuse the existing checked meal_grocery helper for known quantities. Missing quantity is not zero: report known subtotal (or none supplied), count of unknown rows and unknown complete quantity if any is missing. Multiple unit labels for a name are explicitly kept separate. No conversion, serving scaling, synonym inference, nutrition estimate or recipe verification.

Exact five-minute scope/input review saves a structured document with all supplied recipe rows, sorted aggregate quantities, limitations and durable creation digest receipt. No duplicate raw source storage beyond the projected report. Existing document exports apply. No recipe retrieval, Instagram access, shopping account, merchant cart, payment or purchase. Example input is editable synthetic data, not automatically saved.

Synthetic known/missing/zero totals, distinct units, overflow and invalid input, stale review, scope, restart and no runs/schedules tested. Existing helper tests registered. Independent native/physical acceptance pending. No live permissions or deployment.
