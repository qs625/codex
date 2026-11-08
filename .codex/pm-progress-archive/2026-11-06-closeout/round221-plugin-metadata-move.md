# R221 manifest metadata ownership

Superseding delivery: installed-effective R222, d38abed9/source11b215bc9.

Dev3 `a753d4bc9a5bea83e0e63e140f1d64c3d4be58c0`, Git merged.
Only loader.rs +2/-2: move fallback manifest.name and manifest.description into
LoadedPlugin. Original display trim/filter/to_string/or_else retained, no helper/
API/state, root/paths/IO/await/diagnostic changes. Partial field moves leave paths
borrowed through original component loads. Displayhit unused name now drops
with closure expression; explicitly accepted std Drop/OOM/capacity/address cost,
not claimed as allocation saving. Raw-description None/Some-empty preserved;
parser empty raw name still falls back to directory name.
Full history gate preserves R6/24/149/183/207/215/220 and distinct R42 UI summary.

Fixed discovery/actual harness-runner/product/final cleanup PASS.
PM checked actual+committed diff and source SHA256
`cd75f8a0851e446f09cd59db18773814397e104a3c4bec996d56df6b0aa959e8`.
Actual public load A/B30×32=960 each; full typed oracle, actual debug/rootbytes/
WARN/metadata ledger and input-retained comparisons all equal and stable.
PM independently checked all pairs, counts and effective compiler/recorded env/
cwd/argv/nonproduct hash equality.

19benefit/11zero cases. Eight name-only save1alloc and8/3072/10/5/5/8/8/8bytes;
two description-only1alloc18/6144bytes; two new combined2alloc9216/19bytes;
seven ordinary paths2alloc13bytes. Seven early returns, two displayhit and two
None/empty-description-hit controls zero. Zeroed/realloc and bytes zero delta.
Ledger explains expected field selection, not proof of allocation capacity.
Per-poll current-thread TLS RAII excludes blocking FS/scheduler/collector;
no dealloc/free/CPU/IO/RSS/retained/online frequency/latency claim. Capacity null,
not measured via clone. Independent30warmups/30WARN passes outside raw samples.

Seven exact existing tests each1PASS217filtered; appdebug PASS; all10phase
child/runner0 guard/errornull independently checked. No failed Rust/guard phase.
Temporary example removed same bytes; no post-cleanup Rust rerun or fmt claim.
Temporary oracle not permanent cancellation/permissions/recovery E2E.
PM verified98 persistent files and original path/size/SHA/bytes at
`/Users/bytedance/.morpheus/analysis-artifacts/round221-plugin-metadata-move`.
Adjacent manifest SHA4cd0e4b1c6efc773efe44cb5c210206d9b13052e90a1698e9c80a027194489d9.
Merged pending complete R219–R221 Capsule.
