# Round146 session overlay local audit

Owner dev1 and fixed reviewer independently conclude local NO-GO at
7880499c09e3d858c2810800c4c8a547f7b3f743. No edits or Cargo/metadata/fmt/
tests/build/cache operations. Tracked/index clean; both historical assets retained.

Only investigated closure: config runtime/session_overlay.rs per-turn and
effective overlays, helpers and actual turn_context producer. Current sole
effective product caller constructs inner and outer model from same collaboration
mode, but public DTO/function permit distinct values. Helper explicitly gives
outer model final priority, including empty String. Removing field/setter would
change conflicting public inputs, not remove an identity conversion.
Effective wrapper also owns final constrained approval_policy override.
One field/setter/construction is insufficient authority retirement benefit to
justify that public behavior migration. Public fields are not categorically
undeletable; a future deliberate migration needs its own evidence and brief.

Inventory includes public reexports, sole effective caller and 13 real effective
snapshot consumption sites. Preserve cwd/workspace sources, model/reasoning/
tier/personality/reviewer, permissions→websearch/features and final model/approval
order. Constraint failure WARN/fallback remains. Features clone not promoted as
unmeasured performance work or a second candidate.

Three inline overlay tests are connected. Existing effective fixture uses equal
models and does not prove conflict priority. ModelHub test is connected through
include, exact path session::tests::per_turn_config_preserves_explicit_modelhub_model_and_provider.
None executed this round; not provider/recovery E2E.

Full archive/exclusions checked by path/crate/types/helpers/responsibility and
old model/provider fix. git665c5a259 added inner per-turn model, outer preexisted;
Aug07 model/provider repair and Aug18 effective role consumers preserved.
This is new local inventory NO-GO, not full config audit or an assertion that
old index absence proves never audited. No implementation/delivery required.
