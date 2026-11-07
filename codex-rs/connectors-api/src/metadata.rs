use crate::AppInfo;

pub fn connector_display_label(connector: &AppInfo) -> String {
    connector.name.clone()
}

pub fn connector_mention_slug(connector: &AppInfo) -> String {
    crate::connector_name_slug(&connector.name)
}

pub fn connector_install_url(name: &str, connector_id: &str) -> String {
    crate::connector_install_url(name, connector_id)
}

pub fn sanitize_name(name: &str) -> String {
    crate::connector_name_slug(name).replace("-", "_")
}

pub(crate) fn sort_connectors_by_accessibility_and_name(connectors: &mut [AppInfo]) {
    connectors.sort_by(|left, right| {
        right
            .is_accessible
            .cmp(&left.is_accessible)
            .then_with(|| left.name.cmp(&right.name))
            .then_with(|| left.id.cmp(&right.id))
    });
}

#[cfg(test)]
mod tests {
    use super::connector_display_label;
    use super::connector_mention_slug;
    use super::sanitize_name;
    use crate::AppInfo;
    use pretty_assertions::assert_eq;

    fn connector(name: &str) -> AppInfo {
        AppInfo {
            id: "fixture".to_string(),
            name: name.to_string(),
            description: None,
            logo_url: None,
            logo_url_dark: None,
            distribution_channel: None,
            branding: None,
            app_metadata: None,
            labels: None,
            install_url: None,
            is_accessible: true,
            is_enabled: true,
            plugin_display_names: Vec::new(),
        }
    }

    #[test]
    fn mention_slug_preserves_name_boundaries() {
        let large_name = "A".repeat(65_536);
        let large_slug = "a".repeat(65_536);
        for (name, expected) in [
            ("", "app"),
            ("Google Calendar A0", "google-calendar-a0"),
            ("É💡中 A", "a"),
            ("É💡", "app"),
            (" .A--B__C! ", "a--b--c"),
            (" .. ", "app"),
            (large_name.as_str(), large_slug.as_str()),
        ] {
            assert_eq!(connector_mention_slug(&connector(name)), expected);
        }
    }

    #[test]
    fn display_label_is_owned_and_preserves_name() {
        let input = connector(" Google Calendar ");
        let mut label = connector_display_label(&input);
        assert_eq!(label, " Google Calendar ");
        label.clear();
        label.push_str("Changed");
        assert_eq!(input.name, " Google Calendar ");
        assert_eq!(label, "Changed");
    }

    #[test]
    fn sanitize_name_preserves_callable_slug_boundaries() {
        for (name, expected) in [
            ("", "app"),
            (" .. ", "app"),
            ("É💡", "app"),
            (" A--B__C ", "a__b__c"),
            ("Google Calendar", "google_calendar"),
            ("A0", "a0"),
        ] {
            assert_eq!(sanitize_name(name), expected);
        }
    }
}
