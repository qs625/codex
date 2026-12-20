use crate::AppInfo;

pub fn connector_mention_slug(connector: &AppInfo) -> String {
    connector_name_slug(&connector.name)
}

fn connector_name_slug(name: &str) -> String {
    let mut normalized = String::with_capacity(name.len());
    for character in name.chars() {
        if character.is_ascii_alphanumeric() {
            normalized.push(character.to_ascii_lowercase());
        } else {
            normalized.push('-');
        }
    }
    let normalized = normalized.trim_matches('-');
    if normalized.is_empty() {
        "app".to_string()
    } else {
        normalized.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::connector_mention_slug;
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
}
