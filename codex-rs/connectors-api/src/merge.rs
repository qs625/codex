use std::collections::HashMap;
use std::collections::HashSet;

use crate::AppInfo;
use crate::metadata::connector_install_url;
use crate::metadata::sort_connectors_by_accessibility_and_name;

pub fn merge_connectors(
    connectors: Vec<AppInfo>,
    accessible_connectors: Vec<AppInfo>,
) -> Vec<AppInfo> {
    let mut merged: HashMap<String, AppInfo> = connectors
        .into_iter()
        .map(|mut connector| {
            connector.is_accessible = false;
            (connector.id.clone(), connector)
        })
        .collect();

    for mut connector in accessible_connectors {
        connector.is_accessible = true;
        if let Some(existing) = merged.get_mut(&connector.id) {
            existing.is_accessible = true;
            if existing.name == existing.id && connector.name != connector.id {
                existing.name = connector.name;
            }
            if existing.description.is_none() {
                existing.description = connector.description;
            }
            if existing.logo_url.is_none() {
                existing.logo_url = connector.logo_url;
            }
            if existing.logo_url_dark.is_none() {
                existing.logo_url_dark = connector.logo_url_dark;
            }
            if existing.distribution_channel.is_none() {
                existing.distribution_channel = connector.distribution_channel;
            }
        } else {
            merged.insert(connector.id.clone(), connector);
        }
    }

    let mut merged = merged.into_values().collect::<Vec<_>>();
    for connector in &mut merged {
        if connector.install_url.is_none() {
            connector.install_url = Some(connector_install_url(&connector.name, &connector.id));
        }
    }
    sort_connectors_by_accessibility_and_name(&mut merged);
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::connector_mention_slug;
    use pretty_assertions::assert_eq;

    fn google_calendar_accessible_connector() -> AppInfo {
        AppInfo {
            id: "calendar".to_string(),
            name: "Google Calendar".to_string(),
            description: Some("Plan events".to_string()),
            logo_url: Some("https://example.com/logo.png".to_string()),
            logo_url_dark: Some("https://example.com/logo-dark.png".to_string()),
            distribution_channel: Some("workspace".to_string()),
            branding: None,
            app_metadata: None,
            labels: None,
            install_url: None,
            is_accessible: true,
            is_enabled: true,
        }
    }

    #[test]
    fn merge_connectors_replaces_placeholder_name_with_accessible_name() {
        let placeholder = AppInfo {
            id: "calendar".to_string(),
            name: "calendar".to_string(),
            description: None,
            logo_url: None,
            logo_url_dark: None,
            distribution_channel: None,
            branding: None,
            app_metadata: None,
            labels: None,
            install_url: Some(connector_install_url("calendar", "calendar")),
            is_accessible: false,
            is_enabled: true,
        };
        let accessible = google_calendar_accessible_connector();

        let merged = merge_connectors(vec![placeholder], vec![accessible]);

        assert_eq!(
            merged,
            vec![AppInfo {
                id: "calendar".to_string(),
                name: "Google Calendar".to_string(),
                description: Some("Plan events".to_string()),
                logo_url: Some("https://example.com/logo.png".to_string()),
                logo_url_dark: Some("https://example.com/logo-dark.png".to_string()),
                distribution_channel: Some("workspace".to_string()),
                branding: None,
                app_metadata: None,
                labels: None,
                install_url: Some(connector_install_url("calendar", "calendar")),
                is_accessible: true,
                is_enabled: true,
            }]
        );
        assert_eq!(connector_mention_slug(&merged[0]), "google-calendar");
    }
}
