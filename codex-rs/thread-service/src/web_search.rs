use protocol::models::WebSearchAction;

pub fn web_search_action_detail(action: &WebSearchAction) -> String {
    turn_items::web_search_action_detail(action)
}
