import type { ConfigNavGroup, ConfigNavItem, ConfigNavLabelKey } from "../lib/configWorkspace";

type Props = {
  groups: readonly ConfigNavGroup[];
  active: ConfigNavItem;
  labels: (key: ConfigNavLabelKey) => string;
  ariaLabel: string;
  narrow: boolean;
  busy: boolean;
  conflict: boolean;
  onNavigate: (item: ConfigNavItem) => void;
};

/// Next tab for a roving-tabindex arrow key, cycling inside exactly the items
/// the caller rendered. The selected item object is re-created on every render,
/// so the current item is matched by its stable id; an unknown id (for example
/// a stored preference that no longer matches a visible tab) starts from the
/// first visible tab.
export function nextVisibleItem(items: readonly ConfigNavItem[], current: ConfigNavItem, direction: 1 | -1): ConfigNavItem {
  const index = items.findIndex((item) => item.id === current.id);
  return items[(Math.max(0, index) + direction + items.length) % items.length]!;
}

/// Left-hand grouped navigation of the configuration workspace: four
/// `role="group"` blocks with a non-focusable heading, ten `role="tab"` items
/// and roving tabindex across the whole list. Items that stay on the local
/// layer while a thread is pinned carry the "Local" tag.
export function ConfigWorkspaceSectionTabs({
  groups, active, labels, ariaLabel, narrow, busy, conflict, onNavigate,
}: Props) {
  const items = groups.flatMap((group) => group.items);
  return <div role="tablist" aria-label={ariaLabel} aria-orientation={narrow ? "horizontal" : "vertical"} onKeyDown={(event) => {
    if (!(narrow ? ["ArrowLeft", "ArrowRight"] : ["ArrowDown", "ArrowUp"]).includes(event.key)) return;
    event.preventDefault();
    const direction = ["ArrowDown", "ArrowRight"].includes(event.key) ? 1 : -1;
    const next = nextVisibleItem(items, active, direction);
    (event.currentTarget.querySelector(`[data-tab-id="${next.id}"]`) as HTMLButtonElement | null)?.focus();
    onNavigate(next);
  }}>
    {groups.map((group) => <div key={group.id} role="group" className="ngroup" aria-labelledby={`config-nav-group-${group.id}`}>
      <div className="config-nav-group-label" id={`config-nav-group-${group.id}`}>{labels(group.labelKey)}</div>
      {group.items.map((item) => {
        const selected = item.id === active.id;
        return <div key={item.id} className="config-nav-item">
          <button id={item.id} data-tab-id={item.id} data-section={item.section} data-subpage={item.subpage ?? undefined}
            aria-controls="config-section-panel" type="button" role="tab" className="ui-tab"
            aria-selected={selected} tabIndex={selected ? 0 : -1}
            disabled={item.section !== "account" && (busy || conflict)}
            onClick={() => onNavigate(item)}>{labels(item.labelKey)}</button>
          {item.localOnly && <span className="config-nav-tag" aria-label={labels("localTagLabel")}>{labels("localTag")}</span>}
        </div>;
      })}
    </div>)}
  </div>;
}
