mod compact_history;
mod contextual_user_message;
mod fragment;
mod history;
mod instructions;
mod normalize;
mod updates;

#[cfg(any(test, feature = "test-support"))]
pub use compact_history::build_compacted_history_with_limit;
pub use compact_history::content_items_to_text;
pub use compact_history::is_compaction_summary_message;
pub use contextual_user_message::is_contextual_dev_message_content;
pub use contextual_user_message::is_contextual_user_fragment;
pub use contextual_user_message::is_contextual_user_message_content;
pub use contextual_user_message::is_instruction_context_text;
pub use contextual_user_message::parse_visible_hook_prompt_message;
pub use fragment::ContextualUserFragment;
pub use history::ContextManager;
pub use history::ReferenceUserInstructionsView;
pub use history::TokenUsageEstimate;
pub use history::estimate_response_item_model_visible_bytes;
pub use history::estimate_response_item_wire_bytes;
pub use history::is_real_user_message_boundary;
pub use history::is_user_turn_boundary;
pub use history::preserve_relevant_model_context_quarantines;
pub use history::response_item_belongs_to_quarantine_target;
pub use history::estimate_projected_reasoning_bytes;
pub use history::truncate_function_output_payload;
pub use instructions::ApprovedCommandPrefixSaved;
pub use instructions::AvailableSkillsInstructions;
pub use instructions::CollaborationModeInstructions;
pub use instructions::EnvironmentContext;
pub use instructions::EnvironmentContextEnvironment;
pub use instructions::GuardianFollowupReviewReminder;
pub use instructions::HookAdditionalContext;
pub use instructions::ImageGenerationInstructions;
pub use instructions::McpServerInstructionsEntry;
pub use instructions::McpServersInstructions;
pub use instructions::NetworkContext;
pub use instructions::NetworkRuleSaved;
pub use instructions::PermissionsInstructions;
pub use instructions::PersonalitySpecInstructions;
pub use instructions::SkillInstructions;
pub use instructions::UserInstructions;
pub use normalize::compress_inline_images;
pub use updates::PreviousTurnSettingsView;
pub use updates::SettingsUpdateInput;
pub use updates::build_contextual_user_message;
pub use updates::build_developer_update_item;
pub use updates::build_model_instructions_update_item;
pub use updates::build_settings_update_items;
pub use updates::personality_message_for;

pub(crate) fn error_or_panic(message: impl std::string::ToString) {
    if cfg!(debug_assertions) {
        panic!("{}", message.to_string());
    } else {
        tracing::error!("{}", message.to_string());
    }
}
