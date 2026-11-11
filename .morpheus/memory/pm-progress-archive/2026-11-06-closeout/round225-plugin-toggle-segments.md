# R225 borrowed toggle path segments

Owner dev3 / fixed reviewer, base515ff5d14. Commit4cf8ccd9a, Git merge9dba8c498.
Only plugin-service/src/toggles.rs +105/-12: retire owned segment Vec, borrow four
split next values for exact1/2/3 arity, preserve final owned BTreeMap keys.
Root entries still clone keys. Public signature, is_boolean/as_bool, rawdot,
empty IDs, Unicode/case/whitespace, JsonValue shapes and last-valid-write remain.
No helper/API/schema/state or PluginId filtering. Standard temporary scan/Drop/OOM
cost retired; no arbitrary allocator/iterator observational equivalence claimed.

Two real config_processor callers gather before write/batch await, emit only
after successful write, then batch optionally reloads. Emit retains BTree order,
PluginId parse skip, metadata await and analytics. No changes there.
Full exclusions/archive gate found no complete NO-GO for this closure.
Prior config getter/reload, OTEL, prompt/source and adapter boundaries not reopened.

Original2tests unchanged; new single test12literal rows covers exact arity,
empty fourth/trailing/consecutive/empty ID, Unicode, invalid value shapes,
root dotted keys and interleaved last-valid-write with invalid later edits.
Actual product/tests/runner PASS, formatting then fixed formatting increment PASS,
final bytes first and only3tests PASS/216filtered, debug Finished39.47s.
Formal format/tests/debug child0/runner0/guard/error null. Stable1.97.1 absolute
nested compiler; tests/build182 source/config hashes and build env match.
Warnings preserved. No A/B, allocator, broad suite, clean/hydrate or owner release.
Unit/debug is not telemetry/persistence/permissions/cancel/recovery E2E.

Final reviewed/committed SHA:
03422218129a8e7298007237d16980850230359e89c8e14e2663b81fa3d151c6.
Runner b8f0ed47f7ef1dd4b50b355e6522de78fe4b5042abe612274f1ee02d3a9a8d60.
PM read actual diff and callers, checked formal exits and all25 source/archive
path-size-SHA entries. Same-byte commit needs no metadata re-review.
Evidence /Users/bytedance/.morpheus/analysis-artifacts/round225-plugin-toggle-segments;
sidecar .archive-manifest.json SHA573f26ffa1dc6ea02b4ced2ed4be51011c14761923f2026f12287a851fc07a42.
Cargo released; low-risk pending complete R226 Capsule with R223.
