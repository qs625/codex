// Cloud endpoint resolution (T69-32 step 5).
//
// The client only ever names a thread (and, once multi-server lands, the
// `serverId` that owns it); the resolver turns that into the control-plane
// base URL every cloud call is issued against. Today there is exactly one
// center, so `createSingleCenterEndpointResolver` always returns the fixed
// base; the `serverEndpoints` map is the reserved hook for a deployment where
// each agent host is addressed directly.
//
// Pure TypeScript: no Node / Electron / DOM dependencies.

import type { CloudAgentRow, CloudServer } from "./contracts";

/// Server id every single-server deployment uses (matches the control plane's
/// `DEFAULT_SERVER_ID`).
export const DEFAULT_CLOUD_SERVER_ID = "default";

export type CloudEndpointTarget = {
  threadId?: string | null;
  serverId?: string | null;
};

export type CloudEndpoint = {
  /// Control-plane (or agent-host) origin every request is sent to.
  baseUrl: string;
  /// Normalized server id the target belongs to; never empty.
  serverId: string;
};

export interface CloudEndpointResolver {
  resolve(target?: CloudEndpointTarget | null): CloudEndpoint;
}

function trimmed(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

function normalizeBaseUrl(baseUrl: string): string {
  return baseUrl.trim().replace(/\/+$/, "");
}

export type SingleCenterEndpointResolverOptions = {
  /// The one control-plane base URL (e.g. `https://center.example/morpheus`).
  baseUrl: string;
  /// Server id assumed when the target names none (default `default`).
  defaultServerId?: string;
  /// Reserved: per-server base URLs. A missing entry falls back to `baseUrl`,
  /// so the single-center behavior is unchanged.
  serverEndpoints?: Record<string, string>;
};

/// Single-center resolver: every thread resolves to the same control-plane
/// base URL. `serverId` is carried through for display/diagnostics only.
/// Test-only export today; reserved for the T69-32 multi-server rollout.
export function createSingleCenterEndpointResolver(
  options: SingleCenterEndpointResolverOptions,
): CloudEndpointResolver {
  const baseUrl = normalizeBaseUrl(options.baseUrl);
  const defaultServerId = trimmed(options.defaultServerId) || DEFAULT_CLOUD_SERVER_ID;
  const serverEndpoints: Record<string, string> = {};
  for (const [id, endpoint] of Object.entries(options.serverEndpoints ?? {})) {
    const key = trimmed(id);
    const value = normalizeBaseUrl(endpoint ?? "");
    if (key && value) {
      serverEndpoints[key] = value;
    }
  }
  return {
    resolve(target) {
      const serverId = trimmed(target?.serverId) || defaultServerId;
      return {
        baseUrl: serverEndpoints[serverId] ?? baseUrl,
        serverId,
      };
    },
  };
}

/// One display group of instance rows that share a server. The UI uses this
/// to group the sidebar by agent host; single-server deployments collapse to a
/// single `default` group.
export type CloudServerGroup<T extends { serverId?: string | null }> = {
  serverId: string;
  rows: T[];
};

/// Groups rows by their `serverId` (absent → `default`). `default` comes
/// first, then the remaining ids sorted, so the order is deterministic.
/// Test-only export today; reserved for the T69-32 multi-server rollout.
export function groupCloudAgentRowsByServer<T extends { serverId?: string | null }>(
  rows: readonly T[],
): CloudServerGroup<T>[] {
  const byServer = new Map<string, T[]>();
  for (const row of rows) {
    const serverId = trimmed(row.serverId) || DEFAULT_CLOUD_SERVER_ID;
    const bucket = byServer.get(serverId);
    if (bucket) {
      bucket.push(row);
    } else {
      byServer.set(serverId, [row]);
    }
  }
  return [...byServer.entries()]
    .sort(([left], [right]) => {
      if (left === DEFAULT_CLOUD_SERVER_ID) return -1;
      if (right === DEFAULT_CLOUD_SERVER_ID) return 1;
      return left.localeCompare(right);
    })
    .map(([serverId, groupRows]) => ({ serverId, rows: groupRows }));
}

/// The server id a row belongs to (`default` when the center omitted it).
/// Test-only export today; reserved for the T69-32 multi-server rollout.
export function serverIdForRow(row: Pick<CloudAgentRow, "serverId"> | null | undefined): string {
  return trimmed(row?.serverId) || DEFAULT_CLOUD_SERVER_ID;
}

/// The server id a `CloudServer` entry is keyed by (`serverId`, matching the
/// control-plane `GET /api/servers` contract).
/// Test-only export today; reserved for the T69-32 multi-server rollout.
export function serverIdForServer(server: Pick<CloudServer, "serverId">): string {
  return trimmed(server.serverId);
}
