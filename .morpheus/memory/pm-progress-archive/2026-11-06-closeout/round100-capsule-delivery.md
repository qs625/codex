# Round100: complete Capsule installed

Canonical producer rebuilt frontend and release app-server, exit0.
Candidate and actual source: c34013c9cdfd31aaaaa549de93466d1ac50c1884.
Release: sha256:fe27b0831430abfc21648b8dc186c88a4ebd50e9b817e911f9354ab27123050b.
Includes merged round98 d12b9ecd3; round99 made no product changes.

One exact /self restart returned aborted during shutdown; current thread resumed.
No second restart or repeated build needed. Actual selected/externalCurrent and
directChild release match; actual manifest equals candidate including source.
Entrypoint and deep strict signature PASS. Launcher22263→payload68414→server68423.
Control revision548647; no lastDiagnostic.
App-server SHA256:
35178dcacd12cc4d112990c4efcfa8c0dace8796cd54308c4a45e2787ded2f19.

Fresh baseline after all owner/reviewer followups equals complete post-restart
snapshot for all six Done threads, statuses and selected persisted fields:
task counts172/48/199/80/177/69; inputs1/1/1/1/3/1; aborts all0.
No startup/lease/provider recovery E2E claim or additional tests.

Evidence: /tmp/morpheus-round100-{build.log,capsule.json,before.json,after.json,
control.json,verification.json,verify.py}. Round98 installed-effective; pending
cleared. Three idle dev checkouts synchronized before baseline; no hydration.
