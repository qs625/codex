"use strict";

/// Applies optional model/effort/serviceTier overrides to a freshly created
/// ACP thread through the adapter's config options. Shared by the UI
/// createThread handler (roots) and browserMcpAdapter.startAgentThread
/// (spawn_agent children) so both creation paths honor the same overrides.
async function applyAcpThreadRunConfig({
  acpThreadService,
  thread,
  providerId,
  model,
  reasoningEffort,
  serviceTier,
}) {
  const requestedModel = typeof model === "string" ? model.trim() : "";
  const requestedEffort =
    typeof reasoningEffort === "string" ? reasoningEffort.trim() : "";
  // Empty strings arrive from the new-thread form when model selection is
  // disabled for the provider; treat them as "not specified".
  const requestedServiceTier =
    typeof serviceTier === "string"
      ? (serviceTier.trim() || null)
      : (serviceTier ?? null);
  if (!requestedModel && !requestedEffort && requestedServiceTier == null) {
    return { thread, runConfig: null };
  }
  const applied = await acpThreadService.setRunConfig({
    threadId: thread.id,
    runConfig: {
      model: requestedModel,
      modelProvider: providerId,
      reasoningEffort: requestedEffort || null,
      serviceTier: requestedServiceTier,
    },
  });
  return {
    thread: {
      ...thread,
      model: applied?.runConfig?.model ?? thread.model ?? null,
      modelProvider: providerId,
      reasoningEffort: applied?.runConfig?.reasoningEffort ?? null,
      serviceTier:
        applied?.runConfig?.serviceTier ??
        requestedServiceTier ??
        thread.serviceTier ??
        null,
    },
    runConfig: applied?.runConfig ?? null,
  };
}

module.exports = {
  applyAcpThreadRunConfig,
};
