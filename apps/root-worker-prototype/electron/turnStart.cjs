function buildTurnStartParams(payload, input) {
  return {
    threadId: payload.threadId,
    input,
    model: payload.model ?? undefined,
    modelProvider: payload.modelProvider ?? undefined,
    effort: payload.effort ?? undefined,
    ...(Object.prototype.hasOwnProperty.call(payload, "serviceTier")
      ? { serviceTier: payload.serviceTier }
      : {}),
  };
}

function mergeRuntimeOverride(previousRuntime, payload) {
  const runtime = {
    model: payload.model ?? previousRuntime?.model ?? null,
    modelProvider:
      payload.modelProvider ?? previousRuntime?.modelProvider ?? null,
    reasoningEffort: payload.effort ?? previousRuntime?.reasoningEffort ?? null,
  };
  if (Object.prototype.hasOwnProperty.call(payload, "serviceTier")) {
    return { ...runtime, serviceTier: payload.serviceTier ?? null };
  }
  if (
    Object.prototype.hasOwnProperty.call(previousRuntime ?? {}, "serviceTier")
  ) {
    return { ...runtime, serviceTier: previousRuntime.serviceTier ?? null };
  }
  return runtime;
}

function resolveRuntimeForResume(
  existingRuntime,
  resume,
  hasCommittedRunConfig = false,
) {
  if (existingRuntime?.localOverride && !hasCommittedRunConfig) {
    return existingRuntime;
  }
  const runtime = {
    model: resume.model ?? null,
    modelProvider: resume.modelProvider ?? null,
    reasoningEffort: resume.reasoningEffort ?? null,
  };
  if (Object.prototype.hasOwnProperty.call(resume, "serviceTier")) {
    return { ...runtime, serviceTier: resume.serviceTier ?? null };
  }
  if (
    Object.prototype.hasOwnProperty.call(existingRuntime ?? {}, "serviceTier")
  ) {
    return { ...runtime, serviceTier: existingRuntime.serviceTier ?? null };
  }
  return runtime;
}

function applyThreadRuntimeOverlay(thread, runtime) {
  return {
    ...thread,
    model: resolveRuntimeOverlayField(runtime, thread, "model"),
    modelProvider: resolveRuntimeOverlayField(runtime, thread, "modelProvider"),
    reasoningEffort: resolveRuntimeOverlayField(
      runtime,
      thread,
      "reasoningEffort",
    ),
    ...resolveServiceTierOverlay(runtime, thread),
  };
}

function resolveServiceTierOverlay(runtime, thread) {
  if (
    runtime?.localOverride &&
    Object.prototype.hasOwnProperty.call(runtime, "serviceTier")
  ) {
    return { serviceTier: runtime.serviceTier ?? null };
  }
  if (Object.prototype.hasOwnProperty.call(thread, "serviceTier")) {
    return { serviceTier: thread.serviceTier ?? null };
  }
  if (Object.prototype.hasOwnProperty.call(runtime ?? {}, "serviceTier")) {
    return { serviceTier: runtime.serviceTier ?? null };
  }
  return {};
}

function resolveRuntimeOverlayField(runtime, thread, field) {
  if (
    runtime?.localOverride &&
    Object.prototype.hasOwnProperty.call(runtime, field)
  ) {
    return runtime[field] ?? null;
  }
  return runtime?.[field] ?? thread[field] ?? null;
}

module.exports = {
  applyThreadRuntimeOverlay,
  buildTurnStartParams,
  mergeRuntimeOverride,
  resolveRuntimeForResume,
};
