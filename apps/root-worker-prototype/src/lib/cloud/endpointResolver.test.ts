import test from "node:test";
import assert from "node:assert/strict";

import {
  createSingleCenterEndpointResolver,
  DEFAULT_CLOUD_SERVER_ID,
  groupCloudAgentRowsByServer,
  serverIdForRow,
  serverIdForServer,
} from "./endpointResolver";
import type { CloudAgentRow, CloudServer } from "./contracts";

function row(patch: Partial<CloudAgentRow> = {}): CloudAgentRow {
  return {
    threadId: "thread-1",
    name: "agent",
    status: "running",
    statusLabel: "running",
    errorMessage: "",
    ...patch,
  };
}

test("single-center resolver returns the fixed base for every target", () => {
  const resolver = createSingleCenterEndpointResolver({
    baseUrl: "https://center.example/morpheus/",
  });
  assert.deepEqual(resolver.resolve({ threadId: "thread-1" }), {
    baseUrl: "https://center.example/morpheus",
    serverId: "default",
  });
  assert.deepEqual(resolver.resolve({ threadId: "thread-2", serverId: "host-b" }), {
    baseUrl: "https://center.example/morpheus",
    serverId: "host-b",
  });
  assert.deepEqual(resolver.resolve(null), {
    baseUrl: "https://center.example/morpheus",
    serverId: DEFAULT_CLOUD_SERVER_ID,
  });
});

test("single-center resolver keeps per-server endpoints as an optional override", () => {
  const resolver = createSingleCenterEndpointResolver({
    baseUrl: "https://center.example/morpheus",
    serverEndpoints: { "host-b": "https://host-b.example/" },
  });
  assert.equal(resolver.resolve({ serverId: "host-b" }).baseUrl, "https://host-b.example");
  // Unmapped server ids still go through the center.
  assert.equal(resolver.resolve({ serverId: "host-c" }).baseUrl, "https://center.example/morpheus");
});

test("groupCloudAgentRowsByServer puts default first and keeps row order", () => {
  const rows = [
    row({ threadId: "t-host-b", serverId: "host-b" }),
    row({ threadId: "t-default" }),
    row({ threadId: "t-host-a", serverId: "host-a" }),
    row({ threadId: "t-default-2", serverId: "default" }),
    row({ threadId: "t-host-b-2", serverId: "host-b" }),
  ];
  const groups = groupCloudAgentRowsByServer(rows);
  assert.deepEqual(
    groups.map((group) => [group.serverId, group.rows.map((item) => item.threadId)]),
    [
      ["default", ["t-default", "t-default-2"]],
      ["host-a", ["t-host-a"]],
      ["host-b", ["t-host-b", "t-host-b-2"]],
    ],
  );
});

test("serverIdForRow and serverIdForServer default to the single-server host", () => {
  assert.equal(serverIdForRow(null), "default");
  assert.equal(serverIdForRow(row()), "default");
  assert.equal(serverIdForRow(row({ serverId: "  " })), "default");
  assert.equal(serverIdForRow(row({ serverId: " host-b " })), "host-b");
  const server: CloudServer = {
    serverId: " host-b ",
    endpoint: "https://host-b.example",
    status: "online",
  };
  assert.equal(serverIdForServer(server), "host-b");
});
