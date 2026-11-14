# SDK acquisition investigation

Current artifact is not accepted and no SDK pin has changed. This archive records completed evidence, not permission for further execution.

All paths below are under `/Users/bytedance/.morpheus/analysis-artifacts/`.

## Original blocker and metadata

- `macos-sdk-blocker-60dce0061-dev3/REPORT.md`, fixed final PASS, SHA `43d14fb0d47901d174ca749226cd8b001bebb4357187db9630863c8f496e4a9d`.
- Pinned SDK26.4 URL returned HTTP403 before extraction. Exact LLVM extension has no local SDK mode. Installed SDK15.4/26.5 are not the pinned archive.
- `apple-sdk-metadata-60dce0061-dev3/REPORT.md`, fixed final PASS, SHA `88ff6e1d1e251c3bfd1cf5ec005fefff9ec3d745a68a2780e3fa628a94520725`.
- Two Apple metadata GETs succeeded. Catalog product140-17812 and English distribution identify Xcode26.6; candidate NMOS archive has declared61622368 bytes. Old pin absent from this catalog does not prove permanent retirement.

## Download and independent signature

- `apple-sdk-artifact-140-17812-dev3/REPORT.md`, fixed failure-evidence PASS, SHA `791ca56d1ee8d880bbad676b4db1b9ecfded64bdd48ace370ca8c64af37742b4`.
- One official GET: HTTP200,61622368 complete bytes, no redirect/retry. Full SHA1 `083384e9fbc228753e1007710021d9d4a5f65f50` differs from catalog Digest `3994b1aa793317dac60a9170063edf737204e3fc`.
- Full SHA256 `debe353b27a13cd678b26ab216a040acf07b62c0639d8ac522df4ca07d121eb2`. This self-measured value is not an independent publisher checksum.
- Download stopped at the tested digest gate. No combined verify, extraction or pin patch occurred. The unexecuted combined verify script's process cleanup P2 was not waived.
- `apple-sdk-signature-diagnostic-140-17812-dev3/REPORT.md`, fixed final PASS, SHA `0479c15f212984d1f347da62112b7566456a5bb7d8aca3a3397eb147b32f4dc1`.
- Separately authorized system pkgutil signature check exit0/0.864s reports `signed Apple Software`, chain Software Update → Apple Software Update Certification Authority → Apple Root CA. Original size/hash/inode/mode unchanged; magic is XAR. This alone does not establish full Payload coverage or SDK product identity.

## Digest and coverage limits

- `apple-sdk-digest-semantics/REPORT.md`, fixed evidence PASS, SHA `94afb3af415d64d4adc8d9ca399dbb7b7bb078cefc1626c4977306ccc699fd9e`.
- Catalog Digest's object/algorithm/range remain unknown. Forty hex characters did not establish normative full-file SHA1. Limited prefix hashes and pkm hash comparisons are experiments, not field semantics. Official API rate-limit responses do not prove source repositories absent.
- `pkg-signature-coverage-local-readonly-report.md`, fixed static review, SHA `e55ac2371d5fcbb9dc814424ecb4b4a4f796667070f50268f05cd7574037e4c8`. Local man/header evidence cannot establish exact installed pkgutil/XAR implementation behavior.
- Required next evidence: actual signature-to-TOC binding, explicitly typed member checksum/range checks, and authenticated product identity. Header/padding/trailing bytes must not be assumed covered, but irrelevant padding need not be treated as SDK semantics.

## Qualification scope

`sdk26-6-compatibility-60dce0061-dev2-report.md`, corrected fixed review PASS, SHA `7b8c3a83b8be8e51a7b15bbe58026c88b61513f2da94d9e87d405386b6f57e5d`.

SDK version differs from deployment minimum; preserve current compiler, architecture, minimum OS, frameworks and native patches. Fetch/analysis cannot prove native compatibility. Genuine qualification needs actual coreaudio bindgen/generated Rust, WebRTC bridge compilation and a smallest real native-symbol consumer link, combining overlap rather than defaulting to a full App build. Other architectures and older-OS runtime remain separate unknowns.

No source/runtime changes, SDK installation, Runtime Capsule or restart have occurred in these investigations. All original evidence and GC protection remain retained.
