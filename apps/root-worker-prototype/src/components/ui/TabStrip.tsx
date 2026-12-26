import { IconButton } from "./IconButton";
import { TabList, type TabItem } from "./Tabs";

export type TabStripProps = {
  tabs: readonly TabItem[];
  activeId: string;
  onSelect: (id: string) => void;
  onClose?: (id: string) => void;
  onAdd?: () => void;
  addLabel?: string;
  addActive?: boolean;
  ariaLabel?: string;
  className?: string;
  idPrefix?: string;
};

export function TabStrip({
  tabs,
  activeId,
  onSelect,
  onClose,
  onAdd,
  addLabel = "添加标签页",
  addActive = false,
  ariaLabel,
  className,
  idPrefix,
}: TabStripProps) {
  const classes = ["ui-tabstrip", className].filter(Boolean).join(" ");

  return (
    <div className={classes}>
      <div className="ui-tabstrip__list">
        <TabList
          tabs={tabs}
          activeId={activeId}
          onSelect={onSelect}
          onClose={onClose}
          ariaLabel={ariaLabel}
          idPrefix={idPrefix}
        />
        {onAdd ? (
          <IconButton
            label={addLabel}
            active={addActive}
            className="ui-tabstrip__add"
            onClick={onAdd}
          >
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M12 5v14M5 12h14" />
            </svg>
          </IconButton>
        ) : null}
      </div>
    </div>
  );
}
