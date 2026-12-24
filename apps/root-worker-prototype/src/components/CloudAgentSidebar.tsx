import "../i18n/catalogs/cloudAgent";
import "../i18n/catalogs/composer";
import {
  useCallback,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import { useI18n } from "../i18n/react";

import {
  buildCloudAgentTree,
  type CloudAgentRow,
  type CloudAgentTreeNode,
} from "../lib/cloudAgent";
import { ChevronDownIcon, GearIcon, TrashIcon } from "./icons";

/// The sidebar group is imported eagerly by App so the cloud tree exists on
/// first paint. It deliberately does not import the console/detail views, which
/// would drag the conversation renderer into the main bundle.
export function CloudAgentSidebarGroup({
  rows,
  state,
  selectedThreadId,
  onSelect,
  onRetry,
  onDelete,
  onOpenThreadConfig,
  deletingThreadIds,
  deleteError,
  onDismissDeleteError,
  threadStatusByThreadId,
}: {
  rows: CloudAgentRow[];
  state: "loading" | "ready" | "error";
  selectedThreadId: string | null;
  onSelect: (threadId: string) => void;
  onRetry?: () => void;
  /// Deletes one cloud instance (owner-checked on the control service). When
  /// omitted the row delete button is not rendered.
  onDelete?: (threadId: string) => void;
  /// Opens the cloud thread's own configuration. When omitted the row config
  /// button is not rendered.
  onOpenThreadConfig?: (threadId: string) => void;
  deletingThreadIds?: ReadonlySet<string>;
  /// Typed delete failure for the row (401 -> sign in, 404 -> not found/not
  /// owned). Shown inline above the tree so the user can retry.
  deleteError?: { threadId?: string | null; message: string } | null;
  onDismissDeleteError?: () => void;
  threadStatusByThreadId?: ReadonlyMap<string, string>;
}) {
  const { t } = useI18n("cloudAgent");
  const tree = useMemo(() => buildCloudAgentTree(rows), [rows]);
  const [collapsed, setCollapsed] = useState<Set<string>>(() => new Set());
  const treeRef = useRef<HTMLDivElement | null>(null);
  const toggle = useCallback((threadId: string) => {
    setCollapsed((current) => {
      const next = new Set(current);
      if (next.has(threadId)) next.delete(threadId);
      else next.add(threadId);
      return next;
    });
  }, []);
  const onKeyDown = useCallback(
    (event: ReactKeyboardEvent<HTMLDivElement>) => {
      const items = [
        ...(treeRef.current?.querySelectorAll<HTMLButtonElement>(
          ".cloud-agent-sidebar-row",
        ) ?? []),
      ].filter((item) => item.getClientRects().length > 0);
      if (items.length === 0) return;
      const index = items.indexOf(document.activeElement as HTMLButtonElement);
      if (event.key === "ArrowDown") {
        event.preventDefault();
        items[Math.min(items.length - 1, index + 1)]?.focus();
      } else if (event.key === "ArrowUp") {
        event.preventDefault();
        items[Math.max(0, index - 1)]?.focus();
      } else if (event.key === "Home") {
        event.preventDefault();
        items[0]?.focus();
      } else if (event.key === "End") {
        event.preventDefault();
        items[items.length - 1]?.focus();
      } else if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
        event.preventDefault();
        const threadId = items[index]?.dataset.threadId;
        if (!threadId) return;
        const isCollapsed = collapsed.has(threadId);
        if (event.key === "ArrowLeft" && !isCollapsed) toggle(threadId);
        else if (event.key === "ArrowRight" && isCollapsed) toggle(threadId);
      }
    },
    [collapsed, toggle],
  );

  const focusableThreadId = useMemo(() => {
    return resolveCloudAgentFocusableThreadId(
      tree,
      collapsed,
      selectedThreadId,
    );
  }, [collapsed, selectedThreadId, tree]);

  return (
    <section className="cloud-agent-sidebar" aria-label={t("group")} role="group">
      {deleteError?.message ? (
        <p className="cloud-agent-sidebar-error" role="alert">
          <span>{deleteError.message}</span>
          {onDismissDeleteError ? (
            <button
              type="button"
              className="cloud-agent-sidebar-retry"
              onClick={onDismissDeleteError}
            >
              {t("summaryDismiss")}
            </button>
          ) : null}
        </p>
      ) : null}
      {state === "loading" && tree.length === 0 ? (
        <p className="cloud-agent-sidebar-status">{t("loading")}</p>
      ) : state === "error" && tree.length === 0 ? (
        <p className="cloud-agent-sidebar-error" role="alert">
          <span>{t("sidebarError")}</span>
          {onRetry ? (
            <button
              type="button"
              className="cloud-agent-sidebar-retry"
              onClick={onRetry}
            >
              {t("errorRetry")}
            </button>
          ) : null}
        </p>
      ) : tree.length === 0 ? (
        <p className="cloud-agent-sidebar-status">{t("sidebarEmpty")}</p>
      ) : (
        <div
          ref={treeRef}
          className="cloud-agent-sidebar-list"
          role="none"
          onKeyDown={onKeyDown}
        >
          {tree.map((node) => (
            <CloudAgentNode
              key={node.row.threadId}
              node={node}
              collapsed={collapsed}
              focusableThreadId={focusableThreadId}
              selectedThreadId={selectedThreadId}
              onSelect={onSelect}
              onToggle={toggle}
              onDelete={onDelete}
              onOpenThreadConfig={onOpenThreadConfig}
              deletingThreadIds={deletingThreadIds}
              threadStatusByThreadId={threadStatusByThreadId}
            />
          ))}
        </div>
      )}
    </section>
  );
}

export function resolveCloudAgentFocusableThreadId(
  tree: CloudAgentTreeNode[],
  collapsed: ReadonlySet<string>,
  selectedThreadId: string | null,
): string | null {
  const containsThread = (
    nodes: CloudAgentTreeNode[],
    threadId: string,
  ): boolean =>
    nodes.some(
      (node) =>
        node.row.threadId === threadId ||
        containsThread(node.children, threadId),
    );
  const firstVisible = (nodes: CloudAgentTreeNode[]): string | null => {
    for (const node of nodes) {
      if (node.row.threadId === selectedThreadId) return selectedThreadId;
      if (collapsed.has(node.row.threadId)) {
        if (
          selectedThreadId !== null &&
          containsThread(node.children, selectedThreadId)
        ) {
          return node.row.threadId;
        }
        continue;
      }
      const child = firstVisible(node.children);
      if (child) return child;
    }
    return null;
  };
  return firstVisible(tree) ?? tree[0]?.row.threadId ?? null;
}

function CloudAgentNode({
  node,
  collapsed,
  focusableThreadId,
  selectedThreadId,
  onSelect,
  onToggle,
  onDelete,
  onOpenThreadConfig,
  deletingThreadIds,
  threadStatusByThreadId,
}: {
  node: CloudAgentTreeNode;
  collapsed: Set<string>;
  focusableThreadId: string | null;
  selectedThreadId: string | null;
  onSelect: (threadId: string) => void;
  onToggle: (threadId: string) => void;
  onDelete?: (threadId: string) => void;
  onOpenThreadConfig?: (threadId: string) => void;
  deletingThreadIds?: ReadonlySet<string>;
  threadStatusByThreadId?: ReadonlyMap<string, string>;
}) {
  const { t } = useI18n("cloudAgent");
  const { t: tComposer } = useI18n("composer");
  const row = node.row;
  const hasChildren = node.children.length > 0;
  const isCollapsed = collapsed.has(row.threadId);
  const isSelected = row.threadId === selectedThreadId;
  const isDeleting = deletingThreadIds?.has(row.threadId) ?? false;
  const name = row.name || t("unnamedAgent");
  const statusDotClass =
    threadStatusByThreadId?.get(row.threadId) ?? row.status;
  const deleteLabel = isDeleting
    ? t("deleting")
    : row.name
      ? t("deleteAgentNamed", { name: row.name })
      : t("deleteAgent");
  return (
    <div
      className="cloud-agent-sidebar-node"
      style={{ "--cloud-depth": node.depth } as CSSProperties}
      role="none"
    >
      <button
        type="button"
        role="treeitem"
        aria-level={node.depth + 2}
        aria-expanded={hasChildren ? !isCollapsed : undefined}
        aria-selected={isSelected}
        tabIndex={row.threadId === focusableThreadId ? 0 : -1}
        className={`cloud-agent-sidebar-row${isSelected ? " selected" : ""}${
          isDeleting ? " deleting" : ""
        }`}
        data-thread-id={row.threadId}
        disabled={isDeleting}
        onClick={() => onSelect(row.threadId)}
        title={name}
      >
        {hasChildren ? (
          <span
            className={`cloud-agent-sidebar-chevron${isCollapsed ? " collapsed" : ""}`}
            aria-hidden="true"
            onClick={(event) => {
              event.stopPropagation();
              onToggle(row.threadId);
            }}
          >
            <ChevronDownIcon />
          </span>
        ) : (
          <span className="cloud-agent-sidebar-chevron-spacer" aria-hidden="true" />
        )}
        <span
          className={`cloud-agent-sidebar-status-dot ${statusDotClass}`}
          title={row.statusLabel || row.status}
          aria-hidden="true"
        />
        <span className="cloud-agent-sidebar-name">{name}</span>
      </button>
      {onOpenThreadConfig ? (
        <button
          type="button"
          className="cloud-agent-sidebar-config"
          aria-label={tComposer("threadConfigNamed", { name })}
          title={tComposer("threadConfigNamed", { name })}
          disabled={isDeleting}
          onClick={(event) => {
            event.stopPropagation();
            onOpenThreadConfig(row.threadId);
          }}
        >
          <GearIcon />
        </button>
      ) : null}
      {onDelete ? (
        <button
          type="button"
          className="cloud-agent-sidebar-delete"
          aria-label={deleteLabel}
          title={deleteLabel}
          disabled={isDeleting}
          onClick={(event) => {
            event.stopPropagation();
            onDelete(row.threadId);
          }}
        >
          <TrashIcon />
        </button>
      ) : null}
      {hasChildren && !isCollapsed ? (
        <div className="cloud-agent-sidebar-children" role="group">
          {node.children.map((child) => (
            <CloudAgentNode
              key={child.row.threadId}
              node={child}
              collapsed={collapsed}
              focusableThreadId={focusableThreadId}
              selectedThreadId={selectedThreadId}
              onSelect={onSelect}
              onToggle={onToggle}
              onDelete={onDelete}
              onOpenThreadConfig={onOpenThreadConfig}
              deletingThreadIds={deletingThreadIds}
              threadStatusByThreadId={threadStatusByThreadId}
            />
          ))}
        </div>
      ) : null}
    </div>
  );
}
