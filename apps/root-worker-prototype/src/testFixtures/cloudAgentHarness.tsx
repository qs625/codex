import { useState } from "react";
import { createRoot } from "react-dom/client";
import "../styles.css";
import { CloudAgentCreateDialog } from "../components/CloudAgentCreateDialog";
import { CloudAgentCreateWizard } from "../components/CloudAgentCreateWizard";
import { LocaleProvider } from "../i18n/react";
import type { CloudAgentApi } from "../lib/cloudAgent";

document.body.style.minWidth = "0";

const mode = new URLSearchParams(location.search).get("mode") ?? "wizard";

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

const api = {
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
    if (mode === "wizardPartial") {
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
} satisfies Pick<
  CloudAgentApi,
  "listBuiltinModels" | "spawnInstance" | "startBotSetup" | "pollBotSetup"
>;

function Harness() {
  const [open, setOpen] = useState(
    mode === "wizard" || mode === "wizardOpenLink" || mode === "wizardPartial",
  );
  const onCreated = (failure?: unknown, threadId?: string) => {
    (window as unknown as { cloudAgentCreated: unknown }).cloudAgentCreated = {
      failure,
      threadId,
    };
    setOpen(false);
  };
  if (mode === "dialog") {
    return (
      <div style={{ padding: 16 }}>
        <button type="button" onClick={() => setOpen(true)}>
          新建 Agent
        </button>
        {open ? (
          <CloudAgentCreateDialog
            api={api as unknown as CloudAgentApi}
            onClose={() => setOpen(false)}
            onCreated={onCreated}
          />
        ) : null}
      </div>
    );
  }
  if (!open) {
    return <p role="status">已关闭</p>;
  }
  return (
    <div className="cloud-agent-console">
      <CloudAgentCreateWizard
        api={api as unknown as CloudAgentApi}
        onClose={() => setOpen(false)}
        onCreated={onCreated}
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
