use super::session::Session;
use crate::state::SessionState;
use protocol::models::ResponseItem;
use protocol::protocol::TurnContextItem;
use std::future::Future;

pub(crate) trait SessionHistoryTestSupport {
    fn replace_history_for_test(
        &self,
        items: Vec<ResponseItem>,
        reference_context_item: Option<TurnContextItem>,
    ) -> impl Future<Output = ()> + Send;
}

impl SessionHistoryTestSupport for Session {
    fn replace_history_for_test(
        &self,
        items: Vec<ResponseItem>,
        reference_context_item: Option<TurnContextItem>,
    ) -> impl Future<Output = ()> + Send {
        async move {
            let mut state = self.state.lock().await;
            state.replace_history_for_test(items, reference_context_item);
        }
    }
}

pub(crate) trait SessionStateHistoryTestSupport {
    fn replace_history_for_test(
        &mut self,
        items: Vec<ResponseItem>,
        reference_context_item: Option<TurnContextItem>,
    );
}

impl SessionStateHistoryTestSupport for SessionState {
    fn replace_history_for_test(
        &mut self,
        items: Vec<ResponseItem>,
        reference_context_item: Option<TurnContextItem>,
    ) {
        self.replace_history_with_compact_window_start(items, reference_context_item, None);
    }
}
