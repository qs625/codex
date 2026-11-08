# R232 guardian retry reason ownership

Dev1/fixed reviewer, basea6dd33efe, refactor/round232-guardian-reason-move.
Owner78e928b315c9c566d4e6d66d0f4a9ea17c66f5ab, Git merge019a1957d.
Only approval-service/src/service.rs303 +1/-1:
request.reason.clone().or(reason.clone()) → request.reason.or(reason).
Else prompt_reason/other clones/hooks/policy/guardian protocol/API unchanged.
Both reasons are owned Option<String>, no custom Drop, no later use in branch.
Actual tool-service dispatch reason None, policy fallback has real producer;
no claim about production frequencies or synthetic Some reachability.
Whole history/exclusions checked; adjacent R186/R34 and fixture debt not reopened.

Accept std unused original fallback earlier pre-review-await Drop, selected original
capacity/address move, outer future source-copy retention retirement and invalidcwd
cleanup timing difference. Original merge-before-cwd-error and await positions stay.
No arbitrary dyn/custom Drop/identity/capacity observational equality claim.
No A/B, quantified performance or complete recovery E2E.

Fixed discovery and actual diff/static9grid/ordinary shell PASS.
Fmt check0, real session::tests::rejects_escalated_permissions_when_policy_not_on_request
running1/pass1/929filtered, appdebug0 Finished55.34s; shell0. No failures/repeats.
Existing exact proves policy rejection only, not dynamic guardian reason merge
priority/capacity; no permanent dynamic coverage added. Old Disabledfixture debt kept.
No helper/test mirror/mock/collector or fixture repair.
Absolute nested RUSTC/toolchain, wrapper recorded-unset, source/config/binary prehash,
env/argv/logs/exits recorded. Ordinary shell has no PGID/resourceguard/RSS/timeout
or full-source/config seal claims. No clean/hydrate/release/restart by owner.

Final reviewed/tested/committed source:
abd5ef8aaf99993195acfb764924c87210f76abb7bc0cd08260f2e0f58758a26.
PM read one-line diff/static proof and raw exact/debug exits; verified committed
review hash and all10 raw size/SHA entries, plus8821byte tar SHA:
67347d0008741e3004d4a6835126b25dde8b57f6c62b9a5ab31153db6ac8df6e.
Evidence /Users/bytedance/.morpheus/round232-evidence and sibling .tar.gz.
No metadata-only re-review. Cargo released, original two dev1 untracked preserved.
Low-risk pending_capsule_delivery; installed15342a5f/sourced0959c382 unchanged.
