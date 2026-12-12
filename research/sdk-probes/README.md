# Isolated SDK evaluation, not production dependencies
rmcp 3.13.0 (Apache-2.0) pins separate Cargo.lock. Build in a separate
SSD target and run mock.py against the resulting binary. Mock server
only binds IPv4 loopback, uses synthetic data, and verifies a single
call for success, expired session, redirect and oversized response.
No automatic session recovery, SSE retry, redirect, proxy or MRTR
follow-up. Typed tool projection loses unknown wire fields; retain
the existing exact raw definition approval gate.
Stagehand 4.4.0 (MIT) pins separate package-lock. npm install was
performed with scripts disabled in SSD evaluation directory; import
succeeded. Benchmark is for an explicitly disposable network-none
container with existing seccomp/AppArmor and Chromium sandbox,
no secrets or user profile. Never run it against the shared desktop.
First launch failed on disposable home setup. After correcting that
and matching built-in sandbox status text, Playwright verified the
synthetic form (93–104 ms for a single run). Stagehand attached
without a model but timed out reading the internal sandbox page.
No Stagehand sandbox proof, completed action or speed comparison.
Keep Playwright; no production dependency adoption.
