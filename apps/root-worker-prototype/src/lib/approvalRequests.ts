import "../i18n/catalogs/conversation";
import { getTranslator } from "../i18n";
import type {
  ApprovalDecision,
  ApprovalRequest,
  JsonRpcRequestId,
} from "../types";

type ServerRequest = {
  id: JsonRpcRequestId;
  method: string;
  params?: unknown;
};

type ApprovalRequestBase = Omit<
  ApprovalRequest,
  "kind" | "title" | "detail" | "permissions" | "availableDecisions"
>;

type ApprovalRequestSource = {
  request: ServerRequest;
  params: Record<string, unknown>;
  base: ApprovalRequestBase;
};

const COMMAND_APPROVAL_METHOD = "item/commandExecution/requestApproval";
const FILE_CHANGE_APPROVAL_METHOD = "item/fileChange/requestApproval";
const PERMISSIONS_APPROVAL_METHOD = "item/permissions/requestApproval";
const MCP_ELICITATION_METHOD = "mcpServer/elicitation/request";

export function approvalRequestKey(requestId: JsonRpcRequestId) {
  return String(requestId);
}

export function normalizeApprovalRequest(
  request: ServerRequest,
): ApprovalRequest | null {
  if (request.method === MCP_ELICITATION_METHOD) {
    const params = objectValue(request.params);
    return params ? buildUrlElicitationRequest({ request, params }) : null;
  }
  const source = buildApprovalRequestSource(request);
  if (!source) {
    return null;
  }

  return projectApprovalRequest(source);
}

export function buildApprovalResponse(
  request: ApprovalRequest,
  decision: ApprovalDecision,
) {
  if (request.kind === "urlElicitation") {
    return buildUrlElicitationResponse(decision);
  }
  if (request.kind === "permissions") {
    return buildPermissionsApprovalResponse(request, decision);
  }

  return { decision };
}

function buildApprovalRequestSource(
  request: ServerRequest,
): ApprovalRequestSource | null {
  const params = objectValue(request.params);
  if (!params) {
    return null;
  }
  const base = approvalBase(request.id, params);
  return base
    ? {
        request,
        params,
        base,
      }
    : null;
}

function projectApprovalRequest(
  source: ApprovalRequestSource,
): ApprovalRequest | null {
  switch (source.request.method) {
    case COMMAND_APPROVAL_METHOD:
      return buildCommandApprovalRequest(source);
    case FILE_CHANGE_APPROVAL_METHOD:
      return buildFileChangeApprovalRequest(source);
    case PERMISSIONS_APPROVAL_METHOD:
      return buildPermissionsApprovalRequest(source);
    default:
      return null;
  }
}

/**
 * Only URL elicitations are projected into the approval strip. Form
 * elicitations keep their pre-existing "unsupported request" behavior, which
 * resolves to a decline.
 */
function buildUrlElicitationRequest({
  request,
  params,
}: {
  request: ServerRequest;
  params: Record<string, unknown>;
}): ApprovalRequest | null {
  const url = stringValue(params.url);
  const elicitationId = stringValue(params.elicitationId);
  const threadId = stringValue(params.threadId);
  if (params.mode !== "url" || !url || !threadId) {
    return null;
  }
  // The URL comes from an untrusted MCP server. Only http(s) may reach the
  // system browser: anything else could open local files or arbitrary
  // protocol handlers. Rejected URLs are declined by the controller.
  if (!isExternalHttpUrl(url)) {
    return null;
  }
  const turnId = stringValue(params.turnId);
  return {
    requestId: request.id,
    kind: "urlElicitation",
    threadId,
    turnId,
    itemId: "",
    startedAtMs: Date.now(),
    reason: null,
    title: getTranslator("conversation")("urlElicitationTitle"),
    detail: stringValue(params.message),
    metadata: [
      ...metadataValue(getTranslator("conversation")("server"), stringValue(params.serverName)),
      ...metadataValue(getTranslator("conversation")("turn"), turnId),
    ],
    url,
    elicitationId,
    status: "pending",
    error: null,
    availableDecisions: ["accept", "decline"],
  };
}

function buildUrlElicitationResponse(decision: ApprovalDecision) {
  if (decision === "accept") {
    return { action: "accept", content: null, _meta: null };
  }
  return { action: "decline" };
}

export function isExternalHttpUrl(value: string) {
  try {
    const parsed = new URL(value);
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

function buildCommandApprovalRequest({
  base,
  params,
}: ApprovalRequestSource): ApprovalRequest {
  const command = stringValue(params.command);
  const cwd = stringValue(params.cwd);
  const networkContext = objectValue(params.networkApprovalContext);
  const networkTarget = stringValue(networkContext?.target);
  const networkHost = stringValue(networkContext?.host);
  return {
    ...base,
    kind: "commandExecution",
    title: networkTarget ? getTranslator("conversation")("networkAccess") : getTranslator("conversation")("commandApproval"),
    detail: command || networkTarget || getTranslator("conversation")("commandRequestedApproval"),
    metadata: [
      ...base.metadata,
      ...metadataValue("cwd", cwd),
      ...metadataValue("host", networkHost),
      ...formatPermissionMetadata(params.additionalPermissions),
    ],
    availableDecisions: commandDecisions(params.availableDecisions),
  };
}

function buildFileChangeApprovalRequest({
  base,
  params,
}: ApprovalRequestSource): ApprovalRequest {
  return {
    ...base,
    kind: "fileChange",
    title: getTranslator("conversation")("fileApproval"),
    detail: stringValue(params.grantRoot)
      ? getTranslator("conversation")("allowFileChanges", { path: stringValue(params.grantRoot) })
      : getTranslator("conversation")("approveFileChanges"),
    metadata: [
      ...base.metadata,
      ...metadataValue(getTranslator("conversation")("grantRoot"), stringValue(params.grantRoot)),
    ],
    availableDecisions: ["accept", "acceptForSession", "decline", "cancel"],
  };
}

function buildPermissionsApprovalRequest({
  base,
  params,
}: ApprovalRequestSource): ApprovalRequest {
  return {
    ...base,
    kind: "permissions",
    title: getTranslator("conversation")("permissionsRequest"),
    detail: getTranslator("conversation")("grantPermissions"),
    metadata: [
      ...base.metadata,
      ...metadataValue("cwd", stringValue(params.cwd)),
      ...formatPermissionMetadata(params.permissions),
    ],
    permissions: params.permissions ?? null,
    availableDecisions: ["accept", "acceptForSession", "decline", "cancel"],
  };
}

function buildPermissionsApprovalResponse(
  request: ApprovalRequest,
  decision: ApprovalDecision,
) {
  if (decision === "accept" || decision === "acceptForSession") {
    return {
      permissions: request.permissions ?? {},
      scope: decision === "acceptForSession" ? "session" : "turn",
    };
  }
  return { permissions: {}, scope: "turn" };
}

function approvalBase(
  requestId: JsonRpcRequestId,
  params: Record<string, unknown>,
): ApprovalRequestBase | null {
  const threadId = stringValue(params.threadId);
  const turnId = stringValue(params.turnId);
  const itemId = stringValue(params.itemId);
  if (!threadId || !turnId || !itemId) {
    return null;
  }
  return {
    requestId,
    threadId,
    turnId,
    itemId,
    startedAtMs: numberValue(params.startedAtMs) ?? Date.now(),
    reason: stringValue(params.reason) || null,
    metadata: [
      { label: getTranslator("conversation")("turn"), value: turnId },
      { label: getTranslator("conversation")("item"), value: itemId },
    ],
    status: "pending",
    error: null,
  };
}

function commandDecisions(value: unknown): ApprovalDecision[] {
  if (!Array.isArray(value)) {
    return ["accept", "acceptForSession", "decline", "cancel"];
  }
  const decisions = value.filter(isApprovalDecision);
  return decisions.length > 0 ? decisions : ["accept", "decline", "cancel"];
}

function formatPermissionMetadata(value: unknown) {
  const permissions = objectValue(value);
  if (!permissions) {
    return [];
  }
  const metadata: Array<{ label: string; value: string }> = [];
  const fileSystem = objectValue(permissions.fileSystem);
  for (const key of ["read", "write"] as const) {
    const paths = stringArray(fileSystem?.[key]);
    if (paths.length > 0) {
      metadata.push({ label: getTranslator("conversation")(key === "read" ? "readPaths" : "writePaths"), value: paths.join(", ") });
    }
  }
  const network = objectValue(permissions.network);
  if (network?.enabled === true) {
    metadata.push({ label: getTranslator("conversation")("network"), value: getTranslator("conversation")("enabled") });
  }
  return metadata;
}

function isApprovalDecision(value: unknown): value is ApprovalDecision {
  return (
    value === "accept" ||
    value === "acceptForSession" ||
    value === "decline" ||
    value === "cancel"
  );
}

function objectValue(value: unknown): Record<string, unknown> | null {
  return value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function stringValue(value: unknown) {
  return typeof value === "string" ? value : "";
}

function numberValue(value: unknown) {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function metadataValue(label: string, value: string) {
  return value ? [{ label, value }] : [];
}

function stringArray(value: unknown) {
  return Array.isArray(value)
    ? value.filter((item): item is string => typeof item === "string")
    : [];
}
