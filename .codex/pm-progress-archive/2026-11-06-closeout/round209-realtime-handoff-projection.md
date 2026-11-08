# Round209 realtime handoff projection

Dev3 base6d7b003a4, perf/round209-realtime-handoff.
Candidate/harness/runner/actual product review PASS; final cleanup/commit pending.

Only private realtime_text_from_handoff_request retires. Public delegation
builds delta once, borrows nonempty original input or delta fallback and calls
original wrap. Delta formatVec/join, XML escape and public owned output unchanged.
Four original helper tests migrate to public full literal XML, preserving input
precedence/fallback/input-only/None assertions; no test dropped.
Production caller thread-service realtime_conversation277 and log/route/await/
fanout remain unchanged. Std temporary allocation/Drop/OOM timing retirement
accepted, not arbitrary observational/allocator/custom Drop equivalence.

Full archive/exclusions reviewed. Adjacent R34 text ownership, R143 steering/
fanout, R170 audio conversion, R181 dependency and realtime-webrtc visibility
NO-GOs remain separate and are not reopened.

Actual public wrapper baseline/after each13cases×32=416 measured samples.
Warmup per case outside reported samples. PM independently checked all416
paired complete Option output, retained value/capacity and stable exact deltas:

| Case | Fewer allocation requests | Fewer requested bytes |
| --- | ---: | ---: |
| input-only/input+multi/spare-input, separately | 1 | 4 |
| whitespace input | 1 | 3 |
| XML input | 1 | 13 |
| fallback one | 4 | 59 |
| fallback multi/empty text | 6 | 142 |
| empty role/text entry | 3 | 34 |
| whitespace fallback | 3 | 36 |
| XML fallback | 4 | 58 |
| long Unicode fallback | 4 | 24620 |
| empty/spare-empty controls | 0 | 0 |

Counting window only actual call+blackbox; fixture/oracle/retained clones and
output destruction outside. alloc/zero/realloc and requested bytes separate
in raw data. Synthetic allocation evidence, not production frequency/RSS/
end-to-end latency. Compilation times differ and are not optimization results.

Runner static review found bounded cleanup gaps before any execution: guard
must fail despite child exit0, handle sampling errors, and clean process group
after leader exits. Narrow reviewed TERM/KILL/reap corrections and Python3.9
toolchain parsing applied; no failed baseline invocation from these findings.
Actual cargo/rustc pinned from codex-rs toolchain, pre-run metadata/hashes saved.
Raw evidence `/tmp/round209-realtime-handoff`.

After/conversation-tests/app-debug sidecars all exit0/runner_exit0/guardnull.
Existing conversation tests11 PASS/13 filtered, appdebug Cargo39.42s.
Same argv/cwd/compiler/environment and input hashes checked; only authorized
product/test files differ across phases. No full audio/network/provider recovery
E2E or dynamic Bazel claim.
