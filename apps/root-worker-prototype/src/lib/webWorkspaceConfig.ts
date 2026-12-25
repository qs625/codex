// Browser-side workspace configuration helpers.
//
// The Electron main process routes config-workspace RPCs through
// `electron/workspaceConfigTransport.cjs` (remote branch) and validates
// resource previews through `electron/workspaceResourcePreview.cjs`. The web
// client has no main process: the same remote semantics are mirrored here so
// `webBridge` can talk to the cloud thread's sandbox app-server directly.

export const MAX_WORKSPACE_RESOURCE_BYTES = 256 * 1024;
export const WEB_WORKSPACE_UNSUPPORTED_MESSAGE =
  "The cloud sandbox app-server does not support workspace configuration.";
export const WEB_WORKSPACE_NO_THREAD_MESSAGE =
  "Select a cloud agent to view its configuration.";
const RESOURCE_UNAVAILABLE_MESSAGE =
  "Resource preview is unavailable. Retry the source read.";

const CONTEXT_KEYS = [
  "threadId",
  "cwd",
  "cwdIdentity",
  "filesystem",
  "unavailableReason",
] as const;

function sameContext(left: unknown, right: unknown): boolean {
  if (!left || !right || typeof left !== "object" || typeof right !== "object") {
    return false;
  }
  const a = left as Record<string, unknown>;
  const b = right as Record<string, unknown>;
  return CONTEXT_KEYS.every((key) => a[key] === b[key]);
}

function isAbsolutePath(value: string): boolean {
  return value.startsWith("/") || /^[A-Za-z]:[\\/]/.test(value);
}

/// Decodes a bounded UTF-8 text resource from `fs/readFile`'s base64 payload.
/// Mirrors `decodeRemoteResource` in workspaceConfigTransport.cjs.
export function decodeWorkspaceResource(
  dataBase64: unknown,
  limit: number = MAX_WORKSPACE_RESOURCE_BYTES,
): string {
  if (typeof dataBase64 !== "string") {
    throw new Error(RESOURCE_UNAVAILABLE_MESSAGE);
  }
  // Reject before decoding: base64 expands 3 bytes into 4 characters.
  if (dataBase64.length > Math.ceil(limit / 3) * 4 + 4) {
    throw new Error(RESOURCE_UNAVAILABLE_MESSAGE);
  }
  let binary: string;
  try {
    binary = atob(dataBase64);
  } catch {
    throw new Error(RESOURCE_UNAVAILABLE_MESSAGE);
  }
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  if (bytes.length > limit || bytes.includes(0)) {
    throw new Error(RESOURCE_UNAVAILABLE_MESSAGE);
  }
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    throw new Error(RESOURCE_UNAVAILABLE_MESSAGE);
  }
}

export type WorkspaceResourcePreview = { path: string; content: string };

/// Validates a resource preview request against the config snapshot the
/// sandbox app-server returned (before and after reading), then returns the
/// exact source text. Mirrors `previewWorkspaceResource`.
export async function previewWorkspaceResource(
  payload: {
    request?: { threadId?: string | null; scope?: string };
    context?: Record<string, unknown>;
    section?: string;
    path?: string;
  } | null | undefined,
  deps: {
    discover: (request: unknown) => Promise<any>;
    read: (path: string, limit: number) => Promise<string>;
  },
): Promise<WorkspaceResourcePreview> {
  try {
    const request = payload?.request;
    const context = payload?.context;
    const section = payload?.section;
    const path = payload?.path;
    if (
      !payload ||
      (section !== "instructions" && section !== "skills") ||
      (request?.scope !== "user" && request?.scope !== "thread") ||
      request?.threadId !== context?.threadId ||
      typeof path !== "string" ||
      !isAbsolutePath(path)
    ) {
      throw new Error(RESOURCE_UNAVAILABLE_MESSAGE);
    }
    const eligible = (snapshot: any) => {
      const snapshotContext = snapshot?.context;
      const resources = snapshot?.[section];
      return (
        sameContext(snapshotContext, context) &&
        (request.scope === "user" ||
          (!snapshotContext?.unavailableReason && Boolean(snapshotContext?.filesystem))) &&
        !resources?.unavailableReason &&
        Array.isArray(resources?.sources) &&
        resources.sources.some((source: any) => source?.path === path)
      );
    };
    const before = await deps.discover(request);
    if (!eligible(before)) throw new Error(RESOURCE_UNAVAILABLE_MESSAGE);
    const content = await deps.read(path, MAX_WORKSPACE_RESOURCE_BYTES);
    const after = await deps.discover(request);
    if (!eligible(after)) throw new Error(RESOURCE_UNAVAILABLE_MESSAGE);
    return { path, content };
  } catch {
    throw new Error(RESOURCE_UNAVAILABLE_MESSAGE);
  }
}

/// Maps a remote app-server failure into a message the user can act on. A
/// sandbox app-server without `config/workspace/*` support reports the same
/// message the Electron transport uses.
export function webWorkspaceError(error: unknown): Error & { workspaceRemote?: boolean } {
  const rpcCode = (error as { rpcCode?: unknown } | null)?.rpcCode;
  const message = String(
    (error as { rpcMessage?: unknown } | null)?.rpcMessage ??
      (error instanceof Error ? error.message : ""),
  );
  if (rpcCode === -32601 || /method not found|unknown method/i.test(message)) {
    const wrapped = new Error(WEB_WORKSPACE_UNSUPPORTED_MESSAGE) as Error & {
      workspaceRemote?: boolean;
      workspaceUnsupported?: boolean;
    };
    wrapped.workspaceRemote = true;
    wrapped.workspaceUnsupported = true;
    return wrapped;
  }
  const wrapped =
    error instanceof Error
      ? error
      : new Error(
          "Cloud thread configuration could not be read. Check the connection and retry.",
        );
  (wrapped as Error & { workspaceRemote?: boolean }).workspaceRemote = true;
  return wrapped;
}

/// The thread that owns a workspace config request. The web client has no
/// local app-server, so every request must name the cloud thread whose sandbox
/// owns the config file (`payload.threadId` for reads, `context.threadId` for
/// writes).
export function workspaceConfigThreadId(payload: {
  threadId?: unknown;
  scope?: unknown;
  context?: { threadId?: unknown };
} | null | undefined): string {
  const raw =
    typeof payload?.threadId === "string"
      ? payload.threadId
      : typeof payload?.context?.threadId === "string"
        ? payload.context.threadId
        : "";
  const threadId = raw.trim();
  if (!threadId) {
    throw new Error(WEB_WORKSPACE_NO_THREAD_MESSAGE);
  }
  return threadId;
}
