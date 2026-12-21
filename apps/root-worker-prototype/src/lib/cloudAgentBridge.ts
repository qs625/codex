// Renderer-side adapter from the cloud-agent IPC channels to `CloudAgentApi`.
//
// Main returns typed results; this module only normalizes payloads and never
// invents data. A missing bridge (older capsule) degrades to `unreachable`.

import {
  botSetupPollFromPayload,
  botSetupStartFromPayload,
  deviceAuthFromPayload,
  normalizeInstance,
  normalizeInstanceList,
  normalizeProfileList,
  type CloudAgentApi,
  type CloudAgentBuiltinModel,
  type CloudAgentFailure,
  type CloudAgentResult,
  type CloudAgentSpawnInput,
} from "./cloudAgent";
import { toErrorMessage } from "./shared";

type Bridge = {
  listCloudAgentInstances?: () => Promise<unknown>;
  listCloudAgentProfiles?: () => Promise<unknown>;
  listCloudAgentBuiltinModels?: () => Promise<unknown>;
  spawnCloudAgentInstance?: (input: CloudAgentSpawnInput) => Promise<unknown>;
  getCloudAgentInstance?: (threadId: string) => Promise<unknown>;
  startCloudAgentBotSetup?: (name: string) => Promise<unknown>;
  pollCloudAgentBotSetup?: (setupId: string) => Promise<unknown>;
  deleteCloudAgentInstance?: (threadId: string) => Promise<unknown>;
  resumeCloudAgentInstance?: (threadId: string) => Promise<unknown>;
  beginCloudAgentUserAuth?: (profileName: string) => Promise<unknown>;
  pollCloudAgentUserAuth?: (profileName: string) => Promise<unknown>;
};

type RawResult = {
  ok: boolean;
  code?: string;
  message?: string;
  missing?: string[];
  tool?: string;
  available?: string[];
  threadId?: string;
  stage?: string;
  structured?: unknown;
  content?: unknown;
};

function isRawResult(value: unknown): value is RawResult {
  return Boolean(value && typeof value === "object" && "ok" in value);
}

function failureOf(value: RawResult): CloudAgentFailure {
  return {
    ok: false,
    code: value.code || "unknown",
    message: value.message || "cloud agent request failed",
    missing: value.missing,
    tool: value.tool,
    available: value.available,
    threadId: typeof value.threadId === "string" ? value.threadId : undefined,
    stage: typeof value.stage === "string" ? value.stage : undefined,
  };
}

function structuredOf(value: RawResult): unknown {
  return value.structured ?? null;
}

/// A tool that answered but returned no parseable payload is an error, not an
/// empty list: showing "no agents" would hide a real protocol mismatch.
function requireStructured(raw: RawResult): CloudAgentFailure | null {
  if (raw.structured === null || raw.structured === undefined) {
    return {
      ok: false,
      code: "invalid_response",
      message: "control service returned no structured payload",
    };
  }
  return null;
}

async function invoke(
  call: (() => Promise<unknown>) | undefined,
): Promise<RawResult> {
  if (!call) {
    return {
      ok: false,
      code: "unreachable",
      message: "cloud agent bridge is unavailable in this build",
    };
  }
  try {
    const result = await call();
    if (isRawResult(result)) {
      return result;
    }
    return { ok: false, code: "invalid_response", message: "unexpected response" };
  } catch (error) {
    return {
      ok: false,
      code: "unreachable",
      message: toErrorMessage(error),
    };
  }
}

function map<T>(
  raw: RawResult,
  project: (structured: unknown) => T,
): CloudAgentResult<T> {
  if (!raw.ok) {
    return failureOf(raw);
  }
  return { ok: true, data: project(structuredOf(raw)) };
}

function projectRequired<T>(
  raw: RawResult,
  project: (structured: unknown) => T,
): CloudAgentResult<T> {
  if (!raw.ok) {
    return failureOf(raw);
  }
  const missing = requireStructured(raw);
  if (missing) {
    return missing;
  }
  return { ok: true, data: project(structuredOf(raw)) };
}

function builtinModelString(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

function builtinModelNumber(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

/// Projects the control service's builtin model catalog (single normalization
/// layer; electron passes the proxy body through verbatim).
///
/// Accepts the OpenAI list shape `{ data: [...] }` as well as `{ models: [...] }`
/// (or a bare array), and both snake_case (proxy wire) and camelCase field
/// names. Empty ids are dropped; missing numeric limits become null rather than
/// invented defaults; displayName falls back to the id.
export function normalizeBuiltinModelList(structured: unknown): CloudAgentBuiltinModel[] {
  const value = (structured ?? {}) as Record<string, unknown>;
  const raw = Array.isArray(structured)
    ? structured
    : Array.isArray(value.data)
      ? value.data
      : Array.isArray(value.models)
        ? value.models
        : [];
  const models: CloudAgentBuiltinModel[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object") {
      continue;
    }
    const entry = item as Record<string, unknown>;
    const id = builtinModelString(entry.id);
    if (!id) {
      continue;
    }
    const displayName =
      builtinModelString(entry.displayName ?? entry.display_name) || id;
    models.push({
      id,
      displayName,
      contextWindow: builtinModelNumber(
        entry.contextWindow ?? entry.context_window,
      ),
      maxContextWindow: builtinModelNumber(
        entry.maxContextWindow ?? entry.max_context_window,
      ),
    });
  }
  return models;
}

export function createCloudAgentBridgeApi(
  bridge: Bridge | undefined = typeof window === "undefined"
    ? undefined
    : (window.codexDesktop as unknown as Bridge),
): CloudAgentApi {
  return {
    listInstances: async () =>
      projectRequired(
        await invoke(bridge?.listCloudAgentInstances?.bind(bridge)),
        normalizeInstanceList,
      ),
    listProfiles: async () =>
      projectRequired(
        await invoke(bridge?.listCloudAgentProfiles?.bind(bridge)),
        normalizeProfileList,
      ),
    listBuiltinModels: async () =>
      projectRequired(
        await invoke(bridge?.listCloudAgentBuiltinModels?.bind(bridge)),
        normalizeBuiltinModelList,
      ),
    spawnInstance: async (input) =>
      map(
        await invoke(() =>
          bridge?.spawnCloudAgentInstance
            ? bridge.spawnCloudAgentInstance(input)
            : Promise.resolve(undefined),
        ),
        (structured) => {
          const value = (structured ?? {}) as Record<string, unknown>;
          return {
            threadId:
              typeof value.threadId === "string"
                ? value.threadId
                : typeof value.thread_id === "string"
                  ? value.thread_id
                  : "",
            ...(typeof value.status === "string" && value.status
              ? { status: value.status }
              : {}),
          };
        },
      ),
    getInstance: async (threadId) =>
      projectRequired(
        await invoke(() =>
          bridge?.getCloudAgentInstance
            ? bridge.getCloudAgentInstance(threadId)
            : Promise.resolve(undefined),
        ),
        normalizeInstance,
      ),
    startBotSetup: async (name) =>
      projectRequired(
        await invoke(() =>
          bridge?.startCloudAgentBotSetup
            ? bridge.startCloudAgentBotSetup(name)
            : Promise.resolve(undefined),
        ),
        botSetupStartFromPayload,
      ),
    pollBotSetup: async (setupId) =>
      map(
        await invoke(() =>
          bridge?.pollCloudAgentBotSetup
            ? bridge.pollCloudAgentBotSetup(setupId)
            : Promise.resolve(undefined),
        ),
        botSetupPollFromPayload,
      ),
    deleteInstance: async (threadId) =>
      map(
        await invoke(() =>
          bridge?.deleteCloudAgentInstance
            ? bridge.deleteCloudAgentInstance(threadId)
            : Promise.resolve(undefined),
        ),
        (structured) => {
          const value = (structured ?? {}) as Record<string, unknown>;
          return {
            threadId:
              typeof value.threadId === "string"
                ? value.threadId
                : typeof value.thread_id === "string"
                  ? value.thread_id
                  : threadId,
            deleted: value.deleted === true,
          };
        },
      ),
    resumeInstance: async (threadId) =>
      map(
        await invoke(() =>
          bridge?.resumeCloudAgentInstance
            ? bridge.resumeCloudAgentInstance(threadId)
            : Promise.resolve(undefined),
        ),
        (structured) => {
          const value = (structured ?? {}) as Record<string, unknown>;
          return {
            threadId:
              typeof value.threadId === "string"
                ? value.threadId
                : typeof value.thread_id === "string"
                  ? value.thread_id
                  : threadId,
            status: typeof value.status === "string" ? value.status : "",
            resumed: value.resumed === true,
          };
        },
      ),
    beginUserAuth: async (profileName) =>
      map(
        await invoke(() =>
          bridge?.beginCloudAgentUserAuth
            ? bridge.beginCloudAgentUserAuth(profileName)
            : Promise.resolve(undefined),
        ),
        deviceAuthFromPayload,
      ),
    pollUserAuth: async (profileName) =>
      map(
        await invoke(() =>
          bridge?.pollCloudAgentUserAuth
            ? bridge.pollCloudAgentUserAuth(profileName)
            : Promise.resolve(undefined),
        ),
        deviceAuthFromPayload,
      ),
  };
}
