# Round74 utility boundaries

Base9275947046b910024bab03524fb430109a6b13fd. All owners matching HEAD,
tracked clean before/after; dev1 two historical untracked assets retained.
Read-only with refactor skill; no edits/format/Cargo/cache/reviewer.
Three limited NO-GO decisions accepted; no source or delivery delta.

## Readiness — historical stop, zero new candidates

pre-delivery.md454 Round21 already audited public trait/flag/token/error and
private state-machine helpers. This round only locates current boundaries and
inline test wiring, not a fresh complete consumer/concurrency proof.

readiness/lib: Token16, timeout18, trait21, flag43, new56, with_tokens66,
Acquire load76, implementation96, subscribe116, mark_ready142, wait_ready168.
is_ready is mutating when no subscriptions, not a pure getter. Subscribe's
locked second ready check prevents stale authorization after waiting; token
loop skips0/duplicates through wraparound. Preserve lock/store/watch order
and timeout diagnostics. No behavior bug proven. Limited Rust names search
only found local/tests, which is insufficient to reopen the prior public
compatibility decision without Cargo aliases/macros/external scope evidence.
Nine inline tests are wired; not run, not all-race coverage.

## Fuzzy match — historical stop, zero new candidates

pre-delivery.md461 Round25 and round48-authority-audit6–8 already cover this
closure. Current fuzzy-match/lib12 remains sole production API. Five TUI
modules/nine direct calls: skills_helpers45/49, multi_select_picker900/904,
skill_popup141/148, mentions_v2/filter49/57, slash_commands152.
Keep lowercase-to-original-character mapping, score and index sort/dedup
authority; caller selection/display independent. Eight inline tests are wired,
not run. File-search exclusions399 not reopened. Limited current confirmation
is not new whole-caller inventory, performance evidence or UI behavior proof.

## Backoff — new limited NO-GO

utils/backoff sole lib: constants5/6 and public backoff11–16 are the complete
algorithm, not wrapper. attempt.saturating_sub(1)→i32 exponent, float base cast,
rand0.9..1.1 jitter and float truncation remain. No internal explicit cap;
do not move caller cap here or change large-attempt casts as cleanup.

Three direct dependency crates consume it: cloud-requirements retryable
fetch397/transient unauthorized462; transport websocket connection failure509;
thread-service util public reexport6, turn retry_delay2002 requested_delay
priority/min8 fallback, compact342/537 min8. Public reexport retirement would
only move imports and add compatibility cost. Each caller owns classification,
count/cap/cancellation/server delay and diagnostics, not shared algorithm.

Two actual inline tests cover initial0/1 and doubling2/3 jitter windows.
Direct cancellation test wiring includes transport websocket1720,
thread compact531/577 and turn_flow3571. Cloud inline suite is wired.
Static inventory only: no test PASS, cap/large-attempt/random distribution/
whole-provider recovery claims. No full duplicate owner or unused API found.
No RNG injection/policy/helper framework justified.

## Closeout and selection correction

No new preference. Existing owner/PM role rules suffice; stable selection rule
now explicitly searches full archive as well as exclusions index before
dispatch, because readiness/fuzzy prior decisions existed only in older
pre-delivery/round files. Active audit removed; all owners idle, no validation
or Capsule required for document-only closeout.
