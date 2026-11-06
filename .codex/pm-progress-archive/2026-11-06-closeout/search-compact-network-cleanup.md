# Search output and compact/network DTO retirement

2026-11-07; three fixed owners based on df1a6ed97, independent fixed reviewers
PASS before validation. PM inspected complete diffs and Git merged each.

- dev `d372b3c8f`: conversationSearch.ts only, two lines removed. Delete unread
  matchIndex duplicate of start; retain identity, start/end, previews, Unicode,
  sources/order, async yield/cancel and input guards.
- dev2 `534ae4226822a3c5b503d0828d92ebb7d7c38c56`: three files,47 lines
  removed. Retire unconsumed CompactMemoryBundle/CompactReplacementFile/
  CompactMemoryRole/CompactMemorySnapshot/ReplacementHistoryInput plus their
  exclusive imports/dependency edges. Cargo.lock changes only compact-service-api
  dependency list; other packages retained. Crate now std-only.
  Actual AutoCompactPolicy/Trigger/DEFAULT and six tests byte-identical.
- dev3 `28282b3d8017bf66db5c45eef6e7ea0f3deb6550`: five files,18+/55-.
  Retire identical NetworkPolicyRequestArgs and pure move constructor/reexports.
  Four production HTTP/SOCKS and five test sites directly construct Request with
  unchanged field expressions/order/clones. Policy evaluation and true
  timestamp/default-source/normalization/approval/runtime boundaries unchanged.

No new tests/abstractions/dependencies/schema/persistence or behavior fixes.
Old public Rust surface retirement risk accepted within workspace; no unknown
external consumer source-compatibility promise. Compact config-types similarly
named real schema and actual compact/history/recovery algorithms untouched.

Validation:

- Search: four focused test files PASS (conversationSearch/conversation/
  Panels/Conversation); output truncation prevented retained case total, not
  fabricated. tsc/Vite3.54s/diff/zero old symbol PASS; no live model/new UI flow.
- Compact API6/config-service auto_compact7 actual tests PASS. Debug app-server
  PASS1m17s; exact symbol/alias/wildcard and minimal manifest/lock diff PASS.
  Logs /tmp/dev2-compact-dto-{api,config,build}.log.
- Network API11/policy7 actual tests PASS, debug app-server/diff/old symbols PASS.
  HTTP/SOCKS constructions compile-covered only, no dynamic proxy integration.
  Logs /tmp/network-request-{api-tests,policy-tests,app-server-build}.log.
- Total31 Rust tests plus four frontend test files; case aggregate unknown.
  Existing warnings retained; Bazel not run, no CLI build or schema workflow.

Before canonical delivery free space4.1GiB after owner builds, near prior ENOSPC
boundary. Idle tracked-clean dev3's exact target/debug/incremental cache (13GiB
apparent) removed, exit0; free15GiB afterwards. No deps/build/release/source/user
assets/other checkout deletion or whole cargo clean. Producer only canonical.

Historical exclusions round13 preserve related context, compact errors/recovery,
and real network input/security boundaries; no new evidence reopens them.

Installed-effective: complete canonical frontend/release producer and deep/strict
signature PASS. Capsule
`sha256:69b09068e1e379d6a968318e84e919816e7b268e495a67c2d3bc24d555499680`,
source `233291eee8740a38596d712fb693b99ba9320f78`.
Full restart resumed /self; control548528 current/selected/directChild agree,
diagnostic absent. Launcher22263 -> payload17071 -> app-server17083.
Installed signature and app-server manifest hash PASS:
`e0a5313e1a37a46ffa5f3651ff44b461428de4133a87f70e3b3d8cac95f8a345`.
All six developer/reviewer full statuses and task/input/abort counts exactly
match baseline captured after final owner acknowledgements.
Evidence /tmp/morpheus-search-compact-network-{capsule,before,after,control}.json.
