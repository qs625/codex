use std::collections::HashMap;
use std::collections::HashSet;

use codex_connectors_api::AppInfo;
use codex_connectors_api::metadata::connector_mention_slug;
use plugin_service_api::TOOL_MENTION_SIGIL;
use protocol::models::ContentItem;
use protocol::models::ResponseItem;

use crate::injection::ToolMentionKind;
use crate::injection::app_id_from_path;
use crate::injection::extract_tool_mentions_with_sigil;
use crate::injection::tool_kind_for_path;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct CollectedToolMentions {
    pub plain_names: HashSet<String>,
    pub paths: HashSet<String>,
}

pub fn collect_tool_mentions_from_messages(messages: &[String]) -> CollectedToolMentions {
    collect_tool_mentions_from_messages_with_sigil(messages, TOOL_MENTION_SIGIL)
}

pub fn collect_tool_mentions_from_messages_with_sigil(
    messages: &[String],
    sigil: char,
) -> CollectedToolMentions {
    collect_tool_mentions_from_message_refs(messages.iter().map(String::as_str), sigil)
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

pub fn build_connector_slug_counts(connectors: &[AppInfo]) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for connector in connectors {
        let slug = connector_mention_slug(connector);
        *counts.entry(slug).or_insert(0) += 1;
    }
    counts
}

pub fn collect_explicit_app_ids_from_skill_items(
    skill_items: &[ResponseItem],
    connectors: &[AppInfo],
    skill_name_counts_lower: &HashMap<String, usize>,
) -> HashSet<String> {
    if skill_items.is_empty() || connectors.is_empty() {
        return HashSet::new();
    }

    let skill_messages = skill_items
        .iter()
        .filter_map(|item| match item {
            ResponseItem::Message { content, .. } => {
                content.iter().find_map(|content_item| match content_item {
                    ContentItem::InputText { text } => Some(text.as_str()),
                    _ => None,
                })
            }
            _ => None,
        })
        .collect::<Vec<&str>>();
    if skill_messages.is_empty() {
        return HashSet::new();
    }

    collect_explicit_app_ids_from_messages(&skill_messages, connectors, skill_name_counts_lower)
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

pub fn filter_connectors_for_user_messages(
    connectors: &[AppInfo],
    user_messages: &[&str],
    explicitly_enabled_connectors: &HashSet<String>,
    skill_name_counts_lower: &HashMap<String, usize>,
) -> Vec<AppInfo> {
    if user_messages.is_empty() && explicitly_enabled_connectors.is_empty() {
        return Vec::new();
    }

    let mut connector_slug_counts = HashMap::new();
    for connector in connectors.iter().filter(|connector| connector.is_enabled) {
        let slug = connector_mention_slug(connector);
        *connector_slug_counts.entry(slug).or_insert(0) += 1;
    }
    if connector_slug_counts.is_empty() {
        return Vec::new();
    }

    let mentions =
        collect_tool_mentions_from_message_refs(user_messages.iter().copied(), TOOL_MENTION_SIGIL);
    let mention_names_lower = mentions
        .plain_names
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect::<HashSet<String>>();

    let mut allowed_connector_ids = explicitly_enabled_connectors.clone();
    for path in mentions
        .paths
        .iter()
        .filter(|path| tool_kind_for_path(path) == ToolMentionKind::App)
    {
        if let Some(connector_id) = app_id_from_path(path) {
            allowed_connector_ids.insert(connector_id.to_string());
        }
    }

    connectors
        .iter()
        .filter(|connector| connector.is_enabled)
        .filter(|connector| {
            connector_inserted_in_messages(
                connector,
                &mention_names_lower,
                &allowed_connector_ids,
                &connector_slug_counts,
                skill_name_counts_lower,
            )
        })
        .cloned()
        .collect()
}

fn connector_inserted_in_messages(
    connector: &AppInfo,
    mention_names_lower: &HashSet<String>,
    allowed_connector_ids: &HashSet<String>,
    connector_slug_counts: &HashMap<String, usize>,
    skill_name_counts_lower: &HashMap<String, usize>,
) -> bool {
    if allowed_connector_ids.contains(&connector.id) {
        return true;
    }

    let mention_slug = connector_mention_slug(connector);
    let connector_count = connector_slug_counts
        .get(&mention_slug)
        .copied()
        .unwrap_or(0);
    let skill_count = skill_name_counts_lower
        .get(&mention_slug)
        .copied()
        .unwrap_or(0);
    connector_count == 1 && skill_count == 0 && mention_names_lower.contains(&mention_slug)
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
            plugin_display_names: Vec::new(),
        }
    }

    fn skill_message(text: &str) -> ResponseItem {
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: text.to_string(),
            }],
            phase: None,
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
                "use [@calendar](plugin://calendar@openai-curated)",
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

    #[test]
    fn filter_connectors_for_user_messages_skips_duplicate_slug_mentions() {
        let connectors = vec![
            make_connector("one", "Foo Bar"),
            make_connector("two", "Foo-Bar"),
        ];
        let user_messages = vec!["use $foo-bar"];
        let explicitly_enabled_connectors = HashSet::new();
        let skill_name_counts_lower = HashMap::new();

        let selected = filter_connectors_for_user_messages(
            &connectors,
            &user_messages,
            &explicitly_enabled_connectors,
            &skill_name_counts_lower,
        );

        assert_eq!(selected, Vec::new());
    }

    #[test]
    fn filter_connectors_for_user_messages_skips_when_skill_name_conflicts() {
        let connectors = vec![make_connector("one", "Todoist")];
        let user_messages = vec!["use $todoist"];
        let explicitly_enabled_connectors = HashSet::new();
        let skill_name_counts_lower = HashMap::from([("todoist".to_string(), 1)]);

        let selected = filter_connectors_for_user_messages(
            &connectors,
            &user_messages,
            &explicitly_enabled_connectors,
            &skill_name_counts_lower,
        );

        assert_eq!(selected, Vec::new());
    }

    #[test]
    fn filter_connectors_for_user_messages_skips_disabled_connectors() {
        let mut connector = make_connector("calendar", "Calendar");
        connector.is_enabled = false;
        let user_messages = vec!["use $calendar"];
        let explicitly_enabled_connectors = HashSet::new();
        let selected = filter_connectors_for_user_messages(
            &[connector],
            &user_messages,
            &explicitly_enabled_connectors,
            &HashMap::new(),
        );

        assert_eq!(selected, Vec::new());
    }

    #[test]
    fn filter_connectors_for_user_messages_ignores_disabled_slug_conflicts() {
        let enabled = make_connector("enabled", "Calendar");
        let mut disabled = make_connector("disabled", "Calendar");
        disabled.is_enabled = false;

        let selected = filter_connectors_for_user_messages(
            &[enabled.clone(), disabled],
            &["use $calendar"],
            &HashSet::new(),
            &HashMap::new(),
        );

        assert_eq!(selected, vec![enabled]);
    }

    #[test]
    fn filter_connectors_for_user_messages_rejects_explicit_disabled_connector() {
        let mut connector = make_connector("calendar", "Calendar");
        connector.is_enabled = false;

        let selected = filter_connectors_for_user_messages(
            &[connector],
            &[],
            &HashSet::from(["calendar".to_string()]),
            &HashMap::new(),
        );

        assert_eq!(selected, Vec::new());
    }

    #[test]
    fn filter_connectors_for_user_messages_preserves_selected_payloads_and_order() {
        let mut explicit = make_connector("explicit", "Explicit App");
        explicit.description = Some("e".repeat(4096));
        explicit.labels = Some(HashMap::from([(
            "category".to_string(),
            "productivity".repeat(256),
        )]));
        explicit.plugin_display_names = vec!["Explicit Plugin".repeat(128)];

        let mut unselected = make_connector("unselected", "Unselected App");
        unselected.description = Some("u".repeat(4096));

        let mut mentioned = make_connector("mentioned", "Mentioned App");
        mentioned.logo_url = Some(format!("https://example.com/{}.png", "m".repeat(2048)));
        mentioned.install_url = Some(format!("https://example.com/{}", "install".repeat(256)));

        let connectors = vec![explicit.clone(), unselected, mentioned.clone()];
        let selected = filter_connectors_for_user_messages(
            &connectors,
            &["use $mentioned-app"],
            &HashSet::from(["explicit".to_string()]),
            &HashMap::new(),
        );

        assert_eq!(selected, vec![explicit, mentioned]);
    }

    #[test]
    fn filter_connectors_for_user_messages_handles_empty_inputs_and_all_disabled_catalogs() {
        let mut rich = make_connector("rich", "Rich App");
        rich.description = Some("payload".repeat(1024));

        assert_eq!(
            filter_connectors_for_user_messages(&[rich], &[], &HashSet::new(), &HashMap::new()),
            Vec::new()
        );

        let mut disabled = make_connector("calendar", "Calendar");
        disabled.is_enabled = false;
        assert_eq!(
            filter_connectors_for_user_messages(
                &[disabled],
                &["use $calendar"],
                &HashSet::new(),
                &HashMap::new(),
            ),
            Vec::new()
        );
    }

    #[test]
    fn filter_connectors_for_user_messages_skips_plugin_mentions() {
        let connectors = vec![make_connector("figma", "Figma")];
        let user_messages = vec!["use [@figma](plugin://figma@openai-curated)"];
        let explicitly_enabled_connectors = HashSet::new();
        let selected = filter_connectors_for_user_messages(
            &connectors,
            &user_messages,
            &explicitly_enabled_connectors,
            &HashMap::new(),
        );

        assert_eq!(selected, Vec::new());
    }

    #[test]
    fn filter_connectors_for_user_messages_accepts_borrowed_app_paths() {
        let connectors = vec![make_connector("calendar", "Calendar")];
        let selected = filter_connectors_for_user_messages(
            &connectors,
            &["use [$calendar](app://calendar)"],
            &HashSet::new(),
            &HashMap::new(),
        );

        assert_eq!(selected, connectors);
    }

    #[test]
    fn collect_explicit_app_ids_from_skill_items_includes_linked_mentions() {
        let connectors = vec![make_connector("calendar", "Calendar")];
        let skill_items = vec![skill_message(
            "<skill>\n<name>demo</name>\n<path>/tmp/skills/demo/SKILL.md</path>\nuse [$calendar](app://calendar)\n</skill>",
        )];

        let connector_ids =
            collect_explicit_app_ids_from_skill_items(&skill_items, &connectors, &HashMap::new());

        assert_eq!(connector_ids, HashSet::from(["calendar".to_string()]));
    }

    #[test]
    fn collect_explicit_app_ids_from_skill_items_resolves_unambiguous_plain_mentions() {
        let connectors = vec![make_connector("calendar", "Calendar")];
        let skill_items = vec![skill_message(
            "<skill>\n<name>demo</name>\n<path>/tmp/skills/demo/SKILL.md</path>\nuse $calendar\n</skill>",
        )];

        let connector_ids =
            collect_explicit_app_ids_from_skill_items(&skill_items, &connectors, &HashMap::new());

        assert_eq!(connector_ids, HashSet::from(["calendar".to_string()]));
    }

    #[test]
    fn collect_explicit_app_ids_from_skill_items_skips_plain_mentions_with_skill_conflicts() {
        let connectors = vec![make_connector("calendar", "Calendar")];
        let skill_items = vec![skill_message(
            "<skill>\n<name>demo</name>\n<path>/tmp/skills/demo/SKILL.md</path>\nuse $calendar\n</skill>",
        )];
        let skill_name_counts_lower = HashMap::from([("calendar".to_string(), 1)]);

        let connector_ids = collect_explicit_app_ids_from_skill_items(
            &skill_items,
            &connectors,
            &skill_name_counts_lower,
        );

        assert_eq!(connector_ids, HashSet::<String>::new());
    }
}
