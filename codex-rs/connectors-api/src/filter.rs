use std::collections::HashSet;

use crate::AppInfo;

const DISALLOWED_CONNECTOR_IDS: &[&str] = &[
    "asdk_app_6938a94a61d881918ef32cb999ff937c",
    "connector_2b0a9009c9c64bf9933a3dae3f2b1254",
    "connector_3f8d1a79f27c4c7ba1a897ab13bf37dc",
    "connector_68de829bf7648191acd70a907364c67c",
    "connector_68e004f14af881919eb50893d3d9f523",
    "connector_69272cb413a081919685ec3c88d1744e",
];
const FIRST_PARTY_CHAT_DISALLOWED_CONNECTOR_IDS: &[&str] =
    &["connector_0f9c9d4592e54d0a9a12b3f44a1e2010"];

pub fn filter_disallowed_connectors(
    connectors: Vec<AppInfo>,
    originator_value: &str,
) -> Vec<AppInfo> {
    connectors
        .into_iter()
        .filter(|connector| {
            is_connector_id_allowed(connector.id.as_str(), originator_value)
        })
        .collect()
}

fn is_first_party_chat_originator(originator_value: &str) -> bool {
    originator_value == "codex_atlas" || originator_value == "codex_chatgpt_desktop"
}

pub fn is_connector_id_allowed(connector_id: &str, originator_value: &str) -> bool {
    let disallowed_connector_ids = if is_first_party_chat_originator(originator_value) {
        FIRST_PARTY_CHAT_DISALLOWED_CONNECTOR_IDS
    } else {
        DISALLOWED_CONNECTOR_IDS
    };

    !disallowed_connector_ids.contains(&connector_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::connector_install_url;
    use pretty_assertions::assert_eq;

    fn app(id: &str) -> AppInfo {
        AppInfo {
            id: id.to_string(),
            name: id.to_string(),
            description: None,
            logo_url: None,
            logo_url_dark: None,
            distribution_channel: None,
            install_url: None,
            branding: None,
            app_metadata: None,
            labels: None,
            is_accessible: false,
            is_enabled: true,
        }
    }

    fn named_app(id: &str, name: &str) -> AppInfo {
        AppInfo {
            id: id.to_string(),
            name: name.to_string(),
            install_url: Some(connector_install_url(name, id)),
            ..app(id)
        }
    }

    #[test]
    fn connector_id_policy_preserves_originator_specific_restrictions() {
        for (id, ordinary_allowed, first_party_allowed) in [
            ("alpha", true, true),
            ("asdk_app_6938a94a61d881918ef32cb999ff937c", false, true),
            ("connector_2b0a9009c9c64bf9933a3dae3f2b1254", false, true),
            ("connector_3f8d1a79f27c4c7ba1a897ab13bf37dc", false, true),
            ("connector_68de829bf7648191acd70a907364c67c", false, true),
            ("connector_68e004f14af881919eb50893d3d9f523", false, true),
            ("connector_69272cb413a081919685ec3c88d1744e", false, true),
            ("connector_0f9c9d4592e54d0a9a12b3f44a1e2010", true, false),
        ] {
            for (originator, expected) in [
                ("codex_cli", ordinary_allowed),
                ("codex_atlas", first_party_allowed),
                ("codex_chatgpt_desktop", first_party_allowed),
                ("CODEX_ATLAS", ordinary_allowed),
            ] {
                assert_eq!(is_connector_id_allowed(id, originator), expected);
            }
        }
    }

    #[test]
    fn filter_disallowed_connectors_allows_non_disallowed_connectors() {
        let filtered =
            filter_disallowed_connectors(vec![app("asdk_app_hidden"), app("alpha")], "codex_cli");
        assert_eq!(filtered, vec![app("asdk_app_hidden"), app("alpha")]);
    }

    #[test]
    fn filter_disallowed_connectors_allows_openai_prefix() {
        let filtered = filter_disallowed_connectors(
            vec![
                app("connector_openai_foo"),
                app("connector_openai_bar"),
                app("gamma"),
            ],
            "codex_cli",
        );
        assert_eq!(
            filtered,
            vec![
                app("connector_openai_foo"),
                app("connector_openai_bar"),
                app("gamma")
            ]
        );
    }

    #[test]
    fn filter_disallowed_connectors_filters_disallowed_connector_ids() {
        let filtered = filter_disallowed_connectors(
            vec![
                app("asdk_app_6938a94a61d881918ef32cb999ff937c"),
                app("connector_3f8d1a79f27c4c7ba1a897ab13bf37dc"),
                app("delta"),
            ],
            "codex_cli",
        );
        assert_eq!(filtered, vec![app("delta")]);
    }

    #[test]
    fn first_party_chat_originator_filters_target_connector_ids() {
        let filtered = filter_disallowed_connectors(
            vec![
                app("connector_openai_foo"),
                app("asdk_app_6938a94a61d881918ef32cb999ff937c"),
                app("connector_0f9c9d4592e54d0a9a12b3f44a1e2010"),
            ],
            "codex_atlas",
        );
        assert_eq!(
            filtered,
            vec![
                app("connector_openai_foo"),
                app("asdk_app_6938a94a61d881918ef32cb999ff937c")
            ]
        );
    }

        }
