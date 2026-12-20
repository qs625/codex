use std::collections::HashMap;
use std::collections::HashSet;

use connectors_api::AppInfo;
use connectors_api::metadata::connector_mention_slug;
use crate::TOOL_MENTION_SIGIL;

use crate::injection::ToolMentionKind;
use crate::injection::app_id_from_path;
use crate::injection::extract_tool_mentions_with_sigil;
use crate::injection::tool_kind_for_path;

#[derive(Debug, Default, PartialEq, Eq)]
struct CollectedToolMentions {
    plain_names: HashSet<String>,
    paths: HashSet<String>,
}

fn collect_tool_mentions_from_message_refs<'a>(
    messages: impl IntoIterator<Item = &'a str>,
    sigil: char,
) -> CollectedToolMentions {
    let mut plain_names = HashSet::new();
    let mut paths = HashSet::new();
    for message in messages {
        let mentions = extract_tool_mentions_with_sigil(message, sigil);
        plain_names.extend(mentions.plain_names().map(str::to_string));
        paths.extend(mentions.paths().map(str::to_string));
    }
    CollectedToolMentions { plain_names, paths }
}

fn build_connector_slug_counts(connectors: &[AppInfo]) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for connector in connectors {
        let slug = connector_mention_slug(connector);
        *counts.entry(slug).or_insert(0) += 1;
    }
    counts
}

pub fn collect_explicit_app_ids_from_messages(
    messages: &[&str],
    connectors: &[AppInfo],
    skill_name_counts_lower: &HashMap<String, usize>,
) -> HashSet<String> {
    let mentions =
        collect_tool_mentions_from_message_refs(messages.iter().copied(), TOOL_MENTION_SIGIL);
    let mention_names_lower = mentions
        .plain_names
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect::<HashSet<String>>();
    let mut connector_ids = mentions
        .paths
        .iter()
        .filter(|path| tool_kind_for_path(path) == ToolMentionKind::App)
        .filter_map(|path| app_id_from_path(path).map(str::to_string))
        .collect::<HashSet<String>>();

    let connector_slug_counts = build_connector_slug_counts(connectors);
    for connector in connectors {
        let slug = connector_mention_slug(connector);
        let connector_count = connector_slug_counts.get(&slug).copied().unwrap_or(0);
        let skill_count = skill_name_counts_lower.get(&slug).copied().unwrap_or(0);
        if connector_count == 1 && skill_count == 0 && mention_names_lower.contains(&slug) {
            connector_ids.insert(connector.id.clone());
        }
    }
    connector_ids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_connector(id: &str, name: &str) -> AppInfo {
        AppInfo {
            id: id.to_string(),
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
    fn collect_explicit_app_ids_from_borrowed_messages_handles_empty_inputs() {
        let connectors = vec![make_connector("calendar", "Calendar")];

        assert_eq!(
            collect_explicit_app_ids_from_messages(&[], &connectors, &HashMap::new()),
            HashSet::new()
        );
        assert_eq!(
            collect_explicit_app_ids_from_messages(&["use $calendar"], &[], &HashMap::new()),
            HashSet::new()
        );
    }

    #[test]
    fn collect_explicit_app_ids_from_borrowed_messages_handles_plain_and_linked_mentions() {
        let connectors = vec![
            make_connector("calendar", "Calendar"),
            make_connector("todoist", "Todoist"),
        ];

        let connector_ids = collect_explicit_app_ids_from_messages(
            &["use $calendar", "then [$todoist](app://todoist)"],
            &connectors,
            &HashMap::new(),
        );

        assert_eq!(
            connector_ids,
            HashSet::from(["calendar".to_string(), "todoist".to_string()])
        );
    }

    #[test]
    fn collect_explicit_app_ids_from_borrowed_messages_handles_large_repeated_inputs() {
        let connectors = vec![make_connector("calendar", "Calendar")];
        let mention = " use $calendar";
        let large_message = format!("{}{mention}", "x".repeat((1 << 20) - mention.len()));
        let reversed = [&large_message[..], "again $calendar"];

        let connector_ids =
            collect_explicit_app_ids_from_messages(&reversed, &connectors, &HashMap::new());
        let reordered = collect_explicit_app_ids_from_messages(
            &["again $calendar", &large_message],
            &connectors,
            &HashMap::new(),
        );

        assert_eq!(connector_ids, HashSet::from(["calendar".to_string()]));
        assert_eq!(reordered, connector_ids);
    }

    #[test]
    fn collect_explicit_app_ids_from_borrowed_messages_preserves_unknown_app_paths() {
        let connectors = vec![make_connector("calendar", "Calendar")];

        let connector_ids = collect_explicit_app_ids_from_messages(
            &[
                "use [$unknown](app://unknown)",
            ],
            &connectors,
            &HashMap::new(),
        );

        assert_eq!(connector_ids, HashSet::from(["unknown".to_string()]));
    }

    #[test]
    fn collect_explicit_app_ids_from_borrowed_messages_respects_skill_conflicts() {
        let connectors = vec![make_connector("calendar", "Calendar")];
        let skill_name_counts_lower = HashMap::from([("calendar".to_string(), 1)]);

        let connector_ids = collect_explicit_app_ids_from_messages(
            &["use $calendar"],
            &connectors,
            &skill_name_counts_lower,
        );

        assert_eq!(connector_ids, HashSet::new());
    }

}
