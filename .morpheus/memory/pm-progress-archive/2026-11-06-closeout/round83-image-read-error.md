# Round83: unused image Read error capability

GO after owner and fixed reviewer independent audit; PM accepts source-breaking
retirement through both root and public error module paths. No external Rust
compatibility claim. Full archive and exclusions had no prior closure NO-GO.

ImageProcessingError::Read had no producer, alias, hidden/non-Rust consumer or
implicit From (source attribute only). Only definition and model-input match
alternative existed. load_for_prompt_bytes receives caller Vec; actual producers
are decode_error, DecodeMemory and Encode. Real file I/O remains model-input
std::fs::read → local_image_error_placeholder, and tool-service sandbox read_file
errors; image-generation client consumes decoded data URL bytes.

Commit98fa737d65518174cc9fc6e028ff589b1942671b merged via Git into main.
Exactly two files +1/-7 net-6: error.rs removes6-line variant and model-input
removes sole alternative. PathBuf still serves Decode. All other source fields,
Decode classification/order, formats, placeholders, cache lock/poison and
provider/recovery semantics unchanged; no helper, dependency or test added.

Fixed reviewer actual-diff Final PASS preceded all Rust commands; no later
source edits. No formatting run. CARGO_INCREMENTAL=0 sequential:
- codex-utils-image --lib tests::: 7 passed,0 filtered.
- codex-model-input --lib tests::local_image_:3 passed,5 filtered.
- app-server debug build PASS44.43s.

Existing processing tests include original/resize/invalid/dimensions/content
updates. Three input tests cover real missing-file/non-image/unsupported
placeholders. These do not prove all formats, concurrency or provider recovery
E2E; missing-file test never exercised the retired dead variant.
Logs /tmp/round83-dev2-{image,model-input,app-server}.log.
Disk23.55→21.67GiB,2-second10GiB stop monitor untriggered; no hydrate/cache.
Diff check PASS, owner clean/idle. Stable architecture rule recorded; no new
user preference or agent rule needed.

Low-risk pending_capsule_delivery. Installed remains e51c18a8/source27f4de721,
which predates this source; do not claim installed-effective.

Round84 completed full build/restart/installed verification: release4155012e,
source da4b78f6f includes this commit; manifest/signature/hash/process checks
PASS and six full Done snapshots unchanged. Pending cleared, installed-effective.
See round84-capsule-delivery.md for complete delivery evidence.
