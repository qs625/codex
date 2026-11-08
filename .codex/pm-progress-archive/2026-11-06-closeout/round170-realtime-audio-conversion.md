# Round170: realtime audio conversion

Limited new edge audit NO-GO, fixed reviewer agrees, not implementation PASS.
Target realtime.rs:48 wire ThreadRealtimeAudioChunk → CoreRealtimeAudioFrame.
Full archive/exclusions screening found no prior complete NO-GO for this edge;
ThreadOrigin and realtime-webrtc visibility/state-machine records are separate.

Real consumer: appendAudio envelopes → message_processor → turn_processor,
after thread prepare validation, params.audio.into() at turn_processor:1568
targets ConversationAudioParams.frame (session_types:307–308), then handlers
→ realtime_conversation audio_in. Core alias in realtime.rs:1 is real.
Reverse core→wire :29 supplies bespoke_event_handling/realtime AudioOut.
Therefore deletion breaks existing Into; hand-written mapping just moves owner.
Wire camelCase/Option null and core snake_case/Option omission differ; do not
merge nominal types. Public glob From/blanket traits have real source consumers.

Actual test root all.rs → suite/mod.rs → realtime_conversation.rs.
webrtc_v2_forwards_audio_and_text_between_client_and_sideband (:1286) and
realtime_conversation_streams_v2_notifications (:424) exercise audio append.
Both skip_if_no_network: future execution must prove non-skip, not just exit0
or running1. Wire serde test alone does not exercise From.
No edits or validation runs; suggested future authorized boundary matrix:
protocol locked all-target check, those two exact tests genuinely non-skip,
app-server locked debug build. Not five-field/SomeNone/recovery E2E coverage.
Dev3 clean at a9a2630b3; no commit or merge.
