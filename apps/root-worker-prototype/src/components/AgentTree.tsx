import "../i18n/catalogs/conversation";
import "../i18n/catalogs/composer";
import { useI18n } from "../i18n/react";
import { useLayoutEffect, useRef, useState, type CSSProperties } from "react";

import {
  getThreadProviderBadge,
  isRootThread,
  treeThreadLifecycleStatusClass,
  treeThreadLifecycleStatusLabelForNode,
} from "../lib/thread";
import type { TreeNode } from "../types";
import { GearIcon, TrashIcon } from "./icons";
import { DisclosureChevron } from "./ui";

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
  onArchiveRootThread,
  onArchiveThread,
  onSelect,
  onToggle,
  onOpenConfig,
  selectedThreadId,
  focusableThreadId,
}: {
  collapsedSet: Set<string>;
  deletingThreadIds: Set<string>;
  node: TreeNode;
  depth: number;
  onArchiveRootThread: (threadId: string) => void;
  onArchiveThread: (threadId: string) => void;
  onSelect: (threadId: string) => void;
  onToggle: (threadId: string) => void;
  onOpenConfig?: (threadId: string) => void;
  selectedThreadId: string | null;
  focusableThreadId?: string | null;
}) {
  const { t: tConversation } = useI18n("conversation");
  const { t: tComposer } = useI18n("composer");
  const count = node.descendantCount;
  const isCollapsed = collapsedSet.has(node.threadId);
  const hasChildren = node.children.length > 0;
  const isDeleting = deletingThreadIds.has(node.threadId);
  const isSelected = node.threadId === selectedThreadId;
  const statusLabel = node.isPlaceholder
    ? node.placeholderStatus ?? node.label
    : treeThreadLifecycleStatusLabelForNode(node);
  const statusClass = treeThreadLifecycleStatusClass(node);
  const displayLabel = node.isPlaceholder
    ? node.label
    : formatAgentTreeDisplayLabel(node.label);
  const providerBadge = node.isPlaceholder
    ? null
    : getThreadProviderBadge(node.thread);
  const providerBadgeName = providerBadge
    ? (providerBadge.shortName ??
      tConversation(
        providerBadge.kind === "native" ? "providerBadgeNative" : "providerBadgeAcp",
      ))
    : null;
  const providerBadgeLabel = providerBadgeName
    ? tConversation("providerBadge", { provider: providerBadgeName })
    : null;
  // Status label and descendant counts stay in the accessible name, while the
  // visible row is the single-line VS Code-style chevron + status dot + name.
  const accessibleLabel = [
    node.label,
    providerBadgeName,
    statusLabel,
    count > 0 ? tConversation("descendants", { count }) : null,
    isDeleting ? tConversation("deleting") : null,
  ]
    .filter(Boolean)
    .join(", ");
  const isRootRow =
    depth === 1 || Boolean(node.thread && isRootThread(node.thread));
  const deleteLabel = isRootRow
    ? tConversation("deleteThreadNamed", { name: node.label })
    : count > 0
      ? tComposer("deleteAgentTree")
      : tComposer("deleteAgent");
  const archiveNode = isRootRow ? onArchiveRootThread : onArchiveThread;
  const configLabel = tComposer("threadConfigNamed", { name: node.label });
  const identityRef = useRef<HTMLSpanElement | null>(null);
  const badgeWidthRef = useRef(0);
  // The provider badge yields to the label: when the row cannot fit the full
  // name plus the badge, the badge hides so the name keeps its full width
  // instead of being truncated. The provider still reaches assistive tech
  // through the row's accessible name (see `accessibleLabel`).
  const [providerBadgeCollapsed, setProviderBadgeCollapsed] = useState(false);

  useLayoutEffect(() => {
    badgeWidthRef.current = 0;
    setProviderBadgeCollapsed(false);
  }, [providerBadgeName]);

  useLayoutEffect(() => {
    const identity = identityRef.current;
    if (!identity || !providerBadge) {
      return;
    }
    const measure = () => {
      const label = identity.querySelector<HTMLElement>("strong");
      const badge = identity.querySelector<HTMLElement>(
        ".tree-node-provider-badge",
      );
      if (!label || !badge) {
        return;
      }
      const visibleBadgeWidth = badge.getBoundingClientRect().width;
      if (visibleBadgeWidth > 0) {
        badgeWidthRef.current = visibleBadgeWidth;
      }
      const badgeWidth = badgeWidthRef.current;
      if (badgeWidth <= 0) {
        return;
      }
      const identityStyle = getComputedStyle(identity);
      const gap =
        Number.parseFloat(identityStyle.columnGap) ||
        Number.parseFloat(identityStyle.gap) ||
        6;
      const status = identity.querySelector<HTMLElement>(".tree-inline-status");
      const statusWidth = status ? status.getBoundingClientRect().width : 0;
      const spaceWithBadge =
        identity.clientWidth - statusWidth - gap * 2 - badgeWidth;
      const shouldCollapse = label.scrollWidth > spaceWithBadge;
      setProviderBadgeCollapsed((current) =>
        current === shouldCollapse ? current : shouldCollapse,
      );
    };
    measure();
    if (typeof ResizeObserver === "undefined") {
      return;
    }
    const observer = new ResizeObserver(measure);
    observer.observe(identity);
    return () => observer.disconnect();
  }, [providerBadge, providerBadgeName, providerBadgeCollapsed]);

  return (
    <div
      className="tree-node"
      style={{ "--depth": depth } as CSSProperties}
      role="none"
    >
      <div className="tree-node-row">
        <button
          type="button"
          role="treeitem"
          aria-level={depth + 1}
          aria-expanded={hasChildren ? !isCollapsed : undefined}
          aria-selected={isSelected}
          tabIndex={node.threadId === focusableThreadId ? 0 : -1}
          className={`ui-row tree-node-button ${isSelected ? "selected" : ""} ${isDeleting ? "deleting" : ""}`}
          data-thread-id={node.threadId}
          aria-label={accessibleLabel}
          title={node.label}
          disabled={isDeleting}
          onClick={() => {
            if (!node.isPlaceholder) {
              onSelect(node.threadId);
            }
          }}
        >
          <span className="tree-node-leading">
            {hasChildren ? (
              <DisclosureChevron
                isOpen={!isCollapsed}
                className="tree-toggle"
                onClick={(event) => {
                  event.stopPropagation();
                  onToggle(node.threadId);
                }}
              />
            ) : (
              <span className="tree-spacer" />
            )}
          </span>
          <span className="tree-node-copy">
            <span className="tree-node-identity" ref={identityRef}>
              <span
                className={`tree-inline-status ${statusClass}`}
                title={statusLabel}
                aria-hidden="true"
              />
              <strong title={node.label}>{displayLabel}</strong>
              {providerBadge ? (
                <span
                  className={`tree-node-provider-badge${providerBadgeCollapsed ? " tree-node-provider-badge--hidden" : ""}`}
                  title={providerBadgeLabel ?? undefined}
                  aria-label={providerBadgeLabel ?? undefined}
                >
                  {providerBadgeName}
                </span>
              ) : null}
            </span>
          </span>
        </button>
        {node.thread && !node.isPlaceholder ? (
          <>
            {onOpenConfig ? (
              <button
                type="button"
                className="ui-row__act tree-config-button"
                aria-label={configLabel}
                title={configLabel}
                disabled={isDeleting}
                onClick={(event) => {
                  event.stopPropagation();
                  onOpenConfig(node.threadId);
                }}
              >
                <GearIcon />
              </button>
            ) : null}
            <button
              type="button"
              className="ui-row__act ui-row__act--danger tree-delete-button"
              aria-label={deleteLabel}
              title={deleteLabel}
              disabled={isDeleting}
              onClick={(event) => {
                event.stopPropagation();
                archiveNode(node.threadId);
              }}
            >
              <TrashIcon />
            </button>
          </>
        ) : null}
      </div>
      {hasChildren && !isCollapsed ? (
        <div className="tree-node-children" role="group">
          {node.children.map((child) => (
            <AgentTreeNode
              key={child.key}
              collapsedSet={collapsedSet}
              deletingThreadIds={deletingThreadIds}
              depth={depth + 1}
              node={child}
              onArchiveRootThread={onArchiveRootThread}
              onArchiveThread={onArchiveThread}
              onSelect={onSelect}
              onToggle={onToggle}
              onOpenConfig={onOpenConfig}
              selectedThreadId={selectedThreadId}
              focusableThreadId={focusableThreadId}
            />
          ))}
        </div>
      ) : null}
    </div>
  );
}
