# Round120 metrics errors limited NO-GO

Dev2 clean basefc263fcc6, audit/round120-metrics-errors, clean at end.
Owner/fixed reviewer independently agree: removable error/API closure0.
Full history/exclusions checked path/crate/symbol/variant/responsibility.
Round9 counters/timers/summary, Round51 Result ExporterDisabled vs Option,
Statsig visibility, OTLP timeout and retired telemetry wrappers are different
or already excluded closures, not reopened.

Single error.rs enum11 variants and Result alias are publicly reexported;
MetricsResult is only a renamed import, not another authority.
All11 have real producers:

- Four validation errors retain metric name/tag label/value at config/new/client.
- NegativeCounterIncrement preserves name→negative→tags→record failure order.
- ExporterDisabled represents None exporter or absent telemetry client.
- InvalidConfig retains grpc TLS / HTTP configuration diagnostics.
- ExporterBuild preserves SDK construction error source.
- ProviderShutdown preserves force_flush error before shutdown and SDK source.
- RuntimeSnapshotUnavailable is missing reader; RuntimeSnapshotCollect is SDK
  collection failure with source. Neither means empty summary.

No local From implementation; explicit map_err adapts SDK failures, ? propagates
same Result, OtelProvider::from uses standard Box<dyn Error> conversion.
Session telemetry and timer Drop log Display, while public timer/shutdown/
snapshot Result and initialization propagate errors. App-server initialization
wraps Display as InvalidData before telemetry installation; local reset/summary/
Drop ignore policies do not make lower-level errors or source redundant.
Three source variants retain original SDK chains; other variants default None.

Real test wiring includes validation5 typed checks, snapshot2 success, timing2,
send5, manager metrics3, runtime summary/HTTP loopback and inline tags2.
No evidence of full empty-input/disabled/config/build/shutdown/reader-failure
and source-chain coverage. Inventory is not execution or recovery E2E PASS.

No edits, Rust/Cargo/fmt/tests/build/cache/hydrate, commit or Capsule.
No new helper/dependency/schema/state, no measurable complexity reduction.
Only new producer retirement evidence justifies reopening a corresponding narrow
closure; preserve typed fields/Display/source/failure order with suitable tests.
Not whole OTEL, every public method or recovery lifecycle audit.
Evidence /tmp/round120-dev2-{history,complete-symbols}.txt.
