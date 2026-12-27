import React, {
  useEffect,
  useLayoutEffect,
  useMemo,
  useReducer,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { CheckIcon, CollapseIcon, CopyIcon } from "./icons";
import { DisclosureChevron } from "./ui";
import { JsonSchemaViewer } from "./JsonSchemaViewer";
import { initText } from "../i18n/catalogs/initContext";
import { useI18n } from "../i18n/react";
import { assertNever, formatByteSize } from "../lib/shared";
import {
  buildContextSectionPresentation,
  initContextAgentRoleFields,
  initialContextInspectorUiState,
  withVisibleInitContextSections,
  reduceContextInspectorUiState,
  type ContextInspectorMode,
  type InjectedContextItem,
} from "../lib/contextInspector";

function initContextSectionTypeLabel(type: string): string {
  const t = initText();
  // `agents` (Agent types) was removed from the protocol; legacy rollouts that
  // still carry it are dropped from the Init Context view, and if one reaches
  // a label lookup it falls back to the neutral context label.
  if (type === "agents") {
    return t("context");
  }
  return (t as (key: string) => string)(type);
}

function contextSectionLabel(
  section: InjectedContextItem["sections"][number],
  index: number,
  structured: ReturnType<typeof buildContextSectionPresentation>["structured"],
) {
  const t = initText();
  return structured ? initContextSectionTypeLabel(structured.type) : section.label.trim() || t("section", { index: index + 1 });
}

function ContextInspectorHeader({ title }: { title: string }) {
  return (
    <header className="panel-content-header context-inspector-header">
      <div className="panel-content-copy">
        <h2 id="context-inspector-title" tabIndex={-1}>
          {title}
        </h2>
      </div>
    </header>
  );
}

export function ContextInspector({
  item,
  modes = {},
  selectedSectionIndex,
  showHeader = true,
  onSelectSection,
  onUpdateMode,
}: {
  item: InjectedContextItem;
  modes?: Record<string, ContextInspectorMode>;
  selectedSectionIndex: number | null;
  showHeader?: boolean;
  onSelectSection?: (sectionIndex: number | null) => void;
  onUpdateMode?: (sectionKey: string, mode: ContextInspectorMode) => void;
}) {
  const { t } = useI18n("initContext");
  // Removed sections (legacy Agent types) never reach the tab strip or overview.
  item = withVisibleInitContextSections(item);
  const inspectorRef = useRef<HTMLDivElement | null>(null);
  const tabListRef = useRef<HTMLDivElement | null>(null);
  const previousSectionIndex = useRef(selectedSectionIndex);
  const [uiState, dispatchUi] = useReducer(
    reduceContextInspectorUiState,
    item.id,
    initialContextInspectorUiState,
  );
  useEffect(() => {
    dispatchUi({ type: "resetItem", itemId: item.id });
  }, [item.id]);
  const effectiveUiState =
    uiState.itemId === item.id
      ? { ...uiState, modes: { ...uiState.modes, ...modes } }
      : initialContextInspectorUiState(item.id);
  const selectedSection =
    selectedSectionIndex == null
      ? null
      : (item.sections[selectedSectionIndex] ?? null);
  const selectedPresentation = selectedSection
    ? buildContextSectionPresentation(selectedSection.structured, selectedSection.text, selectedSection.kind)
    : null;
  const dismissedSelection = useRef(false);
  useEffect(() => {
    if (selectedSectionIndex != null) {
      dismissedSelection.current = false;
      return;
    }
    if (dismissedSelection.current || item.sections.length === 0) return;
    // Open on the first section so the panel never shows an empty body.
    onSelectSection?.(0);
  }, [item.id, item.sections.length, selectedSectionIndex]);
  useEffect(() => {
    const changed = previousSectionIndex.current !== selectedSectionIndex;
    previousSectionIndex.current = selectedSectionIndex;
    if (changed && selectedSectionIndex != null) {
      const scroll = inspectorRef.current?.closest(".context-inspector-route-scroll")
        ?? inspectorRef.current?.querySelector(".context-inspector-scroll");
      if (scroll) scroll.scrollTop = 0;
      inspectorRef.current
        ?.querySelector<HTMLElement>(".context-inspector-semantic h3")
        ?.focus({ preventScroll: true });
    }
  }, [item.id, selectedSectionIndex]);

  const presentations = item.sections.map((section) =>
    buildContextSectionPresentation(section.structured, section.text, section.kind),
  );
  const baseLabels = item.sections.map((section, index) =>
    contextSectionLabel(section, index, presentations[index].structured),
  );
  const labelCounts = new Map<string, number>();
  for (const label of baseLabels) labelCounts.set(label, (labelCounts.get(label) ?? 0) + 1);
  const tabs: ContextInspectorTab[] = item.sections.map((section, index) => ({
    index,
    // Repeated kinds stay distinguishable by their captured section label.
    label: (labelCounts.get(baseLabels[index]) ?? 0) > 1 && section.label.trim()
      ? section.label.trim()
      : baseLabels[index],
    size: formatByteSize(new TextEncoder().encode(section.text).byteLength),
    kind: presentations[index].kind,
  }));
  const pendingTabFocus = useRef<number | null>(null);
  function focusTab(index: number | null) {
    if (index == null) return;
    tabListRef.current
      ?.querySelectorAll<HTMLButtonElement>(".context-inspector-tab")
      ?.[index]?.focus({ preventScroll: true });
  }
  function moveTab(current: number, delta: number | "first" | "last") {
    if (tabs.length === 0) return;
    const next = delta === "first" ? 0
      : delta === "last" ? tabs.length - 1
        : Math.min(tabs.length - 1, Math.max(0, current + delta));
    pendingTabFocus.current = next;
    onSelectSection?.(next);
  }
  useEffect(() => {
    if (pendingTabFocus.current == null) return;
    const index = pendingTabFocus.current;
    pendingTabFocus.current = null;
    focusTab(Math.min(index, tabs.length - 1));
  }, [selectedSectionIndex]);

  return (
    <div
      ref={inspectorRef}
      className="skills-panel context-inspector-panel"
      onKeyDown={(event) => {
        // Escape leaves the selected section and returns focus to its tab.
        if (event.key !== "Escape" || selectedSectionIndex == null) return;
        event.preventDefault();
        event.stopPropagation();
        pendingTabFocus.current = selectedSectionIndex;
        dismissedSelection.current = true;
        onSelectSection?.(null);
      }}
    >
      {showHeader ? <ContextInspectorHeader title={t("title")} /> : null}

      <div
        className={
          showHeader
            ? "skills-scroll context-inspector-scroll"
            : "context-inspector-content"
        }
      >
        <div
          ref={tabListRef}
          className="context-inspector-tabs"
          role="tablist"
          aria-label={t("sectionSelector")}
        >
          {tabs.map((tab) => {
            const selected = selectedSectionIndex === tab.index;
            return (
              <button
                key={`${tab.label}:${tab.index}`}
                type="button"
                role="tab"
                className={`context-inspector-tab${selected ? " selected" : ""}`}
                aria-selected={selected}
                tabIndex={selected || (selectedSectionIndex == null && tab.index === 0) ? 0 : -1}
                title={tab.label}
                onClick={() => onSelectSection?.(tab.index)}
                onKeyDown={(event) => {
                  if (event.key === "ArrowRight") { event.preventDefault(); moveTab(tab.index, 1); }
                  else if (event.key === "ArrowLeft") { event.preventDefault(); moveTab(tab.index, -1); }
                  else if (event.key === "Home") { event.preventDefault(); moveTab(tab.index, "first"); }
                  else if (event.key === "End") { event.preventDefault(); moveTab(tab.index, "last"); }
                  else if (event.key === "Enter" || event.key === " ") {
                    event.preventDefault();
                    onSelectSection?.(tab.index);
                  }
                }}
              >
                <span className={`context-section-kind ${tab.kind}`} />
                <span className="context-inspector-tab-label">{tab.label}</span>
                <span className="context-inspector-tab-size">{tab.size}</span>
              </button>
            );
          })}
        </div>

        {tabs.length === 0 ? (
          <section className="context-inspector-empty">
            <strong>{t("noSections")}</strong>
          </section>
        ) : selectedSection && selectedPresentation ? (
          <ContextInspectorSection
            index={selectedSectionIndex ?? 0}
            label={selectedSection.label}
            text={selectedSection.text}
            presentation={selectedPresentation}
            sectionKey={`${item.id}:${contextSectionStateKey(
              selectedSection,
              selectedSectionIndex ?? 0,
              selectedPresentation.kind,
            )}`}
            uiState={effectiveUiState}
            dispatchUi={dispatchUi}
            onUpdateMode={onUpdateMode}
          />
        ) : null}
      </div>
    </div>
  );
}

export function ContextInspectorPanel({
  threadId,
  scrollMemory,
  item,
  requestedItemId,
  selectedSectionIndex,
  modes = {},
  loading = false,
  onRetry,
  onSelectSection,
  onUpdateMode,
}: {
  threadId: string | null;
  scrollMemory?: Map<string, number>;
  item: InjectedContextItem | null;
  requestedItemId: string | null;
  selectedSectionIndex: number | null;
  modes?: Record<string, ContextInspectorMode>;
  loading?: boolean;
  onRetry?: () => void;
  onSelectSection?: (sectionIndex: number | null) => void;
  onUpdateMode?: (sectionKey: string, mode: ContextInspectorMode) => void;
}) {
  const { t } = useI18n("initContext");
  const scrollRef = useRef<HTMLDivElement | null>(null);
  useLayoutEffect(() => {
    if (threadId && scrollRef.current) {
      scrollRef.current.scrollTop = scrollMemory?.get(threadId) ?? 0;
    }
  }, [scrollMemory, threadId]);
  return (
    <aside
      id="context-inspector-panel"
      className="context-inspector-view"
      aria-labelledby="context-inspector-title"
      aria-busy={loading}
    >
      <div className="skills-panel context-inspector-route">
        <ContextInspectorHeader title={t("title")} />
        <div
          ref={scrollRef}
          className="skills-scroll context-inspector-route-scroll"
          onScroll={(event) => {
            if (threadId) {
              scrollMemory?.set(threadId, event.currentTarget.scrollTop);
            }
          }}
        >
          {loading ? (
            <section className="context-inspector-empty" role="status">
              <strong>{t("loading")}</strong>
            </section>
          ) : requestedItemId === null ? (
            <section className="context-inspector-empty">
              <strong>{t("noCurrent")}</strong>
            </section>
          ) : !item ? (
            <section className="context-inspector-unavailable" role="alert">
              <strong>{t("unavailable")}</strong>
              <button type="button" onClick={onRetry}>
                {t("retryThread")}
              </button>
            </section>
          ) : (
            <ContextInspector
              item={item}
              modes={modes}
              selectedSectionIndex={selectedSectionIndex}
              showHeader={false}
              onSelectSection={onSelectSection}
              onUpdateMode={onUpdateMode}
            />
          )}
        </div>
      </div>
    </aside>
  );
}

type ContextInspectorTab = {
  index: number;
  label: string;
  size: string;
  kind: ReturnType<typeof buildContextSectionPresentation>["kind"];
};

function ContextInspectorSection({
  index,
  label,
  text,
  presentation,
  sectionKey,
  uiState,
  dispatchUi,
  onUpdateMode,
}: {
  index: number;
  label: string;
  text: string;
  presentation: ReturnType<typeof buildContextSectionPresentation>;
  sectionKey: string;
  uiState: ReturnType<typeof initialContextInspectorUiState>;
  dispatchUi: React.Dispatch<
    Parameters<typeof reduceContextInspectorUiState>[1]
  >;
  onUpdateMode?: (sectionKey: string, mode: ContextInspectorMode) => void;
}) {
  const t = initText();
  const sectionRef = useRef<HTMLElement | null>(null);
  const hasStructured = presentation.availability === "structured";
  const mode = hasStructured
    ? (uiState.modes[sectionKey] ?? "structured")
    : "exact";
  const expandedKeys = [...uiState.expandedKeys].filter((key) =>
    key.startsWith(`${sectionKey}:`),
  );
  const collapseAll =
    expandedKeys.length > 0
      ? () => {
          const first = [...(sectionRef.current?.querySelectorAll<HTMLButtonElement>(
            ".context-inspector-disclosure > button",
          ) ?? [])].find((button) => expandedKeys.includes(button.dataset.disclosureKey ?? ""));
          dispatchUi({ type: "collapseSection", sectionKey });
          if (first instanceof HTMLButtonElement) first.focus();
        }
      : undefined;
  return (
    <>
      <section ref={sectionRef} className="context-inspector-semantic">
        <div className="context-section-header">
          <h3 className="sr-only" tabIndex={-1}>{presentation.structured ? initContextSectionTypeLabel(presentation.structured.type) : label.trim() || t("section", { index: index + 1 })}</h3>
          {hasStructured ? (
            <div
              className="context-inspector-mode-switch"
              role="group"
              aria-label={t("presentation")}
            >
              <button
                type="button"
                className={mode === "structured" ? "selected" : ""}
                aria-pressed={mode === "structured"}
                onClick={() => {
                  dispatchUi({ type: "setMode", sectionKey, mode: "structured" });
                  onUpdateMode?.(sectionKey, "structured");
                }}
              >
                {t("structured")}
              </button>
              <button
                type="button"
                className={mode === "exact" ? "selected" : ""}
                aria-pressed={mode === "exact"}
                onClick={() => {
                  dispatchUi({ type: "setMode", sectionKey, mode: "exact" });
                  onUpdateMode?.(sectionKey, "exact");
                }}
              >
                {t("exact")}
              </button>
            </div>
          ) : null}
          <div className="context-inspector-header-actions">
            <ContextCopyButton label={t("copyExact")} text={text} />
            {mode === "structured" && collapseAll ? (
              <button
                type="button"
                className="context-inspector-collapse context-inspector-icon-button"
                aria-label={t("collapseAll")}
                title={t("collapseAll")}
                onClick={collapseAll}
              >
                <CollapseIcon />
              </button>
            ) : null}
          </div>
        </div>
        {mode === "structured" && presentation.structured ? (
          <StructuredContextFacts
            structured={presentation.structured}
            sectionKey={sectionKey}
            expandedKeys={uiState.expandedKeys}
            onToggle={(disclosureKey) =>
              dispatchUi({ type: "toggleDisclosure", disclosureKey })
            }
          />
        ) : !hasStructured ? (
          <span className="context-inspector-tag" role="status">{t("exact")}</span>
        ) : null}
      </section>

      <section className="context-inspector-exact" hidden={mode !== "exact"}>
        <pre tabIndex={0} aria-label={t("exactText")}>{text}</pre>
      </section>
    </>
  );
}

function ContextCopyButton({ label, text }: { label: string; text: string }) {
  const t = initText();
  const [status, setStatus] = useState<"copied" | "failed" | null>(null);
  return (
    <span className="context-inspector-copy-control">
      <button
        type="button"
        className="context-inspector-icon-button"
        aria-label={label}
        title={label}
        onClick={() => {
          void copyContextText(text).then((copied) =>
            setStatus(copied ? "copied" : "failed"),
          );
        }}
      >
        {status === "copied" ? <CheckIcon /> : <CopyIcon />}
      </button>
      <span className="context-inspector-copy-status" aria-live="polite">
        {status === "copied" ? t("copied", { label }) : status === "failed" ? t("copyFailed") : ""}
      </span>
    </span>
  );
}

export async function copyContextText(
  text: string,
  writeText: (value: string) => Promise<void> = (value) =>
    navigator.clipboard.writeText(value),
): Promise<boolean> {
  try {
    await writeText(text);
    return true;
  } catch {
    return false;
  }
}

function StructuredContextFacts({
  structured,
  sectionKey,
  expandedKeys,
  onToggle,
}: {
  structured: NonNullable<
    ReturnType<typeof buildContextSectionPresentation>["structured"]
  >;
  sectionKey: string;
  expandedKeys: ReadonlySet<string>;
  onToggle: (key: string) => void;
}) {
  const t = initText();
  switch (structured.type) {
    case "permissions":
      return (
        <div className="context-inspector-status-groups">
          <SemanticGroup title={t("approval")}>
            <ContextFactList
              facts={[
                [t("approvalPolicy"), structured.approvalPolicy ?? t("unknown")],
                [t("reviewer"), structured.approvalsReviewer ??
                  (structured.approvalPolicy === "never" ? t("notApplicable") : t("unknown"))],
              ]}
            />
          </SemanticGroup>
          <SemanticGroup title={t("sandboxNetwork")}>
            <ContextFactList
              facts={[
                [t("sandboxPolicy"), structured.sandboxPolicy ?? t("unknown")],
                [t("writableRoots"), structured.sandboxPolicy === "danger-full-access"
                  && structured.writableRoots.length === 0
                  ? t("fullDisk") : structured.writableRoots],
                [t("networkAccess"), statusBadge(structured.networkAccess)],
              ]}
            />
          </SemanticGroup>
          <SemanticGroup title={t("permissionTools")}>
            <ContextFactList
              facts={[
                [t("interactiveApproval"), statusBadge(structured.execPermissionApprovals)],
                [
                  t("permissionRequests"),
                  statusBadge(structured.requestPermissionsTool),
                ],
              ]}
            />
          </SemanticGroup>
        </div>
      );
    case "apps":
      return (
        <ContextFactList
          facts={[[t("availability"), statusBadge(structured.available)]]}
        />
      );
    case "skills":
      return (
        <CollectionRenderer
          emptyCopy={t("noSkills")}
          items={structured.skills.map((skill, itemIndex) => ({
            key: `${itemIndex}`,
            title: skill.name,
            summary: skill.description,
            meta: `${skill.path} · ${skill.scope}`,
            detail: (
              <ContextFactList
                facts={[
                  [t("description"), skill.description, true],
                  [t("location"), skill.path],
                  [t("scope"), skill.scope],
                ]}
              />
            ),
          }))}
          sectionKey={sectionKey}
          rendererKind="skills"
          expandedKeys={expandedKeys}
          onToggle={onToggle}
          footer={
            <ContextFactList
              facts={[
                [t("total"), structured.totalCount],
                [t("omitted"), structured.omittedCount],
                [t("rootAliases"), structured.rootAliases],
                [
                  t("truncatedDescriptions"),
                  t("chars", { count: structured.truncatedDescriptionCount, chars: structured.truncatedDescriptionChars }),
                ],
              ]}
            />
          }
        />
      );
    case "workflows":
      return (
        <CollectionRenderer
          emptyCopy={t("noWorkflows")}
          items={structured.workflows.map((workflow, itemIndex) => ({
            key: workflow.id || `${itemIndex}`,
            title: workflow.name,
            summary: workflow.description,
            meta: workflow.source,
            detail: (
              <ContextFactList
                facts={[
                  [t("description"), workflow.description, true],
                  [t("id"), workflow.id],
                  [t("source"), workflow.source],
                  [t("whenToUse"), workflow.whenToUse],
                ]}
              />
            ),
          }))}
          sectionKey={sectionKey}
          rendererKind="workflows"
          expandedKeys={expandedKeys}
          onToggle={onToggle}
          footer={<span>{t("omittedCount", { count: structured.omittedCount })}</span>}
        />
      );
    case "agentRole": {
      // Role facts come from the thread's role.md; name, description, and path
      // are optional, and legacy `source` is intentionally not shown.
      const role = initContextAgentRoleFields(structured);
      const facts: Array<[string, ReactNode, boolean?]> = [];
      if (role.name) {
        facts.push([t("role"), role.name]);
      }
      if (role.description) {
        facts.push([t("description"), role.description, true]);
      }
      if (role.roleFilePath) {
        facts.push([t("roleFile"), role.roleFilePath]);
      }
      return (
        <>
          {facts.length > 0 ? (
            <ContextFactList facts={facts} />
          ) : (
            <TypedEmpty copy={t("noDescription")} />
          )}
        </>
      );
    }
    case "environment":
      return (
        <div className="context-inspector-status-groups">
          <div>
            <ContextFactList
              facts={[
                [t("currentDate"), structured.currentDate ?? t("unknown")],
                [t("timezone"), structured.timezone ?? t("unknown")],
              ]}
            />
          </div>
          {structured.environments.map((environment, environmentIndex) => (
            <SemanticGroup
              key={`${environment.id}:${environmentIndex}`}
              title={environment.id ?? t("environmentIndex", { index: environmentIndex + 1 })}
            >
              <ContextFactList
                facts={[
                  [t("workingDirectory"), environment.cwd],
                  [t("shell"), environment.shell],
                ]}
              />
            </SemanticGroup>
          ))}
          {structured.network ? (
            <SemanticGroup title={t("networkPolicy")}>
              <ContextFactList
                facts={[
                  [t("allowedDomains"), structured.network.allowedDomains],
                  [t("deniedDomains"), structured.network.deniedDomains],
                ]}
              />
            </SemanticGroup>
          ) : null}
        </div>
      );
    case "runtimeActivity":
      return (
        <div className="context-inspector-status-groups">
          <SemanticGroup
            title={t("commands")}
          >
            {structured.runningCommands.length > 0 ? (
              <CollectionRenderer
                emptyCopy={t("noCommands")}
                items={structured.runningCommands.map((command) => ({
                  key: String(command.commandId),
                  title: t("command", { id: command.commandId }),
                  summary: command.label,
                  meta: command.callId,
                  detail: (
                    <ContextFactList
                      facts={[
                        [t("label"), command.label],
                        [t("callId"), command.callId],
                        ["TTY", yesNo(command.tty)],
                        [t("notify"), command.notifyOn],
                        [t("latestOutput"), command.latestOutputTail ?? t("none")],
                        [t("outputTruncated"), yesNo(command.outputTruncated)],
                      ]}
                    />
                  ),
                }))}
                sectionKey={sectionKey}
                rendererKind="runtime-command"
                expandedKeys={expandedKeys}
                onToggle={onToggle}
              />
            ) : (
              <TypedEmpty copy={t("noCommands")} />
            )}
          </SemanticGroup>
          <ContextFactList facts={[
            [t("pendingSources"), structured.pendingPollEventSourceCount],
            [t("pendingItems"), structured.pendingPollEventItemCount],
            [t("activeSubscriptions"), structured.activeSubscriptionCount],
          ]} />
        </div>
      );
    case "mcpServers":
      return (
        <CollectionRenderer
          emptyCopy={t("noMcpServers")}
          items={structured.servers.map((server, itemIndex) => ({
            key: `${itemIndex}`,
            title: server.name,
            summary: server.instructions,
            detail: (
              <ContextFactList
                facts={[[t("instructions"), server.instructions, true]]}
              />
            ),
          }))}
          sectionKey={sectionKey}
          rendererKind="mcpServers"
          expandedKeys={expandedKeys}
          onToggle={onToggle}
        />
      );
    case "tools":
      return (
        <div className="context-inspector-tool-groups">
          {structured.tools.length === 0 ? (
            <TypedEmpty copy={t("noTools")} />
          ) : (
            toolGroups(structured.tools).map(([namespace, tools]) => (
                <CollectionRenderer
                  key={namespace}
                  emptyCopy={t("noTools")}
                  items={tools.map(({ tool, index }) => ({
                    key: tool.name ?? `${index}`,
                    title: canonicalToolName(tool),
                    summary:
                      tool.description?.trim() || t("noDescription"),
                    meta: toolSchemaStatus(tool.inputSchema),
                    detail: (
                      <ToolDetails
                        tool={tool}
                        toolIndex={index}
                        sectionKey={sectionKey}
                        expandedKeys={expandedKeys}
                        onToggle={onToggle}
                      />
                    ),
                  }))}
                  sectionKey={sectionKey}
                  rendererKind={`tools:${namespace}`}
                  expandedKeys={expandedKeys}
                  onToggle={onToggle}
                />
            ))
          )}
        </div>
      );
    default:
      // The client no longer renders `multiAgentContext` (agent identity is
      // client-owned and shown in the tree). Any unhandled/removed variant is
      // treated like an unknown structured shape: fall back to exact text.
      return <TypedEmpty copy={t("exact")} />;
  }
}

type CollectionItem = {
  key: string;
  title: string;
  summary: string;
  meta?: string;
  detail: ReactNode;
};

function CollectionRenderer({
  emptyCopy,
  items,
  sectionKey,
  rendererKind,
  expandedKeys,
  onToggle,
  footer,
}: {
  emptyCopy: string;
  items: CollectionItem[];
  sectionKey: string;
  rendererKind: string;
  expandedKeys: ReadonlySet<string>;
  onToggle: (key: string) => void;
  footer?: ReactNode;
}) {
  return (
    <div className="context-inspector-collection">
      {items.length === 0 ? <TypedEmpty copy={emptyCopy} /> : null}
      {items.map((item, index) => {
        const disclosureKey = `${sectionKey}:${rendererKind}:${index}:${item.key}:item`;
        const expanded = expandedKeys.has(disclosureKey);
        const panelId = contextDisclosureId(disclosureKey, index);
        return (
          <article
            key={`${item.key}:${index}`}
            className={`context-inspector-disclosure${expanded ? " expanded" : ""}`}
          >
            <button
              type="button"
              data-disclosure-key={disclosureKey}
              aria-expanded={expanded}
              aria-controls={panelId}
              onClick={() => onToggle(disclosureKey)}
            >
              <DisclosureChevron isOpen={expanded} />
              <span className="context-inspector-disclosure-copy">
                <strong>{item.title}</strong>
                {!expanded ? <span>{item.summary}</span> : null}
                {!expanded && item.meta ? <small>{item.meta}</small> : null}
              </span>
            </button>
            <div id={panelId} hidden={!expanded}>
              {item.detail}
            </div>
          </article>
        );
      })}
      {footer ? <footer>{footer}</footer> : null}
    </div>
  );
}

function ToolDetails({
  tool,
  toolIndex,
  sectionKey,
  expandedKeys,
  onToggle,
}: {
  tool: Extract<
    NonNullable<
      ReturnType<typeof buildContextSectionPresentation>["structured"]
    >,
    { type: "tools" }
  >["tools"][number];
  toolIndex: number;
  sectionKey: string;
  expandedKeys: ReadonlySet<string>;
  onToggle: (key: string) => void;
}) {
  const t = initText();
  return (
    <div className="context-inspector-tool-details">
      <p className="context-inspector-description">{tool.description ?? t("unavailableValue")}</p>
      <NestedDisclosure
        title={t("inputSchema")}
        summary={toolSchemaStatus(tool.inputSchema)}
        disclosureKey={`${sectionKey}:tools:${toolIndex}:schema`}
        expandedKeys={expandedKeys}
        onToggle={onToggle}
      >
        {tool.inputSchema.status === "complete" ? (
          <JsonSchemaViewer schema={tool.inputSchema.schema} />
        ) : (
          <TypedEmpty copy={toolSchemaStatus(tool.inputSchema)} />
        )}
      </NestedDisclosure>
      <NestedDisclosure
        title={t("rawProviderJson")}
        summary={t("exactAudit")}
        disclosureKey={`${sectionKey}:tools:${toolIndex}:raw`}
        expandedKeys={expandedKeys}
        onToggle={onToggle}
      >
        <pre>{JSON.stringify(tool.auditJson, null, 2)}</pre>
      </NestedDisclosure>
    </div>
  );
}

type StructuredTool = Extract<
  NonNullable<ReturnType<typeof buildContextSectionPresentation>["structured"]>,
  { type: "tools" }
>["tools"][number];

function toolGroups(
  tools: StructuredTool[],
): Array<[string, Array<{ tool: StructuredTool; index: number }>]> {
  const groups = new Map<
    string,
    Array<{ tool: StructuredTool; index: number }>
  >();
  tools.forEach((tool, index) => {
    const namespace = tool.namespace?.trim() || "Unavailable namespace";
    const group = groups.get(namespace) ?? [];
    group.push({ tool, index });
    groups.set(namespace, group);
  });
  return [...groups.entries()].sort(([left], [right]) =>
    left.localeCompare(right),
  );
}

function canonicalToolName(tool: StructuredTool) {
  const namespace = tool.namespace?.trim();
  const name = tool.name?.trim();
  if (!name) return initText()("unavailableToolName");
  return namespace ? `${namespace}.${name}` : name;
}

function NestedDisclosure({
  title,
  summary,
  disclosureKey,
  expandedKeys,
  onToggle,
  children,
}: {
  title: string;
  summary: string;
  disclosureKey: string;
  expandedKeys: ReadonlySet<string>;
  onToggle: (key: string) => void;
  children: ReactNode;
}) {
  const expanded = expandedKeys.has(disclosureKey);
  const panelId = contextDisclosureId(disclosureKey, 0);
  return (
    <section className="context-inspector-nested-disclosure">
      <button
        type="button"
        aria-expanded={expanded}
        aria-controls={panelId}
        onClick={() => onToggle(disclosureKey)}
      >
        <DisclosureChevron isOpen={expanded} />
        <strong>{title}</strong>
        <span>{summary}</span>
      </button>
      <div id={panelId} hidden={!expanded}>
        {children}
      </div>
    </section>
  );
}

function SemanticGroup({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  return (
    <section className="context-inspector-semantic-group">
      <h4>{title}</h4>
      {children}
    </section>
  );
}

function TypedEmpty({ copy }: { copy: string }) {
  return <div className="context-inspector-typed-empty">{copy}</div>;
}

function ContextFactList({ facts }: { facts: Array<[string, ReactNode, boolean?]> }) {
  return (
    <dl className="context-inspector-facts">
      {facts.map(([label, value, hideLabel], index) => (
        <React.Fragment key={index}>
          <dt className={hideLabel ? "sr-only" : undefined}>{label}</dt>
          <dd>
            {Array.isArray(value)
              ? value.length > 0
                ? value.map((entry, entryIndex) => (
                    <span key={`${entry}:${entryIndex}`}>{entry}</span>
                  ))
                : initText()("none")
              : value}
          </dd>
        </React.Fragment>
      ))}
    </dl>
  );
}

function contextSectionStateKey(
  section: InjectedContextItem["sections"][number],
  index: number,
  rendererKind: string,
): string {
  return `${index}:${section.id ?? "section"}:${rendererKind}`;
}

function contextDisclosureId(key: string, index: number): string {
  return `context-disclosure-${key.replaceAll(/[^a-zA-Z0-9_-]/g, "-")}-${index}`;
}

function statusBadge(value: boolean): ReactNode {
  return (
    <span className={`context-status-badge ${value ? "enabled" : "disabled"}`}>
      {value ? initText()("enabled") : initText()("disabled")}
    </span>
  );
}

function toolSchemaStatus(
  schema: Extract<
    NonNullable<
      ReturnType<typeof buildContextSectionPresentation>["structured"]
    >,
    { type: "tools" }
  >["tools"][number]["inputSchema"],
): string {
  const t = initText();
  switch (schema.status) {
    case "complete":
      return t("schemaComplete", { bytes: schema.captured_bytes });
    case "omittedDueToSize":
      return t("schemaOmitted", { bytes: schema.captured_bytes, max: schema.max_bytes });
    case "unavailable":
      return t("schemaUnavailable");
    default:
      return assertNever(schema, "structured context variant");
  }
}

function yesNo(value: boolean): string {
  return value ? initText()("yes") : initText()("no");
}

/**
 * Blank-thread Init Context state shown in the conversation area. It reuses the
 * same inspector (tabs, structured facts, exact text) as the right-panel route
 * without sharing that route's DOM ids or scroll memory.
 */
export function InitContextEmptyState({
  item,
  requested = false,
  loading = false,
  onRetry,
}: {
  item: InjectedContextItem | null;
  requested?: boolean;
  loading?: boolean;
  onRetry?: () => void;
}) {
  const { t } = useI18n("initContext");
  const [selectedSectionIndex, setSelectedSectionIndex] = useState<number | null>(0);
  useEffect(() => {
    setSelectedSectionIndex(item ? 0 : null);
  }, [item?.id]);
  // Keep disclosure ids distinct from the right-panel route when both render
  // the same effective item. The id is internal to inspector state keys.
  const blankInspectorItem = useMemo(
    () =>
      item
        ? { ...item, id: `${item.id}:blank`, sections: withVisibleInitContextSections(item).sections }
        : null,
    [item],
  );
  return (
    <section
      className="conversation-empty conversation-init-context"
      aria-label={t("title")}
      aria-busy={loading}
    >
      <header className="conversation-init-context-header">
        <h2>{t("title")}</h2>
      </header>
      {loading ? (
        <section className="context-inspector-empty" role="status">
          <strong>{t("loading")}</strong>
        </section>
      ) : blankInspectorItem ? (
        <ContextInspector
          item={blankInspectorItem}
          selectedSectionIndex={selectedSectionIndex}
          showHeader={false}
          onSelectSection={setSelectedSectionIndex}
        />
      ) : requested ? (
        <section className="context-inspector-unavailable" role="alert">
          <strong>{t("unavailable")}</strong>
          <button type="button" onClick={onRetry}>
            {t("retryThread")}
          </button>
        </section>
      ) : (
        <section className="context-inspector-empty">
          <strong>{t("noCurrent")}</strong>
        </section>
      )}
    </section>
  );
}
