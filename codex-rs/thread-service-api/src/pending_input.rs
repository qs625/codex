use protocol::items::ModelInputProvenance;
use protocol::models::ResponseInputItem;
use protocol::models::ResponseItem;
use protocol::protocol::InterAgentCommunication;
use protocol::user_input::UserInput;
use std::sync::Arc;

/// A queued cell fact retains its originating runtime and one shared cell
/// admission permit until both the producer and all of its queued facts settle.
pub struct CodeModePendingNotification {
    item: ResponseItem,
    origin: Arc<dyn crate::ThreadRuntimeCapability>,
    _budget: Arc<tokio::sync::OwnedSemaphorePermit>,
}

impl CodeModePendingNotification {
    pub fn new(
        item: ResponseItem,
        origin: Arc<dyn crate::ThreadRuntimeCapability>,
        budget: Arc<tokio::sync::OwnedSemaphorePermit>,
    ) -> Self {
        Self { item, origin, _budget: budget }
    }

    pub fn item(&self) -> &ResponseItem {
        &self.item
    }

    pub fn origin(&self) -> &dyn crate::ThreadRuntimeCapability {
        self.origin.as_ref()
    }
}

impl std::fmt::Debug for CodeModePendingNotification {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodeModePendingNotification")
            .field("origin_turn_id", &self.origin.runtime_turn_id())
            .field("item", &self.item)
            .finish_non_exhaustive()
    }
}

impl PartialEq for CodeModePendingNotification {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.origin, &other.origin) && self.item == other.item
    }
}

/// Typed input buffered between mailbox/user/tool events and the next model
/// request.
#[derive(Clone, Debug, PartialEq)]
pub enum PendingInputItem {
    CodeModeNotification(Arc<CodeModePendingNotification>),
    UserMessage {
        content: Vec<UserInput>,
        response_item: ResponseItem,
        model_input_provenance: ModelInputProvenance,
        /// Stable identity of a user input that is waiting for a later turn.
        /// `None` for input injected straight into the current turn.
        queue_id: Option<String>,
        /// When the input entered the next-turn queue, in Unix milliseconds.
        queued_at_ms: Option<i64>,
    },
    HookInspectable(ResponseItem),
    /// A goal producer's contextual input. It keeps model/hook semantics while
    /// recording an ordinary user-message display fact after admission.
    GoalContext(ResponseItem),
    ResponseItem(ResponseItem),
    InterAgentCommunication(InterAgentCommunication),
}

impl PendingInputItem {
    pub fn trigger_turn(&self) -> bool {
        match self {
            Self::InterAgentCommunication(communication) => communication.trigger_turn,
            Self::CodeModeNotification(_) | Self::UserMessage { .. } | Self::HookInspectable(_) | Self::GoalContext(_) | Self::ResponseItem(_) => true,
        }
    }

    pub fn into_response_item(self) -> ResponseItem {
        match self {
            Self::CodeModeNotification(envelope) => envelope.item.clone(),
            Self::UserMessage { response_item, .. } => response_item,
            Self::HookInspectable(item) => item,
            Self::GoalContext(item) => item,
            Self::ResponseItem(item) => item,
            Self::InterAgentCommunication(communication) => ResponseItem::InterAgentCommunication {
                id: None,
                communication,
            },
        }
    }

    pub fn user_message(
        content: Vec<UserInput>,
        response_item: ResponseItem,
        model_input_provenance: ModelInputProvenance,
    ) -> Self {
        Self::UserMessage {
            content,
            response_item,
            model_input_provenance,
            queue_id: None,
            queued_at_ms: None,
        }
    }

    /// A user input admitted to the next-turn queue, carrying the stable id and
    /// enqueue time the client projects while it is still unconsumed.
    pub fn queued_user_message(
        content: Vec<UserInput>,
        response_item: ResponseItem,
        model_input_provenance: ModelInputProvenance,
        queue_id: String,
        queued_at_ms: i64,
    ) -> Self {
        Self::UserMessage {
            content,
            response_item,
            model_input_provenance,
            queue_id: Some(queue_id),
            queued_at_ms: Some(queued_at_ms),
        }
    }
}

impl From<ResponseInputItem> for PendingInputItem {
    fn from(value: ResponseInputItem) -> Self {
        Self::HookInspectable(value.into())
    }
}

impl From<ResponseItem> for PendingInputItem {
    fn from(value: ResponseItem) -> Self {
        match value {
            ResponseItem::InterAgentCommunication { communication, .. } => {
                Self::InterAgentCommunication(communication)
            }
            value => Self::ResponseItem(value),
        }
    }
}

impl From<InterAgentCommunication> for PendingInputItem {
    fn from(value: InterAgentCommunication) -> Self {
        Self::InterAgentCommunication(value)
    }
}
