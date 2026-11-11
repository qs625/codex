# R220 plugin root ownership

Superseding delivery: installed-effective R222, d38abed9/source11b215bc9.

Dev3 commit `470f5b6e676ed4e899c9c273a335dbf17463fb9e`, Git merged.
One loader.rs +13/-13: same active Option yields Copy presence then moves root
into LoadedPlugin; after original disabled/id/not-installed gates borrow that
root across unchanged disjoint field writes and skills/MCP/apps/hooks awaits.
No active store requery, fallback change, new helper/state/API or read-order change.
Root original capacity transfer and temporary std path Drop/OOM costs accepted,
not arbitrary observation equivalence or retained-memory reduction.
R216B was only unpromoted; full historical gate preserves R6/24/149/183 domains.

Fixed discovery/harness-runner/product/final cleanup review PASS.
PM checked final committed source SHA256
`3e5e338c7b9d4b021f2a97f24ada6674d9178718bbb40182a71b829923fe8f03`
and complete diff. Fixture isolation gap fixed/reviewed before execution;
no failed Rust phase. Temporary untracked example removed after validation.

Actual public load_plugins_from_layer_stack A/B14×32=448 samples per side;
complete typed LoadedPlugin oracle, actual debug/rootbytes/WARN events and
input stack/config/store-path retained checks passed. Independent14warmups and
14WARN passes outside reported measurements. PM checked all pairs and group
stability, effective compiler/recorded env/cwd/argv and nonproduct hash equality.
Ten active-root cases each save1alloc, requested89/90/90/81/92/93/83/82/92/311bytes.
Four invalid/missing controls zero; all zeroed/realloc fields zero difference.
Per-future-poll TLS RAII turns off on Pending, current-thread runtime only;
blocking FS workers excluded. No dealloc measured, no free/CPU/IO/RSS/online
frequency/latency claim. Public outcome only exposes borrowed roots: capacity
unmeasured/null, never cloned as substitute.

Five exact existing default/explicit-components/disabled/invalid-key/hooks tests
each1PASS217filtered and appdebug PASS; all8phase child/runner0 guard/errornull
independently checked. Temporary oracle not permanent cancellation/permissions/
network/recovery E2E. No new cancellation framework or whole-suite claim.

PM verified72 persistent files against original size/SHA and bytes:
`/Users/bytedance/.morpheus/analysis-artifacts/round220-plugin-root-borrow`.
Adjacent archive-manifest holds full paths/hashes; includes fixture evidence,
8phase logs/pre/meta/launch, harness/runner/source/commit and comparison.
Status merged_pending_capsule_delivery with R219; installed remains
c29238f7/source1833fc821.
