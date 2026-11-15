# SDK acquisition investigation

The retained artifact is now accepted only as input for SDK layout validation; no SDK pin has changed. This archive records evidence and the explicit PM decision, not permission for unlisted execution.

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

## XAR source and actual TOC

`apple-xar-source/REPORT.md`, fixed mechanism review GO, SHA `ddd2f3747653f429da9e5bac5c75e2e0ba17c74f53702537842c2d8ac10d7dac`: six official raw source snapshots/129658 bytes support compressed-TOC digest as the signature callback input. Snapshots do not bind installed pkgutil implementation; opening or copying signed data alone does not establish trust.

Actual single TOC diagnostic in `apple-sdk-toc-diagnostic-140-17812-dev3/` exited0/30.713s with input guards:

- XAR header28 bytes; compressed TOC file range `[28,3805)` inflates3777→6885 bytes; heap starts3805.
- Stored SHA1 at absolute3805/20 bytes equals SHA1 of that exact compressed TOC and catalog Digest: `3994b1aa793317dac60a9170063edf737204e3fc`.
- Signature: RSA heap20/absolute3825/256 bytes, not yet cryptographically verified by this diagnostic.
- Payload `[4081,56074585)`, Bom `[56074585,61622059)` and PackageInfo `[61622059,61622348)` each match their explicitly declared archived SHA1.
- No member decoding, PackageInfo identity or SDK layout was inspected. Last20 file bytes were not assigned semantics.

PM explicitly defined acceptance for this artifact: existing trusted native Apple chain plus independent RSA signature binding to the same compressed TOC/leaf certificate fingerprint, catalog/stored/computed TOC equality, all three member archived checksums, and authenticated PackageInfo product identity. Generic catalog schema remains unknown; an unproven whole-package SHA1 assumption is not a normative publisher contract. Original failed hypothesis test remains preserved.

That chain subsequently completed: `apple-sdk-auth-binding-140-17812-dev3/REPORT.md`, fixed final evidence review PASS, SHA `366f685109a856504a5b5b3c8b6075adb1cd62930cbf21eb2622f2cc1c0c457c`.

- `/usr/bin/openssl dgst -sha1 ... -sigopt rsa_padding_mode:pkcs1 toc.zlib` returned0/`Verified OK`.
- Embedded leaf DER SHA256 `e074d204ac2498e9dc904a7bc7ced8464119b79d05668028920583b1e896ebb4` matches the trusted native Software Update leaf.
- Authenticated PackageInfo identifier `com.apple.pkg.CLTools_SDK_macOS_NMOS` and version `26.6.0.0.1781586415` match the official distribution. Neither metadata supplies install-location; no invented expected location was required.
- Total31.224s, guards/cleanup PASS; PM read original results and independently rehashed leaf and TOC.

PM acceptance of archive SHA256 `debe353b27a13cd678b26ab216a040acf07b62c0639d8ac522df4ca07d121eb2` is now effective only for SDK layout validation, without claiming native compatibility or permission to merge a pin change. Historical `accepted=false` result files were not rewritten.

## Actual SDK layout

First native payload listing succeeded but its assumed26.6-directory gate failed before expansion. Listing49735lines/6168968bytes, SHA256 `1b297c6a6713aa44cd9958e59d82a5169e0f4cb434a312daa52d67f934e35929`, actually contains MacOSX26.5.sdk. Delayed post guards subsequently matched before; that is explicitly a delayed observation, not an original finally guarantee.

Separately authorized previously unexecuted expand-full succeeded once in50.474s, with complete before/after artifact/source/GC guards, no signals or cleanup residue. `apple-sdk-layout-expand-140-17812-dev3/` retains results and inventory:

- Real strip prefix `Payload/Library/Developer/CommandLineTools/SDKs/MacOSX26.5.sdk`.
- SDKSettings Version26.5/CanonicalName macosx26.5; CLTools package/distribution version remains26.6.
- MacOSX26.sdk is a symlink to MacOSX26.5.sdk.
- Expanded49738entries/logical771451635bytes/allocated846266368bytes, within2GiB.
- Of36 requested frameworks,33 have top-level directories/Headers/same-name TBD. FontServices lacks that top-level form; CoreAudioTypes/Kernel have headers but lack same-name top-level TBD. This structural predicate is not automatically a materialization or native compatibility requirement; existing rule semantics must be checked.
- macosx SupportedTargets list x86_64/x86_64h/arm64/arm64e; SDK min10.13/default26.5/max26.5.99. These SDK metadata values do not authorize changing the build's deployment minimum.

No pin has been applied or native code compiled at this stage.
