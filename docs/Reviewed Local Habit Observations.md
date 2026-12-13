# Reviewed Local Habit Observations

Complete selected owned document blocks provide explicit habit aliases, calendar dates, supplied done/not-done/planned/unknown status and optional notes. Within an explicit inclusive window of at most 366 calendar dates, duplicate habit/date pairs and out-of-window observations are rejected. Reports count selected statuses, dates without selected evidence, and consecutive evidenced done dates using actual calendar succession, including month and year boundaries. Missing or planned observations do not establish failures or actual completion.

The scoped five-minute reviewed save binds exact input, source revisions/content and report digest. Save creates an inert local document and receipt. No health claims, automatic completion, reminder scheduling, notification or dispatch. Independent acceptance pending.

Implementation reuses the retained habit_summary helper, now registered in the crate, instead of duplicating streak arithmetic.
