import type { ConfigWorkspaceSection } from "../lib/configWorkspace";

type Props = {
  sections: readonly ConfigWorkspaceSection[];
  section: ConfigWorkspaceSection;
  labels: Record<ConfigWorkspaceSection, string>;
  ariaLabel: string;
  narrow: boolean;
  busy: boolean;
  conflict: boolean;
  onNavigate: (section: ConfigWorkspaceSection) => void;
};

/// Next tab for a roving-tabindex arrow key, cycling inside exactly the
/// sections the caller rendered. A current section that is not in the list
/// (for example a stored User-layer preference while a thread is pinned)
/// starts from the first visible tab.
export function nextVisibleSection(
  sections: readonly ConfigWorkspaceSection[],
  current: ConfigWorkspaceSection,
  direction: 1 | -1,
): ConfigWorkspaceSection {
  const index = Math.max(0, sections.indexOf(current));
  return sections[(index + direction + sections.length) % sections.length]!;
}

/// Left-hand section tabs of the configuration workspace. The caller passes the
/// sections visible for the current scope, so a thread's own config never
/// renders local-only tabs (Account, Application, and Providers unless the
/// thread is a cloud thread whose User layer is editable). Arrow keys cycle
/// within exactly that visible list.
export function ConfigWorkspaceSectionTabs({
  sections, section, labels, ariaLabel, narrow, busy, conflict, onNavigate,
}: Props) {
  return <div role="tablist" aria-label={ariaLabel} aria-orientation={narrow ? "horizontal" : "vertical"} onKeyDown={(event) => {
    if (!(narrow ? ["ArrowLeft", "ArrowRight"] : ["ArrowDown", "ArrowUp"]).includes(event.key)) return;
    event.preventDefault();
    const direction = ["ArrowDown", "ArrowRight"].includes(event.key) ? 1 : -1;
    const next = nextVisibleSection(sections, section, direction);
    (event.currentTarget.querySelector(`[data-section="${next}"]`) as HTMLButtonElement | null)?.focus();
    onNavigate(next);
  }}>
    {sections.map((item) => <button key={item} id={`config-section-${item}`} aria-controls="config-section-panel" data-section={item} type="button" role="tab" className={`ui-tab${section === item ? " ui-tab--selected" : ""}`} aria-selected={section === item} tabIndex={section === item ? 0 : -1} disabled={item !== "account" && (busy || conflict)} onClick={() => onNavigate(item)}>{labels[item]}</button>)}
  </div>;
}
