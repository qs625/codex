//! Thread replay rendering for `ChatWidget`.
//!
//! This module rehydrates turns and items into transcript state while avoiding
//! live-only side effects.

use super::*;

impl ChatWidget {
    /// Replay a subset of initial events into the UI to seed the transcript when
    /// resuming an existing session. This approximates the live event flow and
    /// is intentionally conservative: only safe-to-replay items are rendered to
    /// avoid triggering side effects. Event ids are passed as `None` to
    /// distinguish replayed events from live ones.
    pub(crate) fn replay_thread_turns(&mut self, turns: Vec<Turn>, replay_kind: ReplayKind) {
        for turn in turns {
            let Turn {
                id: turn_id,
                items_view: _,
                items,
                status,
                error,
                started_at,
                completed_at,
                duration_ms,
            } = turn;
            if matches!(status, TurnStatus::InProgress) {
                self.last_non_retry_error = None;
                self.on_task_started();
            }
            for item in items {
                self.replay_thread_item(item, turn_id.clone(), replay_kind);
            }
            if matches!(
                status,
                TurnStatus::Completed | TurnStatus::Interrupted | TurnStatus::Failed
            ) {
                self.handle_turn_completed_notification(
                    TurnCompletedNotification {
                        thread_id: self.thread_id.map(|id| id.to_string()).unwrap_or_default(),
                        turn: Turn {
                            id: turn_id,
                            items_view: app_server_protocol::TurnItemsView::NotLoaded,
                            items: Vec::new(),
                            status,
                            error,
                            started_at,
                            completed_at,
                            duration_ms,
                        },
                    },
                    Some(replay_kind),
                );
            }
        }
    }

    pub(crate) fn replay_thread_item(
        &mut self,
        item: ThreadItem,
        turn_id: String,
        replay_kind: ReplayKind,
    ) {
        self.handle_thread_item(item, turn_id, ThreadItemRenderSource::Replay(replay_kind));
    }

    pub(super) fn handle_thread_item(
        &mut self,
        item: ThreadItem,
        turn_id: String,
        render_source: ThreadItemRenderSource,
    ) {
        let from_replay = render_source.is_replay();
        let replay_kind = render_source.replay_kind();
        match item {
            ThreadItem::UserMessage { content, .. } => {
                self.on_committed_user_message(&content, from_replay);
            }
            ThreadItem::AgentMessage {
                id,
                text,
                phase,
                memory_citation,
            } => {
                self.on_agent_message_item_completed(
                    AgentMessageItem {
                        id,
                        content: vec![AgentMessageContent::Text { text }],
                        phase,
                        memory_citation: memory_citation.map(|citation| {
                            ::protocol::memory_citation::MemoryCitation {
                                entries: citation
                                    .entries
                                    .into_iter()
                                    .map(|entry| ::protocol::memory_citation::MemoryCitationEntry {
                                        path: entry.path,
                                        line_start: entry.line_start,
                                        line_end: entry.line_end,
                                        note: entry.note,
                                    })
                                    .collect(),
                                rollout_ids: citation.thread_ids,
                            }
                        }),
                    },
                    from_replay,
                );
            }
            ThreadItem::Plan { text, .. } => self.on_plan_item_completed(text),
            ThreadItem::Reasoning {
                summary, content, ..
            } => {
                if from_replay {
                    for delta in summary {
                        self.on_agent_reasoning_delta(delta);
                    }
                    if self.config.show_raw_agent_reasoning {
                        for delta in content {
                            self.on_agent_reasoning_delta(delta);
                        }
                    }
                }
                self.on_agent_reasoning_final();
            }
            item @ ThreadItem::CommandExecution {
                status: app_server_protocol::CommandExecutionStatus::InProgress,
                ..
            } => self.on_command_execution_started(item),
            item @ ThreadItem::CommandExecution { .. } => self.on_command_execution_completed(item),
            ThreadItem::CodeModeCellNotification { cell_id, status, content, .. } => {
                let mut text = format!("Exec cell {cell_id}: {status:?}");
                for part in content {
                    match part {
                        ::protocol::models::ContentItem::InputText { text: part }
                        | ::protocol::models::ContentItem::OutputText { text: part } => {
                            text.push('\n');
                            text.push_str(&part);
                        }
                        ::protocol::models::ContentItem::InputImage { .. } => text.push_str("\n[image]"),
                    }
                }
                self.add_info_message(text, /*hint*/ None);
            }
            ThreadItem::CommandExecutionNotification {
                kind,
                message,
                output,
                exit_code,
                ..
            } => {
                let mut text = format!("Command notification: {kind:?} · {message}");
                if let Some(exit_code) = exit_code {
                    text.push_str(&format!(" · exit {exit_code}"));
                }
                if let Some(output) = output
                    && !output.trim().is_empty()
                {
                    text.push_str(&format!("\n{}", output.trim_end()));
                }
                self.add_info_message(text, /*hint*/ None);
            }
            ThreadItem::CommandWait {
                status,
                notification,
                exit_code,
                wall_time_seconds,
                ..
            } => {
                let mut text = format!("Command wait: {status:?} · {wall_time_seconds:.1}s");
                if let Some(notification) = notification {
                    text.push_str(&format!(" · {notification:?}"));
                }
                if let Some(exit_code) = exit_code {
                    text.push_str(&format!(" · exit {exit_code}"));
                }
                self.add_info_message(text, /*hint*/ None);
            }
            ThreadItem::CommandWriteStdin {
                bytes_written,
                contains_newline,
                ..
            } => {
                let suffix = if contains_newline {
                    " with newline"
                } else {
                    ""
                };
                self.add_info_message(
                    format!("Command stdin: wrote {bytes_written} bytes{suffix}"),
                    /*hint*/ None,
                );
            }
            ThreadItem::FileChange {
                status: app_server_protocol::PatchApplyStatus::InProgress,
                ..
            } => {}
            item @ ThreadItem::FileChange { .. } => self.on_file_change_completed(item),
            item @ ThreadItem::McpToolCall { .. } => self.on_mcp_tool_call_completed(item),
            ThreadItem::WebSearch { id, query, action } => {
                self.on_web_search_begin(turn_id.clone(), id.clone());
                self.on_web_search_end(
                    id,
                    query,
                    action.unwrap_or(app_server_protocol::WebSearchAction::Other),
                );
            }
            ThreadItem::ImageView { id: _, path } => {
                self.on_view_image_tool_call(path);
            }
            ThreadItem::ImageGeneration {
                id,
                revised_prompt,
                saved_path,
                ..
            } => {
                self.on_image_generation_end(id, revised_prompt, saved_path);
            }
            ThreadItem::EnteredReviewMode { review, .. } => {
                if from_replay {
                    self.enter_review_mode_with_hint(review, /*from_replay*/ true);
                }
            }
            ThreadItem::ExitedReviewMode { .. } => {
                self.exit_review_mode_after_item();
            }
            ThreadItem::ContextCompaction { .. } => {
                self.add_info_message("Context locally compacted".to_string(), /*hint*/ None);
            }
            ThreadItem::InjectedContext { .. } => {}
            ThreadItem::HookPrompt { .. } => {}
            ThreadItem::CollabAgentMessage { .. } => {}
            ThreadItem::CollabAgentToolCall {
                id,
                tool,
                status,
                sender_thread_id,
                sender_path,
                receiver_thread_ids,
                receiver_paths,
                prompt,
                content_parts,
                model,
                reasoning_effort,
                timeout_ms,
                agents_states,
            } => self.on_collab_agent_tool_call(ThreadItem::CollabAgentToolCall {
                id,
                tool,
                status,
                sender_thread_id,
                sender_path,
                receiver_thread_ids,
                receiver_paths,
                prompt,
                content_parts,
                model,
                reasoning_effort,
                timeout_ms,
                agents_states,
            }),
            ThreadItem::CollabAgentStatusUpdate { .. } => {}
            ThreadItem::WorkflowRunProgress { .. } => {}
            ThreadItem::ThreadGoalUpdate { .. } => {}
            ThreadItem::ClientRecovery { .. } => {
                self.add_info_message("Client runtime recovered".to_string(), /*hint*/ None);
            }
            ThreadItem::ModelStreamRecovery {
                committed_item_count,
                reason,
                ..
            } => {
                let reason = match reason {
                    ::protocol::protocol::ModelStreamRecoveryReason::StreamDisconnected => {
                        "stream disconnected"
                    }
                    ::protocol::protocol::ModelStreamRecoveryReason::ResponseCompletedBeforeItemDone => {
                        "response ended before the active item completed"
                    }
                };
                self.add_info_message(
                    format!(
                        "Model stream recovered: {reason} · {committed_item_count} committed items"
                    ),
                    /*hint*/ None,
                );
            }
            ThreadItem::ConversationArtifact {
                title, mime_type, ..
            } => {
                self.add_info_message(
                    format!("Conversation artifact: {title} · {mime_type}"),
                    /*hint*/ None,
                );
            }
            ThreadItem::EventDrivenToolCall { .. } => {}
            ThreadItem::EventDrivenTool { .. } => {}
            ThreadItem::EventCommandCall { .. } => {}
            ThreadItem::EventCommandEvent { .. } => {}
            ThreadItem::DynamicToolCall { .. } => {}
            ThreadItem::BuiltinToolCall { .. } => {}
        }

        if matches!(replay_kind, Some(ReplayKind::ThreadSnapshot)) && turn_id.is_empty() {
            self.request_redraw();
        }
    }
}
