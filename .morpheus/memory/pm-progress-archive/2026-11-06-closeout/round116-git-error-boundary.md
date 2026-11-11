# Round116 Git error boundary limited NO-GO

Dev2 clean base794423c8d, branch audit/round116-git-errors, clean at end.
Full history/exclusions searched by path/crate/symbol/variant/helper.
Old remote URL wrapper retirement, operations visibility narrowing and metadata
best-effort behavior are different closures. No previous complete errors
closure NO-GO found; this does not mean git-info was previously unaudited.
Owner and fixed reviewer independently agree: exact removable closure empty.

Four real producer responsibilities:

- GitCommand: nonzero process status, command/ExitStatus/lossy-trimmed stderr.
- GitOutputUtf8: successful command with invalid stdout, command and original
  FromUtf8Error source.
- NotAGitRepository: nontrue repository check or status128, original PathBuf.
- Io: command.output()? via derived From, despite no explicit Io constructor.

operations owns typed process/UTF8/repository errors; ensure/head selectively
map128 to NotRepo/None. Branch ref/upstream/count only map GitCommand to None,
propagating other errors. Root publicly exports the single typed error;
merge_base_with_head returns it. Real review_prompts BaseBranch caller passes
errors through anyhow to session handlers: None selects backup prompt, Err
emits user error and prevents review spawning. Collapsing errors changes
diagnostics and startup timing.

GitCommand payload serves diagnostic and typed control flow. Utf8 retains
explicit source; transparent Io Display/source delegates to the underlying
error rather than creating an ordinary source wrapper. Display-only current
user output does not prove typed/source authority unnecessary. No duplicate
error type, alias authority, serde or schema found.

Real test wiring: branch inline3 merge-base shared/upstream/missing cases and
root integration_tests; no demonstrated four-error/Display/source coverage.
review_prompts four inline tests are template assertions. errors/operations
have no separate tests. None were run; no recovery E2E claim.

No edits, Rust/Cargo/fmt/tests/build/cache, commit or Capsule requirement.
No API cost, no net benefit from variant/string/helper/derive rewriting.
Future reopening requires new producer retirement evidence, diagnostic/source
regression and appropriate branch/app debug validation. Not a whole git-info audit.
