# R202 user-requested metadata growth diagnosis

Read-only PM runtime evidence plus dev2 backend/dev3 frontend investigation,
fixed reviewers confirmed. No product edits/tests/build/restart. R201 paused
before baseline; its temporary harness/wiring remains owned in dev1.

Current /self compact-000019 rollout has four identical 36705-byte skill catalog
developer fragments (SHA256 prefix2eb3d7079dfa), and four identical11584-byte
project-pm role fragments (946a6b0b7add). Skill category36705→73410→110115→146820.
UTC times2026-11-08 07:01:35,07:19:06,07:34:39,07:59:12.
PM evidence /tmp/round202-context-metadata-evidence.json preserves timeline,
fragment hashes/prefix/length and latest token count; not whole instruction text.

Cause: InitContextSnapshot derived PartialEq covers developer_sections,
contextual_user_sections, prepared_display_item and assembly
(protocol_parts/rollout_and_skills.rs39–55). updates.rs181–200 checks only whole
snapshot equality, then emits every developer/user section on any change.
events_history.rs881–955 rereads AgentsMdManager instructions and forms snapshot
each ordinary turn;3671–3729 preserves display/assembly identity, appends update
items and persists/advances baseline. Four snapshots differ only in contextual
user sections: project-understanding edits added R198 lookup rule, clarified
Some-empty coverage, then added R200 rule. AGENTS budget tail also changes.
Developer catalog/role did not change. Ordinary turns suffice; role reload or
restart is not needed to trigger this.

Tool category increments44645/44644/44644 are exactly repeated role11584 plus
AGENTS ResponseItem serialized33061/33060/33060. AGENTS body32867.
Tool Metadata includes contextual user instructions and '# Agent Role:' developer
messages (context-usage216–275,704–756, contextual_user_message22), not just
provider tool names/schema. No tool-schema increase is needed to explain jumps.

history.projected_model_input_items150–190 only filters/projects quarantine;
for_prompt128–143/normalize486–494 do not deduplicate developer instructions.
turn1856–1873 → build_prompt → prompt102–158 → model_client454/487 retains ordinary
messages into Responses input. This is real repeated model context, not just
rollout counter accumulation. No wire capture: WS previous_response_id can send
suffix only, which does not undo repeated content in server-side context.

Concrete Skills remains separate: recognized exec_command reader outputs
4630+2660+2547=9837bytes. Invocation reader detection maps call ID to output
(context-usage327–365, invocation_utils40–53/112–150). Mixed command output can
be counted whole, so9837 is not pure SKILL.md file sizes. Reading skill bodies
does not explain the four repeated catalog fragments.

UI contextUsage268–325 prioritizes backend facts. Byte mix mapped to category
units uses cumulative tokenUsage.total.totalTokens; category pill production
RightPanel1074–1079 only shows sharePercent, usually rounded mix×last totalTokens/
window, with zero/missing-window fallback to mix. Cumulative units are not
directly displayed by current pills, so cannot claim they caused visible growth.
Snapshot totalBytes/budgetUsedPercent are not category denominators.
Trend is separate per-turn UI heuristic, last16turn, JS character estimates;
not a cumulative backend-bytes curve. Token-only events can temporarily pair old
category snapshot with new token usage. Replay uses reverse scan with Compacted
barrier; latest zero usage is filtered without older-nonzero fallback. Restart
does not itself reset metadata.

Minimal corrective scope: independently compare developer/user section groups;
user-only AGENTS refresh must not reemit unchanged developer group, and
display/assembly-only changes must not emit model content. No new state/ledger
or durable-history rewriting. Existing copies remain until normal compaction.
Finer per-section removals/reordering require explicit semantics and are outside
this minimal fix. Regression matrix: same/user-only/developer-only/both/display-
only/missing-baseline plus ordinary turn baseline persistence/advance. Diagnosis
is not an implementation PASS; R200 remains pending Capsule, installed R199.
