import "../i18n/catalogs/conversation";
import { useI18n } from "../i18n/react";
import type { CSSProperties, MouseEvent } from "react";

import {
  treeThreadLifecycleStatusClass,
  treeThreadLifecycleStatusLabelForNode,
} from "../lib/thread";
import type { TreeMenuState, TreeNode } from "../types";
import { ChevronDownIcon, RobotIcon, TrashIcon } from "./icons";

export function formatAgentTreeDisplayLabel(label: string) {
  if (!label.startsWith("/")) {
    return label;
  }
  const normalizedPath = label.replace(/\/+$/, "");
  return normalizedPath.split("/").at(-1) || "/";
}

export function AgentTreeNode({
  collapsedSet,
  deletingThreadIds,
  node,
  depth,
  onArchive,
  onSelect,
  onToggle,
  onOpenMenu,
  selectedThreadId,
  focusableThreadId,
}: {
  collapsedSet: Set<string>;
  deletingThreadIds: Set<string>;
  node: TreeNode;
  depth: number;
  onArchive: (threadId: string) => void;
  onSelect: (threadId: string) => void;
  onToggle: (threadId: string) => void;
  onOpenMenu: (menu: TreeMenuState | null) => void;
  selectedThreadId: string | null;
  focusableThreadId?: string | null;
}) {
  const { t: tConversation } = useI18n("conversation");
  const count = node.descendantCount;
  const isCollapsed = collapsedSet.has(node.threadId);
  const hasChildren = node.children.length > 0;
  const isVisualRoot = depth === 0;
  const isDeleting = deletingThreadIds.has(node.threadId);
  const statusClass = treeThreadLifecycleStatusClass(node);
  const statusLabel = node.isPlaceholder
    ? node.path
    : treeThreadLifecycleStatusLabelForNode(node);
  const displayLabel = node.isPlaceholder
    ? node.label
    : formatAgentTreeDisplayLabel(node.label);
  const accessibleLabel = [
    node.label,
    statusLabel,
    count > 0 ? tConversation("descendants", { count }) : null,
    isDeleting ? tConversation("deleting") : null,
  ]
    .filter(Boolean)
    .join(", ");
  const openContextMenu = (event: MouseEvent<HTMLElement>) => {
    event.preventDefault();
    event.stopPropagation();
    if (node.isPlaceholder || !node.thread) {
      onOpenMenu(null);
      return;
    }
    onOpenMenu({
      threadId: node.threadId,
      x: event.clientX,
      y: event.clientY,
    });
  };

  return (
    <div
      className={`tree-node ${isVisualRoot ? "tree-node-root" : ""}`}
      style={{ "--depth": depth } as CSSProperties}
      onContextMenu={openContextMenu}
      role="none"
    >
      <button
        type="button"
        role="treeitem"
        aria-level={depth + 1}
        aria-expanded={hasChildren ? !isCollapsed : undefined}
        aria-selected={node.threadId === selectedThreadId}
        tabIndex={node.threadId === focusableThreadId ? 0 : -1}
        className={`tree-node-button ${node.threadId === selectedThreadId ? "selected" : ""} ${isDeleting ? "deleting" : ""}`}
        data-thread-id={node.threadId}
        aria-label={accessibleLabel}
        title={node.label}
        disabled={isDeleting}
        onContextMenu={openContextMenu}
        onClick={() => {
          if (!node.isPlaceholder) {
            onSelect(node.threadId);
          }
        }}
      >
        <span className="tree-node-leading">
          {hasChildren ? (
            <span
              className={`tree-toggle ${isCollapsed ? "collapsed" : ""}`}
              onClick={(event) => {
                event.stopPropagation();
                onToggle(node.threadId);
              }}
            >
              <ChevronDownIcon />
            </span>
          ) : (
            <span className="tree-spacer" />
          )}
          <span className="tree-agent-column">
            <span className="tree-agent-icon">
              <RobotIcon />
            </span>
            <span
              className={`tree-inline-status ${statusClass}`}
              title={statusLabel}
              aria-label={statusLabel}
            />
          </span>
        </span>
        <span className="tree-node-copy">
          <span className="tree-node-identity">
            <strong title={node.label}>{displayLabel}</strong>
          </span>
          <span className="tree-node-status">{statusLabel}</span>
        </span>
        {count > 0 ? <span className="tree-count">{count}</span> : null}
      </button>
      {node.thread && depth === 1 ? (
        <button
          type="button"
          className="tree-delete-button"
          aria-label={tConversation("deleteThreadNamed", { name: node.label })}
          title={tConversation("deleteThreadNamed", { name: node.label })}
          onClick={(event) => {
            event.stopPropagation();
            onArchive(node.threadId);
          }}
        >
          <TrashIcon />
        </button>
      ) : null}
      {hasChildren && !isCollapsed ? (
        <div className="tree-node-children" role="group">
          {node.children.map((child) => (
            <AgentTreeNode
              key={child.key}
              collapsedSet={collapsedSet}
              deletingThreadIds={deletingThreadIds}
              depth={depth + 1}
              node={child}
              onArchive={onArchive}
              onSelect={onSelect}
              onToggle={onToggle}
              onOpenMenu={onOpenMenu}
              selectedThreadId={selectedThreadId}
              focusableThreadId={focusableThreadId}
            />
          ))}
        </div>
      ) : null}
    </div>
  );
}
