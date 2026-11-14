# Bazel boundary repairs and evidence

## Delivered

- Retired crate facts: `b4d07a0088a64656dff02f5293092e4734155da0`, merged `cfe8a596223d51da2f43cd0cf3d99b29a6244928`. Generator removed only six obsolete exact-version keys; all other JSON fields and both Cargo locks unchanged. Fixed actual review PASS. Owner and canonical strict config query PASS; canonical 8.413s, lock SHA `042d1953a2de88a95d2e07ee9346dd7334c1483d7917087f71111e59baa90957` unchanged.
- Five API boundaries: `b278964ad1f5e735424390906365254d2ba37965`, merged `41966c08537cccff02ec5fd8c82fa785a3649d16`. Four standard BUILD additions plus memory API default-target correction. Five exact rules and config depth-one query PASS. Canonical depth-one query PASS in 4.136s.
- core-test-support default label: `fc57317a2f9e86163a74171bdb274c33aa20c767`, merged `79df7ede8ee03b7eb7f1ef851ba895226e570dd4`. Public native alias points to existing `:common`; original macro unchanged. Five queries PASS. Canonical actual-label query PASS in 4.123s and returns precisely `:common`.
- app-server collision: `ebd95c01962869edd69f56b3ad482a57eb97db54`, merged `a562d336c2fb2755a9fd08ecccfd8413701d0908`. Explicit binary target mapping preserves library and Cargo environment keys. Ten rule queries PASS; client depth-one query exit7 retains only missing permissions-service/otel-init, without original collision. Canonical library/bin/launcher query PASS in 3.723s.
- otel-init declaration: `1486bfb034a2921e6d8ca2ef71db07625113fc7b`, merged `7a8282d0c7d82face148e6a8a347be10a699c4c8`. One standard BUILD, correct `codex_otel_init` crate identity. Fixed actual review, five exact queries and committed SHA `4fd7e895bdc1cc79b0d51e5ef7342d006fcbcbf0873a2dc7d05d0c5c5b5aff11` verified by PM. Sole source, six dependencies and unit rule connections confirmed.
- approval-service-api declaration: `c5e12b74f35f5d48567efacf1ffdfe1ff3562231`, correct `codex_approval_service_api` identity; three exact queries PASS. Reviewed/committed BUILD SHA `73ae9b24a368c20a977bf42b84c1a8894871c106f75be341727408901c0f56fe` verified by PM.
- permissions-service declaration: `acaaefbd82797436525292d751363be3e98f7a0c`; five exact queries PASS, nine sources, sixteen normal dependencies and twenty unique unit dependencies confirmed. Reviewed/committed BUILD SHA `263c70d480ae651bc85041bb98587e9b9583f24e8d3bae7fc4535fcadce157db` verified by PM.

These last three packages are integrated at `6a2c6292640f4dde5299039de973ee8bd397d3e6`. Canonical client depth-one query exit0/3.674s. Config configured query exit1/3.119s at the next missing tool-types package referenced by model-service-api. MODULE lock unchanged; evidence `three-package-canonical/results.json` and raw logs. No cfg/extern evidence was obtained.

tool-types declaration: `1b15b954ad49b532332ff0893947b695e5bbc605`, merged `60dce006117426a4b8b4a2e8493ce84c8cb413f9`. Fixed actual review and five exact queries PASS; PM verified committed SHA `6cee4c4560761738cc79019797baa59e73fab6ade9b3646447a4e05e03cbffde`. Fourteen sources, four normal dependencies and pretty_assertions dev wiring confirmed. Current `tool_types` identity retained instead of restoring historical obsolete crate name. Evidence `tool-types-build-6a2c62926/REPORT.md`.

Every repair received fixed actual review; PM verified committed hashes and integrated with Git merge. No Rust compilation, test execution, action/output verification or Runtime Capsule delivery occurred for these declaration changes.

## Evidence roots

Under `/Users/bytedance/.morpheus/analysis-artifacts/`:

- `stale-crate-facts-refresh-execution-b3daa4f04-dev3/REPORT.md`; `stale-crate-facts-canonical/result.json`.
- `bazel-five-api-delivery/REPORT.md`; `bazel-five-api-canonical/result.json`.
- `core-test-support-label-cfe8a5962/REPORT.md`; `core-test-support-label-canonical/result.json`.
- `app-server-collision-implementation-cfe8a5962-dev3/REPORT.md`; `app-server-collision-canonical/result.json`.
- `otel-init-build-a562d336c/REPORT.md` and adjacent query results/integrity proofs.
- `approval-service-api-delivery/REPORT.md`; `permissions-service-build-a411774f3-dev3/REPORT.md`; `three-package-canonical/`.
- `test-support-graph-cfe8a5962-dev3/REPORT.md`, final SHA `84d7e28763bb9cb60e6a8eaf0313c27f6cfa42074c07fe4fc3c5c83a792e40ae`.

## Research limits retained

The initial real graph run recorded seven successful exact rules, seven failing depth-one queries and a failing command-service exact rule. Generated feature metadata is separate from actual Rust cfg. Four-crate cfg/extern/configured identity, AtomicBool ownership and production ctor reachability remain unknown.

Body-compression research (`body-compression-policy-cfe8a5962/REPORT.md`) closed the specific minimal implementation brief with NO_ACTION. Default-off behavior, compression-on transport and preparation before signing are real contracts; blanket enabling/removal or policy exceptions do not reconcile them. Existing generated data already discovers zstd/tracing dependencies.

Config configured analysis first stopped on missing host-platform repository under nofetch. A separately reviewed retry removed only nofetch and crossed that prerequisite, then stopped on missing approval-service-api referenced by command-service-api. Original and retry logs remain separate in `config-configured-evidence/`; retry report SHA `244297eac5d19ae810f8aafb4f6ef41ab4cf8c4ab27744756c92521214927271`. Neither attempt obtained cfg/extern evidence. INFO zero processes is not proof of zero repository evaluation.

Remaining 56 feature-policy diagnostics are unresolved; no full graph, CI, compilation or runtime parity claim follows from the delivered repairs.
