import {
  forwardRef,
  useRef,
  type HTMLAttributes,
  type KeyboardEvent,
  type ReactNode,
} from "react";

export type TabStatus = "run" | "warn" | "danger" | "accent" | "idle";

export type TabItem = {
  id: string;
  label: ReactNode;
  title?: string;
  status?: TabStatus;
  disabled?: boolean;
  closable?: boolean;
  closeLabel?: string;
  controls?: string;
  domId?: string;
};

export type TabListProps = {
  tabs: readonly TabItem[];
  activeId: string;
  onSelect: (id: string) => void;
  onClose?: (id: string) => void;
  orientation?: "horizontal" | "vertical";
  ariaLabel?: string;
  className?: string;
  idPrefix?: string;
  listProps?: HTMLAttributes<HTMLDivElement>;
};

function nextEnabledTab(
  tabs: readonly TabItem[],
  currentIndex: number,
  direction: 1 | -1,
): number {
  if (tabs.length === 0) return -1;
  for (let step = 1; step <= tabs.length; step += 1) {
    const index = (currentIndex + direction * step + tabs.length) % tabs.length;
    if (!tabs[index]?.disabled) return index;
  }
  return currentIndex;
}

export const TabList = forwardRef<HTMLDivElement, TabListProps>(function TabList(
  {
    tabs,
    activeId,
    onSelect,
    onClose,
    orientation = "horizontal",
    ariaLabel,
    className,
    idPrefix,
    listProps,
  },
  forwardedRef,
) {
  const listRef = useRef<HTMLDivElement | null>(null);
  const setListRef = (node: HTMLDivElement | null) => {
    listRef.current = node;
    if (typeof forwardedRef === "function") forwardedRef(node);
    else if (forwardedRef) forwardedRef.current = node;
  };
  const activeIndex = Math.max(
    0,
    tabs.findIndex((tab) => tab.id === activeId),
  );
  const classes = ["ui-tabs", orientation === "vertical" ? "ui-tabs--vertical" : "", className]
    .filter(Boolean)
    .join(" ");

  const focusTab = (index: number) => {
    const tab = tabs[index];
    if (!tab) return;
    const nodes = listRef.current?.querySelectorAll<HTMLElement>('[role="tab"]');
    nodes?.[index]?.focus();
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const previousKey = orientation === "vertical" ? "ArrowUp" : "ArrowLeft";
    const nextKey = orientation === "vertical" ? "ArrowDown" : "ArrowRight";
    if (event.key !== previousKey && event.key !== nextKey) return;
    const direction = event.key === nextKey ? 1 : -1;
    const nextIndex = nextEnabledTab(tabs, activeIndex, direction);
    const next = tabs[nextIndex];
    if (!next || next.disabled) return;
    event.preventDefault();
    onSelect(next.id);
    focusTab(nextIndex);
  };

  return (
    <div
      ref={setListRef}
      {...listProps}
      className={classes}
      role="tablist"
      aria-label={ariaLabel}
      aria-orientation={orientation}
      onKeyDown={handleKeyDown}
    >
      {tabs.map((tab, index) => {
        const selected = tab.id === activeId;
        const tabId =
          tab.domId ?? (idPrefix ? `${idPrefix}-tab-${tab.id}` : undefined);
        return (
          <div
            key={tab.id}
            id={tabId}
            className={`ui-tab${selected ? " ui-tab--selected" : ""}`}
            role="tab"
            aria-selected={selected}
            aria-controls={tab.controls}
            aria-disabled={tab.disabled ? true : undefined}
            tabIndex={tab.disabled ? -1 : selected ? 0 : -1}
            title={tab.title}
            data-tab-id={tab.id}
            onClick={() => {
              if (!tab.disabled) onSelect(tab.id);
            }}
            onKeyDown={(event) => {
              if (event.target !== event.currentTarget) return;
              if (event.key === "Enter" || event.key === " ") {
                event.preventDefault();
                if (!tab.disabled) onSelect(tab.id);
              }
            }}
          >
            {tab.status ? (
              <span
                className={`ui-tab__dot ui-tab__dot--${tab.status}`}
                aria-hidden="true"
              />
            ) : null}
            <span className="ui-tab__label">{tab.label}</span>
            {tab.closable && onClose ? (
              <button
                type="button"
                className="ui-tab__close"
                aria-label={
                  tab.closeLabel ??
                  (typeof tab.label === "string"
                    ? `关闭 ${tab.label}`
                    : "关闭标签页")
                }
                tabIndex={0}
                onClick={(event) => {
                  event.stopPropagation();
                  onClose(tab.id);
                }}
                onKeyDown={(event) => {
                  if (event.key === "Enter" || event.key === " ") {
                    event.preventDefault();
                    event.stopPropagation();
                    onClose(tab.id);
                  }
                }}
              >
                ×
              </button>
            ) : null}
          </div>
        );
      })}
    </div>
  );
});

export type TabsProps = TabListProps;

export const Tabs = forwardRef<HTMLDivElement, TabsProps>(function Tabs(
  props,
  ref,
) {
  return <TabList ref={ref} {...props} />;
});
