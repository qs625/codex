use std::error::Error;
use std::path::Path;

use transport_client_identity::originator;
use config_types::OtelConfig;
use config_types::OtelExporterKind as Kind;
use config_types::OtelHttpProtocol as Protocol;
use otel::OtelExporter;
use otel::OtelHttpProtocol;
use otel::OtelProvider;
use otel::OtelSettings;
use otel::OtelTlsConfig as OtelTlsSettings;

/// Lightweight view of the application configuration needed to initialize OTEL.
///
/// Callers should project their full runtime config into this type instead of
/// making OTEL initialization depend on the core session runtime crate.
pub struct OtelProviderConfig<'a> {
    pub codex_home: &'a Path,
    pub otel: &'a OtelConfig,
    pub analytics_enabled: Option<bool>,
    pub runtime_metrics_enabled: bool,
}

/// Build an OpenTelemetry provider from a lightweight config view.
///
/// Returns `None` when OTEL export is disabled.
pub fn build_provider(
    config: OtelProviderConfig<'_>,
    service_version: &str,
    service_name_override: Option<&str>,
    default_analytics_enabled: bool,
) -> Result<Option<OtelProvider>, Box<dyn Error>> {
    let to_otel_exporter = |kind: &Kind| match kind {
        Kind::None => OtelExporter::None,
        Kind::Statsig => OtelExporter::Statsig,
        Kind::OtlpHttp {
            endpoint,
            headers,
            protocol,
            tls,
        } => {
            let protocol = match protocol {
                Protocol::Json => OtelHttpProtocol::Json,
                Protocol::Binary => OtelHttpProtocol::Binary,
            };

            OtelExporter::OtlpHttp {
                endpoint: endpoint.clone(),
                headers: headers
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect(),
                protocol,
                tls: tls.as_ref().map(|config| OtelTlsSettings {
                    ca_certificate: config.ca_certificate.clone(),
                    client_certificate: config.client_certificate.clone(),
                    client_private_key: config.client_private_key.clone(),
                }),
            }
        }
        Kind::OtlpGrpc {
            endpoint,
            headers,
            tls,
        } => OtelExporter::OtlpGrpc {
            endpoint: endpoint.clone(),
            headers: headers
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
            tls: tls.as_ref().map(|config| OtelTlsSettings {
                ca_certificate: config.ca_certificate.clone(),
                client_certificate: config.client_certificate.clone(),
                client_private_key: config.client_private_key.clone(),
            }),
        },
    };

    let exporter = to_otel_exporter(&config.otel.exporter);
    let trace_exporter = to_otel_exporter(&config.otel.trace_exporter);
    let metrics_exporter = if config
        .analytics_enabled
        .unwrap_or(default_analytics_enabled)
    {
        to_otel_exporter(&config.otel.metrics_exporter)
    } else {
        OtelExporter::None
    };

    let originator = originator();
    let service_name = service_name_override.unwrap_or(originator.value.as_str());

    OtelProvider::from(&OtelSettings {
        service_name: service_name.to_string(),
        service_version: service_version.to_string(),
        codex_home: config.codex_home.to_path_buf(),
        environment: config.otel.environment.to_string(),
        exporter,
        trace_exporter,
        metrics_exporter,
        runtime_metrics: config.runtime_metrics_enabled,
        span_attributes: config.otel.span_attributes.clone(),
        tracestate: config.otel.tracestate.clone(),
    })
}

/// Filter predicate for exporting only Codex-owned events via OTEL.
///
/// Keeps events that originated from the `codex_otel` module.
///
/// Retained deliberately: `app-server-client`'s `legacy_core::otel_init`
/// facade glob-re-exports this crate, so removing it would narrow that public
/// compatibility surface even though no in-repo caller remains.
pub fn codex_export_filter(meta: &tracing::Metadata<'_>) -> bool {
    meta.target().starts_with("codex_otel")
}

pub fn record_process_start(otel: Option<&OtelProvider>, originator: &str) {
    let Some(metrics) = otel.and_then(OtelProvider::metrics) else {
        return;
    };
    let _ = otel::record_process_start_once(metrics, originator);
}

pub fn install_sqlite_telemetry(otel: Option<&OtelProvider>, originator: &str) {
    let Some(metrics) = otel.and_then(OtelProvider::metrics) else {
        return;
    };
    let telemetry =
        rollout::sqlite_telemetry_recorder(std::sync::Arc::new(metrics.clone()), originator);
    let _ = state::install_process_db_telemetry(telemetry);
}
