import { useState } from "react";
import { createRoot } from "react-dom/client";
import "../styles.css";
import {
  CloudAgentConsole,
  CloudAgentCreateWizard,
  CloudAgentListView,
  UserAuthCard,
} from "../components/CloudAgentConsole";
import { LocaleProvider } from "../i18n/react";
import type { CloudAgentApi, CloudAgentRow } from "../lib/cloudAgent";

document.body.style.minWidth = "0";

const now = "1796889065Z";

const rows: CloudAgentRow[] = [
  {
    threadId: "thread-0c1f0001",
    sandboxSessionId: "session-s-8f21abc",
    name: "客服助手",
    botName: "客服小助手",
    appId: "cli_a7f3abcd9c",
    profileName: "morpheus-bot-a7f3",
    identity: "bot",
    status: "running",
    statusLabel: "运行中",
    userExpiryLabel: "",
    userExpired: false,
    createdAt: now,
    feishuUrl: null,
    errorCode: "",
    errorMessage: "",
    messageDelivery: "unknown",
  },
  {
    threadId: "thread-7b2d0002",
    sandboxSessionId: "session-s-31aeabc",
    name: "数据小助",
    botName: "数据小助手",
    appId: "cli_c90e123441",
    profileName: "morpheus-bot-c90e",
    identity: "bot+user",
    status: "running",
    statusLabel: "运行中",
    userExpiryLabel: "6 天后过期",
    userExpired: false,
    createdAt: now,
    feishuUrl: null,
    errorCode: "",
    errorMessage: "",
    messageDelivery: "unknown",
  },
  {
    threadId: "thread-2e880003",
    sandboxSessionId: "session-s-77b0abc",
    name: "值班助手",
    botName: "值班小助手",
    appId: "cli_51ab123477",
    profileName: "morpheus-bot-51ab",
    identity: "bot+user",
    status: "running",
    statusLabel: "运行中",
    userExpiryLabel: "已过期",
    userExpired: true,
    createdAt: now,
    feishuUrl: null,
    errorCode: "",
    errorMessage: "",
    messageDelivery: "unknown",
  },
  {
    threadId: "thread-9f040004",
    sandboxSessionId: "session-s-0c12abc",
    name: "发布机器人",
    botName: "发布小助手",
    appId: "cli_33de123408",
    profileName: "morpheus-bot-33de",
    identity: "bot",
    status: "stopped",
    statusLabel: "已停止",
    userExpiryLabel: "",
    userExpired: false,
    createdAt: now,
    feishuUrl: null,
    errorCode: "",
    errorMessage: "",
    messageDelivery: "unknown",
  },
];

const mode = new URLSearchParams(location.search).get("mode") ?? "list";

const calls: string[] = [];
(window as unknown as { cloudAgentCalls: string[] }).cloudAgentCalls = calls;

if (mode === "wizardOpenLink") {
  // Record whether the wizard hands the authorization URL to the desktop
  // bridge (system browser) instead of opening an Electron popup.
  (window as unknown as { codexDesktop: unknown }).codexDesktop = {
    openLink: async (url: string) => {
      calls.push(`openLink:${url}`);
      return { ok: true };
    },
  };
  window.open = ((url?: string | URL) => {
    calls.push(`windowOpen:${String(url ?? "")}`);
    return null;
  }) as typeof window.open;
}

const spawnInputs: unknown[] = [];
(window as unknown as { cloudAgentSpawnInputs: unknown[] }).cloudAgentSpawnInputs =
  spawnInputs;

const api: CloudAgentApi = {
  listInstances: async () => ({ ok: true, data: rows }),
  listProfiles: async () => ({ ok: true, data: [] }),
  listBuiltinModels: async () => ({
    ok: true,
    data: [
      {
        id: "trae-pro",
        displayName: "TRAE Pro",
        contextWindow: 128000,
        maxContextWindow: 256000,
      },
      {
        id: "trae-lite",
        displayName: "TRAE Lite",
        contextWindow: 32000,
        maxContextWindow: 64000,
      },
    ],
  }),
  spawnInstance: async (input) => {
    calls.push("spawn");
    spawnInputs.push(input);
    if (mode === "consolePartial") {
      return {
        ok: false,
        code: "invalid_app_secret",
        message: "实例已创建（thread thread-partial），但绑定 bot 失败：bad secret",
        threadId: "thread-partial",
        stage: "bind",
      };
    }
    return { ok: true, data: { threadId: "thread-new" } };
  },
  getInstance: async (threadId) => ({
    ok: true,
    data: {
      threadId,
      spawnId: threadId,
      status: "running",
      statusLabel: "running",
      error: "",
      name: "",
      description: "",
      sandboxSessionId: "",
      endpointUrl: "",
      createdAt: now,
    },
  }),
  startBotSetup: async () => {
    calls.push("botStart");
    return {
      ok: true,
      data: {
        setupId: "setup-1",
        url: "https://accounts.feishu.cn/oauth/v1/device/verify?user_code=TEST",
      },
    };
  },
  pollBotSetup: async () => {
    calls.push("botPoll");
    return {
      ok: true,
      data: {
        state: "ready",
        appId: "cli_created_bot",
        profileName: "morpheus-bot-created",
        warnings: [],
        message: "",
        code: "",
      },
    };
  },
  sendInput: async () => ({ ok: true, data: null }),
  readConversation: async () => ({ ok: true, data: null }),
  deleteInstance: async (threadId) => {
    calls.push(`delete:${threadId}`);
    return { ok: true, data: { threadId, deleted: true } };
  },
  resumeInstance: async (threadId) => {
    calls.push(`resume:${threadId}`);
    return { ok: true, data: { threadId, status: "running", resumed: true } };
  },
  beginUserAuth: async () => ({
    ok: true,
    data: {
      state: "waiting",
      verificationUrl: "https://accounts.feishu.cn/oauth/v1/device/verify",
      userCode: "8QK2-4F7D",
      qrDataUrl: null,
      expiresInSec: 298,
      userName: null,
      expiryLabel: null,
    },
  }),
  pollUserAuth: async () => ({
    ok: true,
    data: {
      state: "waiting",
      verificationUrl: "https://accounts.feishu.cn/oauth/v1/device/verify",
      userCode: "8QK2-4F7D",
      qrDataUrl: null,
      expiresInSec: 298,
      userName: null,
      expiryLabel: null,
    },
  }),
};

function Harness() {
  const [selectedThreadId, setSelectedThreadId] = useState<string | null>(null);
  const [auth, setAuth] = useState({
    state: "expired" as const,
    verificationUrl: "",
    userCode: "8QK2-4F7D",
    qrDataUrl: null,
    expiresInSec: 0,
    userName: null,
    expiryLabel: null,
  });
  if (mode === "authExpired") {
    return (
      <div className="cloud-agent-console">
        <UserAuthCard
          api={api}
          auth={auth}
          profileName="morpheus-bot-a7f3"
          onChange={(next) => setAuth(next as typeof auth)}
        />
      </div>
    );
  }
  if (mode === "console") {
    return (
      <div className="cloud-agent-console">
        <CloudAgentConsole
          api={api}
          snapshot={{ rows, state: "ready", failure: null, reload: async () => rows }}
          onOpen={(threadId) => setSelectedThreadId(threadId)}
          onOpenCreate={() => {}}
          onDelete={(threadId) => calls.push(`delete:${threadId}`)}
        />
      </div>
    );
  }
  if (mode === "wizard" || mode === "wizardOpenLink") {
    return (
      <div className="cloud-agent-console">
        <CloudAgentCreateWizard
          api={api}
          onClose={() => {}}
          onCreated={() => {}}
        />
      </div>
    );
  }
  if (mode === "consolePartial") {
    return (
      <div className="cloud-agent-console">
        <CloudAgentConsole
          api={api}
          snapshot={{
            rows,
            state: "ready",
            failure: null,
            reload: async () => {
              calls.push("reload");
              return rows;
            },
          }}
          onOpen={() => {}}
          onOpenCreate={() => {}}
        />
      </div>
    );
  }
  return (
    <div style={{ display: "flex", height: "100vh", minWidth: 0 }}>
      <CloudAgentListView
        rows={rows}
        state="ready"
        failure={null}
        onReload={() => {}}
        onCreate={() => {}}
        onOpen={(row) => setSelectedThreadId(row.threadId)}
      />
    </div>
  );
}

const root = createRoot(document.getElementById("root")!);
root.render(
  <LocaleProvider>
    <Harness />
  </LocaleProvider>,
);
