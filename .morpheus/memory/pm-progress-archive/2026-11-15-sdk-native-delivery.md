# SDK and native build boundary delivery

Integrated at `b0e51a8a07c86fe3e0fea41e7351ce655e2e21a3`:

- `d685fdf871a4a3bcf54f3652b520c6cfca16bff4`: official Apple archive SDK URL/full SHA256/strip-prefix.
- `a594730c7b3b3a369ca1ebacddb60e36a425b94e`: WebRTC action-owned output paths.
- `201b7b9ed`, `1faef54ee`, `0a11a94f`: command-service and eight missing direct local BUILD packages, including model/tool compile_data. Fixed reviews and exact unconfigured queries passed; no configured/full-closure claim follows.

The official CLTools package26.6 contains SDK26.5. Authentication and initial rejected whole-package SHA1 assumption remain in [acquisition history](2026-11-15-sdk-acquisition.md). A sole empty-cache sysroot query succeeded; report `apple-sdk-cold-query-ca29b4ce4-dev3/REPORT.md`, SHA `80e528e88cfa1c00c643f489cfdbdf3d38818618eafe8f2e9d04dd6df9842c72`.

Four configured/action descriptions succeeded in208s. `apple-sdk-configured-execution-ca29b4ce4-dev3/REPORT.md`, SHA `5469b59a1f77f9bdc800f3949d3657eb2423d631ef2c2615e27ff2a7e3a0f5ec`. Config has one actual Rustc description/47 externs; absent direct cfg does not establish effective cfg because wrapper argfiles were not produced. Multiple configurations never imply one instance.

First native attempt stopped at the32MiB BEP monitor after1181s, not compiler/SDK failure. Raw/BEP and delayed final guards were preserved. Report `apple-sdk-native-execution-ca29b4ce4-dev3/REPORT.md`, SHA `80c344b2fba804bf9986a1278f6d476ef33d0de63127da2bf7598aef5e52b560`.

One incremental continuation completed CoreAudio and failed WebRTC when sandbox247 attempted to write scratch's compile-time sandbox47 path. Report `apple-sdk-native-continuation-ca29b4ce4-dev3/REPORT.md`, SHA `6e727d80b90438a27a7154ffae7d4cd4a1f00a8b54abb9685873bd91972f7a2b`. Real bindings809394B, libclang106732240B, CoreAudio rlib3932800B; exact platform script and Rustc actions passed.

The existing hermetic marker now routes cxx-build debugging output through current OUT_DIR/cxx-target, and the independent webrtc-sys-build prebuilt/lock consumer through current OUT_DIR/livekit_webrtc. Normal Cargo behavior remains. No global scratch, rule, sandbox, TMP, compiler, deployment or feature change.

One repaired WebRTC build succeeded in242.471s. Its runner retained qualified=false because the outer Bazel log lacked nested generated C++ filenames. A separately reviewed, once-executed read-only nm/ar supplement matched a generated symbol in a defined object and identical archive-member bytes. Independent final evidence review PASS accepted actual bridge compilation without rewriting the historical runner result. Report `apple-sdk-webrtc-action-outdir-ca29b4ce4-dev3/REPORT.md`, SHA `77acdc8b8bebe2211c98b11ce1197ed09ab1286879bd45f71a7aa7532c40f467`.

PM independently rehashed all four committed blobs and Git-merged. Locks/GC/history guards and owned-group cleanup passed. No Capsule restart: these are Bazel/dependency patches.

Evidence proves the two public native libraries for the observed aarch64-apple-darwin configuration. Final application link/runtime, other architectures/older OS, exact nested compiler argv and authenticated provenance of upstream's prebuilt WebRTC bundle remain unproven. Only existing TUI may serve a later final-link scope; no invented probe.

The four-crate cfg/extern/AtomicBool-instance/production-ctor investigation remains active and is not completed by this native delivery.
