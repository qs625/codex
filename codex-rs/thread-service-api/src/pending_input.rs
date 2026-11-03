use protocol::items::ModelInputProvenance;
use protocol::models::ResponseInputItem;
use protocol::models::ResponseItem;
use protocol::protocol::InterAgentCommunication;
use protocol::user_input::UserInput;

/// Typed input buffered between mailbox/user/tool events and the next model
/// request.
#[derive(Clone, Debug, PartialEq)]
pub enum PendingInputItem {
    UserMessage {
        content: Vec<UserInput>,
        response_item: ResponseItem,
        model_input_provenance: ModelInputProvenance,
    },
    HookInspectable(ResponseItem),
    ResponseItem(ResponseItem),
    InterAgentCommunication(InterAgentCommunication),
}

impl PendingInputItem {
    pub fn trigger_turn(&self) -> bool {
        match self {
            Self::InterAgentCommunication(communication) => communication.trigger_turn,
            Self::UserMessage { .. } | Self::HookInspectable(_) | Self::ResponseItem(_) => true,
        }
    }

    pub fn into_response_item(self) -> ResponseItem {
        match self {
            Self::UserMessage { response_item, .. } => response_item,
            Self::HookInspectable(item) => item,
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
