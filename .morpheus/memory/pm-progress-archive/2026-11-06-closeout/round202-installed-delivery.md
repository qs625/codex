# Round202 installed delivery

Complete canonical Capsule producer succeeded, including frontend and release
app-server, source `98b40ae595f67dc75a1f817aa3d9bd49f3c267d4`.
Release `sha256:a51d77ed73d0dd8b1cfe9051a12482fbd99f79f9bdbbd25df5b398126f36e3cf`.
R202 file-level context fix and R200 lazy pending-request clones are installed.

The exact /self restart tool returned aborted at process replacement; the client
subsequently supplied its normal restart recovery input. Verification confirmed
control revision548758, Launcher22263 → payload31883 → app-server31891.
Candidate/actual source and complete manifest including metadata match.
Signature, entrypoint and app-server SHA256
48401f1d90bff1c0bd2cad6d8476e8c03afcf3161efa4858dd91cb717b877117 PASS.
Diagnostic null does not resolve the older same-release supervisor_retry issue.

After all development-owner/reviewer closing followups, formal six-Done baseline
was captured. After restart, full persisted statuses, model/provider/path,
rollout hashes/bytes and all event counts compare exactly equal. Active /self
resumed through normal recovery input.

Raw evidence: `/tmp/morpheus-round202-{capsule,before,after,verification,control}.json`
and `/tmp/morpheus-round202-build.log`. Verification reused round167 verifier
with only evidence basename replacement, retaining complete checks. R202's five
exact-base test failures and sandbox V8 artifact404 remain explicitly unresolved;
this delivery is not proof those gaps were fixed.

dsh had run as an exec-owned command and exited with the old app-server.
It was relaunched on the same5788 endpoint as an independent session PID32103,
using the same external runtime overlay and preserved credential store.
No live model request was sent. Browser must use its new bootstrap session,
then clear the URL before screenshots. Bootstrap logs are private0600.
Real dsh usage references had already been captured from an existing GLM session,
not a paid new request or fixture.
