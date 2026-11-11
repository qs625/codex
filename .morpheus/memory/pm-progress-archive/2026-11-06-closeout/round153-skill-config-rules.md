# Round153 skill configuration rules boundary

Owner dev1/fixed reviewer conclude bounded NO-GO, no strong candidate.
Base72d5729ea1bb431d2e32fa88a58361826fbdcd2d, tracked/index clean; two
historical untracked assets retained. No edits/Cargo/metadata/fmt/tests/build/cache.

Full archive/exclusions checked by paths/crate/symbols/old responsibilities.
Rounds38/39 interface/dependencies,47 ordering,18/129 reexports/SkillsLoadInput
and old flat-copy gates not reopened. Rendering/eligibility/plugin roots excluded.

New local closure: SkillConfigRules/Rule/Selector versus raw SkillConfig/
SkillsConfig. Raw serde/schema inputs allow path/name Options; API uniquely
normalizes exclusive selector, trims/rejects invalid names with WARN, attempts
canonicalization retaining original on failure. User/SessionFlags only,
include_disabled, low→high ordering, retain then push preserves last position.
Resolve separately applies name/path rules to loaded metadata.
Four production from_stack callers, two resolve callers, cache Hash/Eq/clone
identity and loader transmission are real. Concrete glob exposes same authority.

Not duplicate DTO authority. Removing wrapper only changes public Vec surface;
raw replacement loses normalized selector/cache identity. Combining normalize
and resolve moves diagnostics/canonicalization across metadata/cache stages.
No net retirement benefit or implementation/validation/delivery required.

Connected manager disabled-path/cache reenable and plugin split tests inventoried,
not run; some Windows ignored cases. Not specific invalid-selector warning/
canonicalization fallback or provider recovery E2E proof. Limited local NO-GO,
not whole skill-service API conclusion.
