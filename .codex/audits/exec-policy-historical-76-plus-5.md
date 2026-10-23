# Exec-policy historical 76 + 5 accounting

## Scope and method

This audit accounts for every test attribute in:

- main source: `84780e92c0^:codex-rs/execpolicy-loader/src/tests.rs`
- Windows companion: `84780e92c0^:codex-rs/execpolicy-loader/src/exec_policy_windows_tests.rs`

Names were extracted mechanically from `#[test]` and `#[tokio::test]` attributes, then checked by exact `fn <name>` searches in canonical `4fc0bec22`. An exact-name match is not, by itself, the ownership conclusion: the tables also record the assertion contract. `current-equivalent` is used only where a current test covers the same production boundary, inputs relevant to that boundary, and the complete expected outcome. A suite count alone is never treated as historical coverage.

Execution evidence codes refer to canonical macOS validations already recorded in `.codex/pm-progress.md`:

| Code | Canonical tranche / merge | Relevant execution evidence |
|---|---|---|
| E49 | code-health-49 / `ca84124bc` | loader owner 14/14; permissions 32/32 |
| E52 | code-health-52 / `a9bc8a7b9` | eight config-owner exact tests 1/1 each; config exec-policy 15/15 |
| E54 | code-health-54 / `7259e02cf` | requested-amendment helper 7/7; permissions 39/39 |
| E55 | code-health-55 / `5e8604364` | selected 1/1 + 2/2; permissions 42/42 |
| E57 | code-health-57 / `a8fbf734a` | heredoc 7/7; permissions 49/49 |
| E58 | code-health-58 / `bada5d8df` | manager 2/2; permissions 51/51 |
| E59 | code-health-59 / `b5c93e282` | multi-segment 2/2; permissions 53/53 |
| E60 | code-health-60 / `2bda9da44` | dangerous fallback exact filters 1/1; permissions 57/57; Windows branch not executed on macOS |
| E61 | code-health-61 / `61ed96bfb` | automatic amendment 6/6; permissions 63/63 |
| E62 | code-health-62 / `68e114ac2` | host adapter 2/2; permissions 65/65 |
| E63 | code-health-63 / `974b78e3d` | justification 1/1; permissions 66/66 |
| E64 | code-health-64 / `e1a96b398` | requested-prefix adapter 2/2 + 2/2; permissions 70/70 |
| E65 | code-health-65 / `06c761be46` | sandbox override 2/2 + 2/2; permissions 74/74 |
| E66 | code-health-66 / `9f494afc9` | direct decisions 1/1 each; permissions 77/77 |
| E67 | code-health-67 / `da7259ea8` | managed profiles 1/1 each; permissions 79/79 |
| E68 | code-health-68 / `e8ba763ee` | mixed precedence 1/1 each; permissions 81/81 |

Path abbreviations:

- `config/layers` = `codex-rs/config/src/runtime/layer_stacks.rs`
- `config/loader` = `codex-rs/config/src/runtime/config_loader_tests.rs`
- `permissions/loader` = `codex-rs/permissions-service/src/exec_policy_loader/tests.rs`
- `permissions/policy` = `codex-rs/permissions-service/src/exec_policy.rs`
- `permissions/manager` = `codex-rs/permissions-service/src/exec_policy_manager.rs`

## Main historical file: exact 76

| # | Historical name | Source/platform | Current owner/test or complete equivalent evidence | Status | Execution / tranche |
|---:|---|---|---|---|---|
| 1 | `child_uses_parent_exec_policy_when_layer_stack_matches` | main / cross-platform | `config/layers` exact test; same parent/child matching layer-stack policy reuse assertion. | migrated | E52, macOS canonical |
| 2 | `child_uses_parent_exec_policy_when_non_exec_policy_layers_differ` | main / cross-platform | `config/layers` exact test; same non-exec layer difference and shared exec-policy assertion. | migrated | E52, macOS canonical |
| 3 | `child_does_not_use_parent_exec_policy_when_ignore_rules_differs` | main / cross-platform | `config/layers` exact test; same differing ignore-rules input and non-reuse assertion. | migrated | E52, macOS canonical |
| 4 | `child_does_not_use_parent_exec_policy_when_requirements_exec_policy_differs` | main / cross-platform | `config/layers` exact test; same requirements-policy difference and non-reuse assertion. | migrated | E52, macOS canonical |
| 5 | `returns_empty_policy_when_no_policy_files_exist` | main / cross-platform | `permissions/loader` exact test; same empty directory and empty policy result. | migrated | E49, macOS canonical |
| 6 | `rules_path_file_returns_read_dir_error` | main / cross-platform | `permissions/loader` exact test; same file-at-rules-path input and read-dir error. | migrated | E49, macOS canonical |
| 7 | `collect_policy_files_returns_empty_when_dir_missing` | main / cross-platform | `permissions/loader` exact test; same missing directory and empty collection. | migrated | E49, macOS canonical |
| 8 | `format_exec_policy_error_with_source_renders_range` | main / cross-platform | `permissions/loader` exact test; same source/range formatted error. | migrated | E49, macOS canonical |
| 9 | `parse_starlark_line_from_message_extracts_path_and_line` | main / cross-platform | `permissions/loader` exact test; same path/line message extraction. | migrated | E49, macOS canonical |
| 10 | `parse_starlark_line_from_message_rejects_zero_line` | main / cross-platform | `permissions/loader` exact test; same zero-line rejection. | migrated | E49, macOS canonical |
| 11 | `loads_policies_from_policy_subdirectory` | main / cross-platform | `permissions/loader` exact test; same policy subdirectory discovery and rule load. | migrated | E49, macOS canonical |
| 12 | `merges_requirements_exec_policy_network_rules` | main / cross-platform | `permissions/loader` exact test; same requirements overlay and denied-domain merge assertion. | migrated | E49, macOS canonical |
| 13 | `preserves_host_executables_when_requirements_overlay_is_present` | main / cross-platform | `permissions/loader` exact test; same host executable plus requirements overlay and preserved path. | migrated | E49, macOS canonical |
| 14 | `ignores_policies_outside_policy_dir` | main / cross-platform | `permissions/loader` exact test; same root-level rule exclusion. | migrated | E49, macOS canonical |
| 15 | `ignores_policy_files_when_config_stack_disables_exec_policy_rules` | main / cross-platform | `permissions/loader` exact test; same disabled rule-loading layer and empty result. | migrated | E49, macOS canonical |
| 16 | `ignore_user_project_rules_keeps_system_policy_files` | main / cross-platform | `permissions/loader` exact test; same system/user-project split and retained system rule. | migrated | E49, macOS canonical |
| 17 | `ignores_rules_from_untrusted_project_layers` | main / cross-platform | `permissions/loader` exact test; same untrusted project input and ignored rule. | migrated | E49, macOS canonical |
| 18 | `loads_policies_from_multiple_config_layers` | main / cross-platform | `permissions/loader` exact test; same multi-layer inputs and merged rules. | migrated | E49, macOS canonical |
| 19 | `evaluates_bash_lc_inner_commands` | main / cross-platform | `permissions/policy` exact test; same wrapper, inner `rm`, Forbidden rule and exact wrapper reason. | migrated | E55, macOS canonical |
| 20 | `commands_for_exec_policy_falls_back_for_empty_shell_script` | main / cross-platform | `permissions/policy` exact test; same empty `bash -lc` and full fallback DTO. | migrated | E55, macOS canonical |
| 21 | `commands_for_exec_policy_falls_back_for_whitespace_shell_script` | main / cross-platform | `permissions/policy` exact test; same whitespace wrapper and full fallback DTO. | migrated | E55, macOS canonical |
| 22 | `ignore_user_config_keeps_user_policy_files` | main / cross-platform | `config/loader` exact test; same ignored user config versus retained user policy file. | migrated | E52, macOS canonical |
| 23 | `evaluates_heredoc_script_against_prefix_rules` | main / cross-platform | `permissions/policy` exact test; same heredoc prefix, Allow policy and bypass result. | migrated | E57, macOS canonical |
| 24 | `omits_auto_amendment_for_heredoc_fallback_prompts` | main / cross-platform | `permissions/policy` exact test; same complex heredoc fallback, NeedsApproval and no amendment. | migrated | E57, macOS canonical |
| 25 | `drops_requested_amendment_for_heredoc_fallback_prompts_when_it_wont_match` | main / cross-platform | `permissions/policy` exact test; same nonmatching requested prefix and suppressed amendment. | migrated | E57, macOS canonical |
| 26 | `drops_requested_amendment_for_heredoc_fallback_prompts_when_it_matches` | main / cross-platform | `permissions/policy` exact test; same matching requested prefix and complex-parse suppression. | migrated | E57, macOS canonical |
| 27 | `heredoc_with_variable_assignment_is_not_reduced_to_allowed_prefix` | main / non-Windows | `permissions/policy` exact `cfg(not(windows))` test; same assignment/heredoc wrapper, no bypass and wrapper amendment. | migrated | E57, macOS canonical |
| 28 | `heredoc_redirect_without_escalation_runs_inside_sandbox` | main / cross-platform | `permissions/policy` exact test; same redirect, workspace UseDefault, Skip/no bypass and wrapper amendment. | migrated | E57, macOS canonical |
| 29 | `heredoc_redirect_with_escalation_requires_approval` | main / cross-platform | `permissions/policy` exact test; same redirect, RequireEscalated, NeedsApproval and wrapper amendment. | migrated | E57, macOS canonical |
| 30 | `justification_is_included_in_forbidden_exec_approval_requirement` | main / cross-platform | `permissions/policy` exact test; same `rm` Forbidden policy, justification and complete rendered reason. | migrated | E63, macOS canonical |
| 31 | `exec_approval_requirement_prefers_execpolicy_match` | main / cross-platform | Equivalent: `proposed_execpolicy_amendment_is_omitted_when_policy_prompts` uses the same `rm` Prompt rule, OnRequest, DangerFullAccess and asserts the complete NeedsApproval reason plus no amendment. | current-equivalent | E61, macOS canonical |
| 32 | `absolute_path_exec_approval_requirement_matches_host_executable_rules` | main / cross-platform | `permissions/policy` exact test; same allowed absolute `git` path mapping, Skip/bypass and no amendment. | migrated | E62, macOS canonical |
| 33 | `absolute_path_exec_approval_requirement_ignores_disallowed_host_executable_paths` | main / cross-platform | `permissions/policy` exact test; same disallowed same-basename path, no bypass and original absolute amendment. | migrated | E62, macOS canonical |
| 34 | `requested_prefix_rule_can_approve_absolute_path_commands` | main / cross-platform | No complete equivalent. Current `request_rule_uses_prefix_rule` proves requested-prefix projection only for bare `cargo`; host tests prove absolute executable rule mapping but do not combine absolute `cargo`, requested `cargo install`, UnlessTrusted and the exact requested amendment. | residual | Not executed as a current contract; needs follow-up |
| 35 | `exec_approval_requirement_respects_approval_policy` | main / cross-platform | Equivalent: `dangerous_command_forbidden_in_external_sandbox_when_policy_matches` exercises an explicit Prompt rule under `Never`, where the otherwise permissive disabled/external fallback is overridden, and asserts the identical complete conflict reason. | current-equivalent | E60, macOS canonical |
| 36 | `unmatched_granular_policy_still_prompts_for_restricted_sandbox_escalation` | main / cross-platform | `permissions/policy` exact direct-helper test; same Granular inputs, managed read-only/restricted escalation and Prompt. | migrated | E66, macOS canonical |
| 37 | `unmatched_on_request_uses_split_filesystem_policy_for_escalation_prompts` | main / cross-platform | `permissions/policy` exact direct-helper test; same Disabled profile plus separately Restricted filesystem policy and Prompt. | migrated | E66, macOS canonical |
| 38 | `known_safe_on_request_still_prompts_for_restricted_sandbox_escalation` | main / cross-platform | `permissions/policy` exact direct-helper test; same safe `echo`, workspace-write restricted escalation and Prompt. | migrated | E66, macOS canonical |
| 39 | `managed_cwd_write_profile_is_not_read_only` | main / cross-platform | `permissions/policy` exact helper test; same Root read + ProjectRoots write entries, managed profile, cwd and false result. | migrated | E67, macOS canonical |
| 40 | `managed_unresolvable_write_profile_is_still_read_only` | main / cross-platform | `permissions/policy` exact helper test; same unknown future write path and conservative true result. | migrated | E67, macOS canonical |
| 41 | `exec_approval_requirement_prompts_for_inline_additional_permissions_under_on_request` | main / cross-platform | `permissions/policy` exact adapter test; same touch wrapper, additional permissions, NeedsApproval and lowered amendment. | migrated | E65, macOS canonical |
| 42 | `exec_approval_requirement_prompts_for_known_safe_escalation_under_on_request` | main / cross-platform | `permissions/policy` exact adapter test; same safe echo escalation, NeedsApproval and amendment. | migrated | E65, macOS canonical |
| 43 | `exec_approval_requirement_rejects_known_safe_escalation_when_granular_sandbox_is_disabled` | main / cross-platform | `permissions/policy` exact adapter test; same granular gate and complete sandbox-rejection reason. | migrated | E65, macOS canonical |
| 44 | `exec_approval_requirement_rejects_unmatched_sandbox_escalation_when_granular_sandbox_is_disabled` | main / cross-platform | `permissions/policy` exact adapter test; same unmatched command/read-only escalation and complete rejection. | migrated | E65, macOS canonical |
| 45 | `mixed_rule_and_sandbox_prompt_prioritizes_rule_for_rejection_decision` | main / cross-platform | `permissions/policy` exact test; same mixed inputs; historical weak assertion strengthened to complete rule reason and no amendment. | migrated | E68, macOS canonical |
| 46 | `mixed_rule_and_sandbox_prompt_rejects_when_granular_rules_are_disabled` | main / cross-platform | `permissions/policy` exact test; same mixed inputs and complete rules-disabled Forbidden reason. | migrated | E68, macOS canonical |
| 47 | `exec_approval_requirement_falls_back_to_heuristics` | main / cross-platform | Equivalent: `proposed_execpolicy_amendment_is_present_for_single_command_without_policy_match` has identical `cargo build`, UnlessTrusted, read-only, no policy and complete NeedsApproval/amendment. | current-equivalent | E61, macOS canonical |
| 48 | `empty_bash_lc_script_falls_back_to_original_command` | main / cross-platform | `permissions/policy` exact adapter test; same wrapper, NeedsApproval and original argv amendment. | migrated | E64, macOS canonical |
| 49 | `whitespace_bash_lc_script_falls_back_to_original_command` | main / cross-platform | `permissions/policy` exact adapter test; same whitespace wrapper and complete original amendment. | migrated | E64, macOS canonical |
| 50 | `request_rule_uses_prefix_rule` | main / cross-platform | `permissions/policy` exact adapter test; same requested `cargo install`, escalation and complete amendment. | migrated | E64, macOS canonical |
| 51 | `request_rule_falls_back_when_prefix_rule_does_not_approve_all_commands` | main / cross-platform | `permissions/policy` exact adapter test; same multi-command input and fallback `rm -rf /tmp/codex` amendment. | migrated | E64, macOS canonical |
| 52 | `heuristics_apply_when_other_commands_match_policy` | main / cross-platform | Equivalent: `proposed_execpolicy_amendment_uses_first_no_match_in_multi_command_scripts` has the same two-segment contract—first segment explicit Allow, second unmatched Prompt—and complete NeedsApproval amendment for the second segment. Parser/operator coverage is separately owned. | current-equivalent | E61, macOS canonical |
| 53 | `append_execpolicy_amendment_updates_policy_and_file` | main / cross-platform | `permissions/manager` exact test; same manager update plus file/in-memory assertions, strengthened against an Allow fallback false positive. | migrated | E58, macOS canonical |
| 54 | `append_execpolicy_amendment_rejects_empty_prefix` | main / cross-platform | `permissions/manager` exact test; same empty prefix and wrapped AppendRule error. | migrated | E58, macOS canonical |
| 55 | `proposed_execpolicy_amendment_is_present_for_single_command_without_policy_match` | main / cross-platform | `permissions/policy` exact test; same single no-match NeedsApproval amendment. | migrated | E61, macOS canonical |
| 56 | `proposed_execpolicy_amendment_is_omitted_when_policy_prompts` | main / cross-platform | `permissions/policy` exact test; same policy Prompt reason and suppressed amendment. | migrated | E61, macOS canonical |
| 57 | `proposed_execpolicy_amendment_is_present_for_multi_command_scripts` | main / cross-platform | `permissions/policy` exact test; same parsed script and first prompting command amendment. | migrated | E61, macOS canonical |
| 58 | `proposed_execpolicy_amendment_uses_first_no_match_in_multi_command_scripts` | main / cross-platform | `permissions/policy` exact test; same explicit Allow then no-match selection. | migrated | E61, macOS canonical |
| 59 | `proposed_execpolicy_amendment_is_present_when_heuristics_allow` | main / cross-platform | `permissions/policy` exact test; same safe echo Skip/no bypass with amendment. | migrated | E61, macOS canonical |
| 60 | `proposed_execpolicy_amendment_is_suppressed_when_policy_matches_allow` | main / cross-platform | `permissions/policy` exact test; same explicit Allow, bypass and no amendment. | migrated | E61, macOS canonical |
| 61 | `multi_segment_shell_requires_policy_allow_for_every_segment_to_bypass_sandbox` | main / cross-platform | `permissions/policy` exact test; same three segments, partial policy and false bypass under both approval modes. | migrated | E59, macOS canonical |
| 62 | `multi_segment_shell_bypasses_sandbox_when_every_segment_matches_policy_allow` | main / cross-platform | `permissions/policy` exact test; same all-segment Allow set and true bypass. | migrated | E59, macOS canonical |
| 63 | `derive_requested_execpolicy_amendment_returns_none_for_missing_prefix_rule` | main / cross-platform | `permissions/policy` exact helper test; same missing prefix and None. | migrated | E54, macOS canonical |
| 64 | `derive_requested_execpolicy_amendment_returns_none_for_empty_prefix_rule` | main / cross-platform | `permissions/policy` exact helper test; same empty prefix and None. | migrated | E54, macOS canonical |
| 65 | `derive_requested_execpolicy_amendment_returns_none_for_exact_banned_prefix_rule` | main / cross-platform | `permissions/policy` exact helper test; same exact banned Python prefix and None. | migrated | E54, macOS canonical |
| 66 | `derive_requested_execpolicy_amendment_returns_none_for_windows_and_pypy_variants` | main / cross-platform | `permissions/policy` exact helper table; same Windows/PyPy variants and None. | migrated | E54, macOS canonical |
| 67 | `derive_requested_execpolicy_amendment_returns_none_for_shell_and_powershell_variants` | main / cross-platform | `permissions/policy` exact helper table; same shell/PowerShell variants and None. | migrated | E54, macOS canonical |
| 68 | `derive_requested_execpolicy_amendment_allows_non_exact_banned_prefix_rule_match` | main / cross-platform | `permissions/policy` exact helper test; same longer Python command and retained amendment. | migrated | E54, macOS canonical |
| 69 | `derive_requested_execpolicy_amendment_returns_none_when_policy_matches` | main / cross-platform | `permissions/policy` exact helper test; same Prompt/Allow/Forbidden match loop and None. | migrated | E54, macOS canonical |
| 70 | `dangerous_rm_rf_requires_approval_in_danger_full_access` | main / cross-platform | `permissions/policy` exact test; same `rm -rf`, DangerFullAccess and complete approval/amendment. | migrated | E60, macOS canonical |
| 71 | `verify_approval_requirement_for_unsafe_powershell_command` | main / mixed platform | `permissions/policy` exact test always runs the two managed-read-only `rm` outcomes; its unsafe PowerShell assertion is `cfg(windows)` and has no macOS execution evidence. Historical installed-`pwsh` early return was removed. | migrated | E60: cross-platform residual executed; Windows branch not executed |
| 72 | `dangerous_command_allowed_when_sandbox_is_explicitly_disabled` | main / cross-platform | `permissions/policy` exact test; same dangerous command, Never + external sandbox and complete Skip/amendment. | migrated | E60, macOS canonical |
| 73 | `dangerous_command_forbidden_in_external_sandbox_when_policy_matches` | main / cross-platform | `permissions/policy` exact test; same explicit Prompt precedence under Never and complete conflict reason. | migrated | E60, macOS canonical |
| 74 | `exec_policies_only_load_from_trusted_project_layers` | main / cross-platform | `config/loader` exact test; same trusted/untrusted project layer policy load boundary. | migrated | E52, macOS canonical |
| 75 | `exec_policies_require_project_trust_without_config_toml` | main / cross-platform | `config/loader` exact test; same absent config and project-trust requirement. | migrated | E52, macOS canonical |
| 76 | `exec_policy_warnings_ignore_untrusted_project_rules_without_config_toml` | main / cross-platform | `config/loader` exact test; same warning filtering for untrusted rules without config. | migrated | E52, macOS canonical |

Main subtotal: **76 unique = 71 migrated + 4 current-equivalent + 1 residual**.

Owner-group subtotal: **8 config + 14 loader + 54 permissions/manager = 76**. The 54 permissions/manager rows resolve to **49 exact current names + 4 complete equivalents + 1 residual**.

## Windows companion: exact 5

None of these five historical names exists in canonical current sources. macOS canonical execution is not Windows execution. Current shell-utils tests provide partial parser/classifier evidence where noted, but none proves the historical full permissions boundary.

| # | Historical name | Source/platform | Current owner/test or equivalent evidence | Status | Execution / tranche |
|---:|---|---|---|---|---|
| W1 | `evaluates_powershell_inner_commands_against_prompt_rules` | Windows companion / Windows | Partial only: shell-utils parses PowerShell commands; cross-platform policy tests prove Prompt + Never generally. No Windows adapter test combines `powershell.exe -NoProfile -Command "echo blocked"`, inner `echo` Prompt matching, DangerFullAccess and the complete conflict reason. | residual | Platform-gated; not executed on macOS |
| W2 | `evaluates_powershell_inner_commands_against_allow_rules` | Windows companion / Windows | Partial only: `shell-utils::powershell::tests::parses_plain_powershell_commands` proves Windows parsing, and generic Allow tests prove bypass. No Windows adapter test proves inner `echo` Allow matching with complete Skip/bypass/no-amendment output. | residual | Parser test is `cfg(windows)`; no macOS Windows evidence |
| W3 | `commands_for_exec_policy_parses_powershell_shell_wrapper` | Windows companion / Windows | Partial only: `shell-utils::powershell::tests::parses_plain_powershell_commands` uses the same wrapper shape and inner words, but does not assert the permissions DTO field `command_origin: PowerShell`. | residual | Current parser test is `cfg(windows)`; not executed on macOS |
| W4 | `unmatched_safe_powershell_words_are_allowed` | Windows companion / Windows | Partial only: `direct_powershell_words_use_windows_safelist` uses exact `Get-Content Cargo.toml` words and checks the Windows safelist branch, but no direct permissions decision test preserves the full UnlessTrusted/read-only/context input and `Decision::Allow`. | residual | macOS branch asserts the non-Windows result; Windows branch not executed |
| W5 | `unmatched_dangerous_powershell_inner_commands_require_approval` | Windows companion / Windows | Partial only: Windows dangerous-command tests classify `Remove-Item test -Force`; E60 has a different Windows-gated unsafe wrapper. No test proves parsing this wrapper to the inner command and the complete NeedsApproval inner-command amendment. | residual | Platform-gated; not executed on macOS |

Windows subtotal: **5 unique = 0 migrated + 0 complete current-equivalent + 5 residual**.

## Mechanical checks and final totals

The extraction commands used the exact historical blobs:

```sh
git show 84780e92c0^:codex-rs/execpolicy-loader/src/tests.rs |
  awk '/^#\[(tokio::)?test\]/{want=1;next} want&&/^(async )?fn /{...}'

git show 84780e92c0^:codex-rs/execpolicy-loader/src/exec_policy_windows_tests.rs |
  awk '/^#\[(tokio::)?test\]/{want=1;next} want&&/^(async )?fn /{...}'
```

Results:

- main extracted rows: **76**
- main unique names: **76**
- Windows extracted rows: **5**
- Windows unique names: **5**
- overlap between main and Windows names: **0**
- grand total: **81 unique**
- canonical exact-name search: main **71 present / 5 absent**; Windows **0 present / 5 absent**
- absent main names: four complete equivalents documented in rows 31, 35, 47 and 52; one residual in row 34
- final status total: **71 migrated + 4 current-equivalent + 6 residual = 81**

## Residuals and recommended follow-ups

### Cross-platform residual: requested prefix with absolute executable

Restore only `requested_prefix_rule_can_approve_absolute_path_commands` in `permissions/policy`, using the current full adapter fixture and the historical inputs:

- absolute host `cargo` path
- command `cargo install cargo-insta`
- requested prefix `cargo install`
- UnlessTrusted + read-only + UseDefault
- complete NeedsApproval with requested-prefix amendment

Validation: exact 1/1, full permissions-service, command-service `unified_exec`, permissions lib check, fixed reviewer, target rustfmt and `git diff --check`.

### Windows residual tranche

Restore the five companion contracts in a Windows-gated permissions test module without copying shell-utils parser/classifier tables. Reuse the current adapter/direct helpers and assert:

1. inner Prompt rule + Never -> exact Forbidden reason;
2. inner Allow rule -> complete Skip/bypass/no-amendment;
3. `commands_for_exec_policy` -> exact inner commands, non-complex flag and PowerShell origin;
4. safe inner words + full unmatched context -> `Decision::Allow`;
5. dangerous `Remove-Item` wrapper -> complete NeedsApproval with inner-command amendment.

Recommended validation environment: native Windows CI/worker with Windows PowerShell available. Require selected 5/5, full permissions-service Windows suite, shell-utils Windows suite (including the real parser test), command-service `unified_exec`, permissions lib check, reviewer Pass and `git diff --check`. Until that runs, these rows remain residual; Linux/macOS parser or classifier results must not be reported as Windows execution.
