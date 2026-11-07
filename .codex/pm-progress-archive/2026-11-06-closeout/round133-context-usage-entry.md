# Round133 context usage convenience entry

Current-source candidate: public context-usage::build_thread_context_usage only
supplies None for compact replacement length. Same-named thread-service wrappers
are different functions and call the real with_compact_replacement_history entry.
Dev3 base bb8ed3878, read-only historical gate limited NO-GO.

Initial owner archive/exclusion check distinguished Round54 orphan-module scan,
old tool-breakdown/compact loaded-skills fixes, frontend private type retirements
and usage snapshot NO-GO, but its initial conclusion that no retention decision
applied was too strong. Hidden/no-ignore repository search found only its
definition. The separate from_history entry has a connected test-helper consumer
and is retained.

Proposed scope: delete only unused convenience function and separator, no import,
dependency or test changes. Public Rust source API narrowing is an explicit cost;
repository absence of callers cannot prove external compatibility.
Preserve the real compact replacement/history classifications, skill detection,
metadata, local thread wrappers, provider contract and recovery ownership.
Fixed reviewer identified exclusions515–518, round26 ContextUsageSkillDetection:
public convenience low references are not deletion authorization, and replacing
the borrowed struct with scattered fields only moves API. Owner and PM read
the original text and accepted this gate. Though the exact convenience symbol
is not named there, no new consumer/contract responsibility change supports
overriding the retention decision. Accepting public Rust breakage or a precise
zero-caller search is insufficient to bypass it.

Final decision: limited NO-GO, no implementation. No product/test edits,
Cargo/metadata/formatting/build/tests/cache/commit. Final dev3 status clean.
Do not label this a new caller-complete GO or full context-usage audit.
