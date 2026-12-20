import { useState } from "react";
import { createRoot } from "react-dom/client";
import "../styles.css";
import {
  CloudAgentConsole,
  CloudAgentCreateWizard,
  CloudAgentDetailView,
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
    endpointUrl: "",
    name: "客服助手",
    description: "售前咨询",
    botName: "客服小助手",
    appId: "cli_a7f3abcd9c",
    profileName: "morpheus-bot-a7f3",
    identity: "bot",
    statusRaw: "running",
    status: "running",
    statusLabel: "运行中",
    userExpiryLabel: "",
    userExpired: false,
    userExpiresAt: null,
    createdAt: now,
    feishuUrl: null,
    errorCode: "",
    errorMessage: "",
    messageDelivery: "unknown",
  },
  {
    threadId: "thread-7b2d0002",
    sandboxSessionId: "session-s-31aeabc",
    endpointUrl: "",
    name: "数据小助",
    description: "",
    botName: "数据小助手",
    appId: "cli_c90e123441",
    profileName: "morpheus-bot-c90e",
    identity: "bot+user",
    statusRaw: "running",
    status: "running",
    statusLabel: "运行中",
    userExpiryLabel: "6 天后过期",
    userExpired: false,
    userExpiresAt: null,
    createdAt: now,
    feishuUrl: null,
    errorCode: "",
    errorMessage: "",
    messageDelivery: "unknown",
  },
  {
    threadId: "thread-2e880003",
    sandboxSessionId: "session-s-77b0abc",
    endpointUrl: "",
    name: "值班助手",
    description: "",
    botName: "值班小助手",
    appId: "cli_51ab123477",
    profileName: "morpheus-bot-51ab",
    identity: "bot+user",
    statusRaw: "running",
    status: "running",
    statusLabel: "运行中",
    userExpiryLabel: "已过期",
    userExpired: true,
    userExpiresAt: null,
    createdAt: now,
    feishuUrl: null,
    errorCode: "",
    errorMessage: "",
    messageDelivery: "unknown",
  },
  {
    threadId: "thread-9f040004",
    sandboxSessionId: "session-s-0c12abc",
    endpointUrl: "",
    name: "发布机器人",
    description: "",
    botName: "发布小助手",
    appId: "cli_33de123408",
    profileName: "morpheus-bot-33de",
    identity: "bot",
    statusRaw: "stopped",
    status: "stopped",
    statusLabel: "已停止",
    userExpiryLabel: "",
    userExpired: false,
    userExpiresAt: null,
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

const spawnInputs: unknown[] = [];
(window as unknown as { cloudAgentSpawnInputs: unknown[] }).cloudAgentSpawnInputs =
  spawnInputs;

const api: CloudAgentApi = {
  listInstances: async () => ({ ok: true, data: rows }),
  listProfiles: async () => ({ ok: true, data: [] }),
  spawnInstance: async (input) => {
    calls.push("spawn");
    spawnInputs.push(input);
    if (mode === "wizardPartial" || mode === "consolePartial") {
      return {
        ok: false,
        code: "invalid_app_secret",
        message: "实例已创建（thread thread-partial），但绑定 bot 失败：bad secret",
        threadId: "thread-partial",
        stage: "bind",
      };
    }
    return { ok: true, data: { threadId: "thread-new", warnings: [] } };
  },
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
  const [selectedThreadId, setSelectedThreadId] = useState<string | null>(
    mode === "detail" ? rows[0]!.threadId : null,
  );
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
          snapshot={{ rows, state: "ready", failure: null, reload: () => {} }}
          selectedThreadId={selectedThreadId}
          onSelectThread={setSelectedThreadId}
        />
      </div>
    );
  }
  if (mode === "wizard") {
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
  if (mode === "wizardPartial") {
    return (
      <div className="cloud-agent-console">
        <CloudAgentCreateWizard
          api={api}
          onClose={() => calls.push("closed")}
          onCreated={() => calls.push("created")}
        />
      </div>
    );
  }
  if (mode === "consolePending") {
    return (
      <div className="cloud-agent-console">
        <CloudAgentConsole
          api={api}
          snapshot={{ rows, state: "ready", failure: null, reload: () => calls.push("reload") }}
          selectedThreadId={null}
          onSelectThread={() => {}}
          createPending
          onCreateConsumed={() => calls.push("consumed")}
        />
      </div>
    );
  }
  if (mode === "consolePartial") {
    return (
      <div className="cloud-agent-console">
        <CloudAgentConsole
          api={api}
          snapshot={{ rows, state: "ready", failure: null, reload: () => calls.push("reload") }}
          selectedThreadId={null}
          onSelectThread={() => {}}
        />
      </div>
    );
  }
  if (mode === "detail") {
    return (
      <div className="cloud-agent-console">
        <CloudAgentDetailView
          api={api}
          row={rows[0]!}
          onBack={() => {}}
          onReload={() => {}}
        />
      </div>
    );
  }
  if (mode === "detailFailed") {
    const failed = {
      ...rows[3]!,
      status: "failed" as const,
      statusRaw: "failed",
      statusLabel: "failed",
      errorCode: "sandbox_start_failed",
      errorMessage: "agent 无实例",
      messageDelivery: "undelivered" as const,
    };
    return (
      <div className="cloud-agent-console">
        <CloudAgentDetailView
          api={api}
          row={failed}
          onBack={() => {}}
          onReload={() => calls.push("reload")}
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
