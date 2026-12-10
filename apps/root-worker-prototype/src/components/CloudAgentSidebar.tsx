import "../i18n/catalogs/cloudAgent";
import { useI18n } from "../i18n/react";

import { cloudAgentSidebarTone, type CloudAgentRow } from "../lib/cloudAgent";
import { PlusIcon } from "./icons";
import "./CloudAgentConsole.css";

/// The sidebar group is imported eagerly by App so the third group exists on
/// first paint. It deliberately does not import the console/detail views, which
/// would drag the conversation renderer into the main bundle.
export function CloudAgentSidebarGroup({
  rows,
  state,
  selectedThreadId,
  onSelect,
  onCreate,
}: {
  rows: CloudAgentRow[];
  state: "loading" | "ready" | "error";
  selectedThreadId: string | null;
  onSelect: (threadId: string) => void;
  onCreate: () => void;
}) {
  const { t } = useI18n("cloudAgent");
  return (
    <section className="cloud-agent-sidebar" aria-label={t("group")}>
      <div className="cloud-agent-sidebar-head">
        <span>{t("group")}</span>
        <button
          type="button"
          className="cloud-agent-sidebar-add"
          aria-label={t("newAgent")}
          title={t("newAgent")}
          onClick={onCreate}
        >
          <PlusIcon />
        </button>
      </div>
      <div className="cloud-agent-sidebar-list">
        {rows.length === 0 ? (
          <p className="cloud-agent-sidebar-empty">
            {state === "loading" ? t("loading") : "—"}
          </p>
        ) : (
          rows.map((row) => (
            <button
              key={row.threadId}
              type="button"
              className={`cloud-agent-sidebar-row${
                row.threadId === selectedThreadId ? " selected" : ""
              }`}
              onClick={() => onSelect(row.threadId)}
              title={row.name || t("unnamedAgent")}
            >
              <span
                className={`cloud-agent-dot ${cloudAgentSidebarTone(row)}`}
                aria-hidden="true"
              />
              <span className="cloud-agent-sidebar-copy">
                <span className="cloud-agent-sidebar-name">
                  {row.name || t("unnamedAgent")}
                </span>
                <span className="cloud-agent-sidebar-sub">
                  {row.identity === "bot+user"
                    ? row.userExpired
                      ? t("sidebarUserExpired")
                      : t("sidebarUserAuthorized", {
                          label: row.userExpiryLabel || t("sidebarUserReady"),
                        })
                    : `bot · ${row.botName || "—"}`}
                </span>
              </span>
            </button>
          ))
        )}
      </div>
    </section>
  );
}
