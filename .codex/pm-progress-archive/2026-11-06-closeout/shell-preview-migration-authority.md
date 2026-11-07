# Shell, preview and migration authority cleanup

2026-11-07 closeout in progress. Continuous goal active.
Base410f991b0 for all owners. Independent fixed reviews preceded Cargo.

## External rewrite

Owner dev2 commit701a8f3757cc1db15a506aa739c7327cda4f5fd6, branch
refactor/external-agent-rewrite-authority; merged, pending_capsule_delivery.
Two files +25/-62. migration domain rewrite entry becomes public; app imports it
and retires wrapper/search/predicate cluster. Generic helper stays private.
Same words/order/AGENTS.md/Codex output, caller trim and file skip/read/write/
errors remain. No dependencies or behavior migration.

Fixed reviewer Final PASS. CARGO_INCREMENTAL=0: migration24 and app config44
tests PASS, debug app-server PASS. Logs `/tmp/dev2-external-rewrite-{migration,app-tests,build,fmt}.log`.
rustfmt check exit1 only two baseline differences confirmed with git show
(import ordering/unrelated statement wrapping); no unrelated format churn.
Diff check PASS. No invalid-UTF8/read/write fault injection; existing invalid
settings tests do not prove those paths. I/O statements/propagation unchanged.

## User preview

Owner dev3 commita43934ec2fc752f565cee89802a3184c1bc0d58c, branch
refactor/user-message-preview-authority; merged, pending_capsule_delivery.
Three files +62/-28. State retains two original pure bodies, now public with
doc-hidden root reexports; extract module private. Thread-store removes complete
preview/strip duplicate cluster and placeholder, imports existing state.
Two public symbols accepted as reuse cost; no new crate/DTO/dependency.
Title eligibility/normalization, first-preview, patch/touch/SQLite/recovery
unchanged. Literal marker/placeholder semantics retained.

Fixed reviewer Final PASS. CARGO_INCREMENTAL=0: state extract15 (2 new),
store metadata_sync15 PASS; combined check PASS1m03s, debug app-server PASS42.98s.
Logs `/tmp/dev3-user-preview-{fmt,state,store,check,app-server}.log`. Diff check
PASS. Cases cover first/repeated marker, Unicode/blank and six image combinations,
text precedence. No whole suites, real SQLite or restart-recovery E2E claimed.

## Capacity

All owners waited for assigned serial Cargo window. PM confirmed no owner
Cargo/rustc in flight then reclaimed only dev1 target/debug/incremental (du9.6G);
free2.6→9.1GiB. Source/linked binaries/release/installed versions untouched.
Later free2.4GiB: PM removed exactly six own completed, control-unreferenced
incoming staging copies: plugin-memory-cleanup-1793995928297,
preview-mcp-cleanup-1793996705757, workflow-api-cleanup-1793995230433,
metrics-worker-1793998391260, telemetry-wrapper-cleanup-1793997593134,
log-environment-1794005716364. Free restored4.9GiB; current/previous/Seed
untouched. No owner cleanup or ENOSPC in the completed two tranches.
Existing ld __eh_frame/proc-macro-error2 warnings retained.
