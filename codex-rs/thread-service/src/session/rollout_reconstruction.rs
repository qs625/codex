use super::*;
use rollout_api::RolloutReconstruction;
use rollout_api::RolloutReconstructionOptions;

impl Session {
    pub(super) async fn reconstruct_history_from_rollout(
        &self,
        turn_context: &TurnContext,
        rollout_items: &[RolloutItem],
    ) -> RolloutReconstruction {
        let mut reconstruction = rollout_api::reconstruct_history_from_rollout(
            rollout_items,
            RolloutReconstructionOptions {
                truncation_policy: turn_context.truncation_policy,
                summary_prefix: Some(compact::SUMMARY_PREFIX),
            },
        );
        if let Some(reference) = reconstruction.reference_context_item.take() {
            reconstruction.reference_context_item = Some(
                resolve_prepared_sections_backward(rollout_items, reference).unwrap_or_else(|err| {
                    // Never drop the baseline or panic: degrade to the identity-only
                    // record we already have and make the loss observable.
                    warn!("{err}");
                    err.reference
                }),
            );
        }
        reconstruction
    }
}

struct UnresolvedPreparedSections {
    reference: TurnContextItem,
}

impl std::fmt::Display for UnresolvedPreparedSections {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let id = self
            .reference
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .map(|display| display.id.as_str())
            .unwrap_or("<missing id>");
        write!(
            f,
            "prepared display item {id} was persisted identity-only but no earlier full record is present in this rollout; \
             keeping the identity-only reference (display sections unavailable)"
        )
    }
}

/// Restore a persisted `prepared_display_item` whose sections were deduplicated.
///
/// Ordinary turns persist only the display identity, because the full sections
/// were already written by the initialization, compaction, or prepared-tools
/// audit that created this id. Replay still needs the full payload for the turn
/// it selects as the reference, so resolve backwards to the nearest earlier
/// record with the same id that still owns sections.
///
/// Resolution is scoped to the selected reference turn, so it is identical for
/// any rollback depth: the reference either owns its sections (an explicit full
/// write) or the nearest earlier full record for that id is still in the replay.
fn resolve_prepared_sections_backward(
    rollout_items: &[RolloutItem],
    mut reference: TurnContextItem,
) -> Result<TurnContextItem, UnresolvedPreparedSections> {
    let Some(snapshot) = reference.init_context_snapshot.as_ref() else {
        return Ok(reference);
    };
    let Some(prepared) = snapshot.prepared_display_item.as_ref() else {
        return Ok(reference);
    };
    if !prepared.sections.is_empty() {
        return Ok(reference);
    }
    let prepared_id = prepared.id.clone();
    let reference_turn_id = reference.turn_id.clone();
    // A single turn can persist more than one `TurnContext`: a compaction
    // checkpoint writes one and the turn's ordinary path writes another. The
    // reference may be any of them, so anchor the backward search at the last
    // occurrence of this turn id. Anchoring at the first occurrence would cut
    // the search off before the earlier full record when the reference is the
    // later duplicate.
    let reference_index = reference_turn_id.as_deref().and_then(|turn_id| {
        rollout_items.iter().rposition(|item| {
            matches!(item, RolloutItem::TurnContext(context)
                if context.turn_id.as_deref() == Some(turn_id))
        })
    });
    let Some(reference_index) = reference_index else {
        return Err(UnresolvedPreparedSections { reference });
    };
    // Keep the nearest record strictly before the reference turn. Both the
    // prepared display item and its `assembly` envelope are restored as whole
    // values: durable rollouts store them as independent copies, and
    // `can_project` compares `assembly.id`/`injection_reason`/`sections`
    // against the prepared item, so restoring only one of them would either
    // leave an empty payload or fail the equality check.
    let resolved = rollout_items[..reference_index]
        .iter()
        .filter_map(|item| match item {
            RolloutItem::TurnContext(context) => {
                let snapshot = context.init_context_snapshot.as_ref()?;
                let display = snapshot.prepared_display_item.as_ref()?;
                (display.id == prepared_id && !display.sections.is_empty()).then(|| {
                    (display.clone(), snapshot.assembly.clone())
                })
            }
            _ => None,
        })
        .next_back();
    let Some(resolved) = resolved else {
        return Err(UnresolvedPreparedSections { reference });
    };
    let (resolved_display, resolved_assembly) = resolved;
    if let Some(snapshot) = reference.init_context_snapshot.as_mut() {
        snapshot.prepared_display_item = Some(resolved_display);
        snapshot.assembly = resolved_assembly;
    }
    Ok(reference)
}
