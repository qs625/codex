# R239 borrowed validated edit data URL

Dev2/fixed reviewer, base12aedb235; ownerab979642e2a31a1db2d339a9cc0b2c80c2f7bfaf,
Git mergeca9d21ddf. Only image_generation_client.rs +39/-4: private struct lifetime,
data_url &str, validator return lifetime/as_str plus one literal first-error test.
Body signatures/implementations, provider selection and retry body.clone unchanged.
Bytes/MIME stay owned. Input slice lives through synchronous constructors, JSON
still creates necessary owned strings and multipart returns owned bytes. No new
borrow crosses await; no zero-copy JSON claim.

Empty→URL prefix→base64→actual image decode/cache→MIME→accepted format sequence
unchanged, Result collect validates all inputs before constructing either body.
Added five literal first-error cases run against both constructors including valid
prefix then bad input; original7 tests untouched. Accept std intermediate URL
Clone/Drop/OOM retirement, not arbitrary allocation/identity/Drop equivalence.
Complete history/exclusions and original image/MIME/JSON fixes checked; request/
EndpointSession/retry/serialization ownership contracts not reopened.

Fixed actual product/tests/proof PASS; script evidence gaps (effective CARGO_HOME,
inherited flags/config) fixed and same reviewer passed before execution.
First fmt1/script1 only old debts; tests/debug not started, attempt1 preserved.
Reviewed exactbase formatting comparator then passed: base/current fmt1,8 complete
old-debt reports equal after header-only normalization, target no diff.
full_file_fmt_pass=false. No other formatting debt repaired.
First focused8PASS/214filtered, countgate0, appdebug0 Finished39.90s, final script0.
Ordinary shell records absolute nested tools/RUSTC/wrappers/config/flags/env/
source+binary hashes/argv/log/exits; no PGID/resource/RSS guard.
No A/B/harness/broad suite/clean/hydrate/release/restart. Local fixture tests are
not actual image service/provider/recovery E2E or quantified performance.

Final reviewed/tested/committed source:
9aabca7e9598fcefef04bc410ac45229e197e87e7182dd9ade78c3e8c6281cc2.
PM read full actual diff/proof/raw results/format report; before merge verified24
manifest entries size/SHA and committed reviewed source, no extra validation.
Evidence /Users/bytedance/.morpheus/analysis-artifacts/round239-edit-image-url-borrow,
original /tmp/round239-edit-image-url-borrow retained. Manifest SHA:
de1198f75d590c92ea69a4b02f7756218347b95cfe8196b8f9c1bea64b1fd2d8.
Cargo released. Low-risk pending_capsule_delivery; installed3f9224d1/source0a25dd5f4
unchanged. No migration, owner/reviewer Done.
