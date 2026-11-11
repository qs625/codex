# Round176: retire private process facade

Fixed dev3 commit024d799d9f3c1606e0d8b0311413b375536cc8ac, ff merged.
Four files +5/-60: delete54-line process.rs, remove private mod process;
client three production + one test imports and local_process one EventLog import
now directly use existing exec_server_api owner. Other imports unchanged.
Root three public reexports were already direct API and remain byte-identical.
No public path/nominal change, dependency/BUILD/algorithm/lock/capacity/wire edits.

Full archive/exclusions screening found no complete prior NO-GO for this facade;
environment/sample manager, std/Tokio FS and Round175 errors are separate gates.
Complete consumer/alias/glob/include/cfg inventory found only these imports/mod.
Cargo ordinary roots and Bazel default src glob need no explicit source update.
API continues sole implementation authority; no replacement wrapper/helper.

Both replay tests truly rooted. Function attributes/body/closing text identical:
capacity8/bytes3, oversized stdout seq1, exit seq2/code0, closed seq3; two1s
timeouts with same expect strings and exact [Exited,Closed] Vec assertion.
Concrete test already directly imported API Event/Log. Protocol DTOs through
private glob resolve to same exec-server-protocol nominal types; macro/time
imports same dependencies. Thus no unique facade/root compatibility assertion.
Retain API test unchanged; concrete duplicate test inventory decreases1,
not unchanged test list and not retirement of actual replay coverage.

Same fixed reviewer candidate GO and actual diff PASS before Cargo.
Serial jobs2 locked, all exit0:

- API replay exact test actual1 passed, compile22.45s.
- API/concrete all-target check1m16s.
- concrete reordered notification sequence exact test actual1 passed,
  82filtered, compile1m41s, execution0.01s.
- app-server debug build36.85s.

Logs /tmp/round176-dev3-{api-test,check,client-test,build}.log.
Diff check PASS; RAM36GiB, free76→70GiB; reused debug23G, no hydration/clean/
owner release build. Existing __eh_frame/proc-macro-error2 warnings only.
Local assertions and compile checks are not concurrent/network/cancel/recovery
E2E or performance evidence.

Canonical complete frontend/release app-server Capsule build exit0, one restart.
Installed-effective release
`sha256:83b10d0acf2841dc0da96ea2031ccfbccb05d65a960e7cb04638ada959cfbe1d`,
candidate/actual source5689ba6e9818a071a40626272bd25dbb570f3222;
manifest equal including metadata. Signature, entrypoint and app-server hash
`11e856ff6d92ed427702f393d96e714195e5c08241d2b5351fcea86c01d19dd6` PASS.
Control548717; Launcher22263 → payload30838 → app-server30846, unique chain.
lastDiagnostic null. Six post-closeout Done status/model/path records, full
rollout hashes/bytes and typed event counts exactly equal before/after.
Active /self resumes; no necessary tests rerun. New-release success is not
evidence that old same-release supervisor_retry has been repaired.
Evidence /tmp/morpheus-round176-{build.cjs,build.log,capsule.json,before.json,
after.json,verification.json,control.json}; round167 snapshot/verifier reused,
verifier round path substituted in memory. Three devs synchronized, historical
materials preserved; no pending product delivery.
