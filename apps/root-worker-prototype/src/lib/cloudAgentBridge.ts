// Renderer-side adapter from the cloud-agent IPC channels to `CloudAgentApi`.
//
// Main returns typed results; this module only normalizes payloads and never
// invents data. A missing bridge (older capsule) degrades to `unreachable`.

import {
  botSetupPollFromPayload,
  botSetupStartFromPayload,
  normalizeInstance,
  normalizeInstanceList,
  type CloudAgentApi,
  type CloudAgentBuiltinModel,
  type CloudAgentFailure,
  type CloudAgentResult,
} from "./cloudAgent";
import type {
  CloudAgentIpcBridge,
  CloudServer,
  CloudServerStatus,
} from "./cloud/contracts";
import { DEFAULT_CLOUD_SERVER_ID } from "./cloud/endpointResolver";
import { toErrorMessage } from "./shared";

type Bridge = CloudAgentIpcBridge;

type RawResult = {
  ok: boolean;
  code?: string;
  message?: string;
  status?: number;
  threadId?: string;
  structured?: unknown;
};

function isRawResult(value: unknown): value is RawResult {
  return Boolean(value && typeof value === "object" && "ok" in value);
}

function failureOf(value: RawResult): CloudAgentFailure {
  return {
    ok: false,
    code: value.code || "unknown",
    message: value.message || "cloud agent request failed",
    ...(typeof value.status === "number" ? { status: value.status } : {}),
    threadId: typeof value.threadId === "string" ? value.threadId : undefined,
  };
}

function structuredOf(value: RawResult): unknown {
  return value.structured ?? null;
}

function structuredThreadId(
  value: Record<string, unknown>,
  fallback: string,
): string {
  return typeof value.threadId === "string"
    ? value.threadId
    : typeof value.thread_id === "string"
      ? value.thread_id
      : fallback;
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
function normalizeBuiltinModelList(structured: unknown): CloudAgentBuiltinModel[] {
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

function serverString(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

function serverNullableString(value: unknown): string | null {
  return serverString(value) || null;
}

function serverNullableNumber(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function serverStatus(value: unknown): CloudServerStatus {
  const raw = serverString(value).toLowerCase();
  return raw === "online" || raw === "offline" || raw === "draining" ? raw : "offline";
}

/// Projects the control plane's `GET /api/servers` payload. Accepts `{servers:
/// [...]}` or a bare array; rows without a `serverId` are dropped. `serverId`
/// is the center's camelCase field (snake_case accepted for older payloads).
function normalizeServerList(structured: unknown): CloudServer[] {
  const value = (structured ?? {}) as Record<string, unknown>;
  const raw = Array.isArray(structured)
    ? structured
    : Array.isArray(value.servers)
      ? value.servers
      : [];
  const servers: CloudServer[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object") {
      continue;
    }
    const entry = item as Record<string, unknown>;
    const serverId = serverString(entry.serverId ?? entry.server_id);
    if (!serverId) {
      continue;
    }
    const capabilities = Array.isArray(entry.capabilities)
      ? entry.capabilities.filter((cap): cap is string => typeof cap === "string")
      : [];
    servers.push({
      serverId,
      endpoint: serverString(entry.endpoint),
      region: serverNullableString(entry.region),
      capacity: serverNullableNumber(entry.capacity),
      capabilities,
      status: serverStatus(entry.status),
    });
  }
  return servers;
}

/// Fallback host list for a single-server deployment (or a failed
/// `GET /api/servers`): the center always has at least `default`.
const DEFAULT_CLOUD_SERVERS: CloudServer[] = [
  {
    serverId: DEFAULT_CLOUD_SERVER_ID,
    endpoint: "",
    region: null,
    capacity: null,
    capabilities: [],
    status: "online",
  },
];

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
    listServers: async () => {
      // A failed or missing bridge degrades to the single-server `default` host
      // instead of surfacing an empty host list to the UI.
      const raw = await invoke(bridge?.listCloudAgentServers?.bind(bridge));
      if (!raw.ok) {
        return { ok: true, data: DEFAULT_CLOUD_SERVERS };
      }
      const servers = normalizeServerList(structuredOf(raw));
      return { ok: true, data: servers.length > 0 ? servers : DEFAULT_CLOUD_SERVERS };
    },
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
            threadId: structuredThreadId(value, ""),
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
            threadId: structuredThreadId(value, threadId),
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
            threadId: structuredThreadId(value, threadId),
            status: typeof value.status === "string" ? value.status : "",
          };
        },
      ),
  };
}
