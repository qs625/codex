import "../i18n/catalogs/cloudAgent";
import type { CSSProperties } from "react";
import { useI18n } from "../i18n/react";

import {
  buildCloudAgentTree,
  cloudAgentDotTone,
  type CloudAgentRow,
  type CloudAgentTreeNode,
} from "../lib/cloudAgent";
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
  const tree = buildCloudAgentTree(rows);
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
        {tree.length === 0 ? (
          <p className="cloud-agent-sidebar-empty">
            {state === "loading"
              ? t("loading")
              : state === "error"
                ? t("errorTitle")
                : "—"}
          </p>
        ) : (
          tree.map((node) => (
            <CloudAgentNode
              key={node.row.threadId}
              node={node}
              selectedThreadId={selectedThreadId}
              onSelect={onSelect}
            />
          ))
        )}
      </div>
    </section>
  );
}

function CloudAgentNode({
  node,
  selectedThreadId,
  onSelect,
}: {
  node: CloudAgentTreeNode;
  selectedThreadId: string | null;
  onSelect: (threadId: string) => void;
}) {
  const { t } = useI18n("cloudAgent");
  const row = node.row;
  return (
    <>
      <button
        type="button"
        className={`cloud-agent-sidebar-row${
          row.threadId === selectedThreadId ? " selected" : ""
        }`}
        style={{ "--cloud-depth": node.depth } as CSSProperties}
        aria-level={node.depth + 1}
        onClick={() => onSelect(row.threadId)}
        title={row.name || t("unnamedAgent")}
      >
        <span
          className={
            node.depth > 0
              ? "cloud-agent-sidebar-branch"
              : "cloud-agent-sidebar-toggle-spacer"
          }
          aria-hidden="true"
        />
        <span
          className={`cloud-agent-dot ${cloudAgentDotTone(row)}`}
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
      {node.children.length > 0 ? (
        <div className="cloud-agent-sidebar-children">
          {node.children.map((child) => (
            <CloudAgentNode
              key={child.row.threadId}
              node={child}
              selectedThreadId={selectedThreadId}
              onSelect={onSelect}
            />
          ))}
        </div>
      ) : null}
    </>
  );
}
