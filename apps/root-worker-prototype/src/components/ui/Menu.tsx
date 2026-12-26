import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";

export type MenuItem = {
  id: string;
  label: ReactNode;
  icon?: ReactNode;
  shortcut?: string;
  danger?: boolean;
  disabled?: boolean;
  separatorBefore?: boolean;
  onSelect?: () => void;
};

export type MenuProps = {
  items: readonly MenuItem[];
  onSelect?: (id: string) => void;
  onClose?: () => void;
  ariaLabel?: string;
  className?: string;
  restoreFocusRef?: React.RefObject<HTMLElement | null>;
};

function firstEnabled(items: readonly MenuItem[]): number {
  return items.findIndex((item) => !item.disabled);
}

function lastEnabled(items: readonly MenuItem[]): number {
  for (let index = items.length - 1; index >= 0; index -= 1) {
    if (!items[index]?.disabled) return index;
  }
  return -1;
}

function nextEnabled(
  items: readonly MenuItem[],
  start: number,
  direction: 1 | -1,
): number {
  if (items.length === 0) return -1;
  for (let step = 1; step <= items.length; step += 1) {
    const index = (start + direction * step + items.length) % items.length;
    if (!items[index]?.disabled) return index;
  }
  return start;
}

export function Menu({
  items,
  onSelect,
  onClose,
  ariaLabel,
  className,
  restoreFocusRef,
}: MenuProps) {
  const menuRef = useRef<HTMLUListElement | null>(null);
  const itemRefs = useRef<Array<HTMLLIElement | null>>([]);
  const previousFocusRef = useRef<HTMLElement | null>(null);
  const typeaheadRef = useRef({ query: "", at: 0 });
  const [activeIndex, setActiveIndex] = useState(() => firstEnabled(items));

  const restoreFocus = () => {
    const target =
      restoreFocusRef?.current ??
      (previousFocusRef.current?.isConnected ? previousFocusRef.current : null);
    target?.focus();
  };

  useEffect(() => {
    previousFocusRef.current =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    const initial = firstEnabled(items);
    setActiveIndex(initial);
    if (initial >= 0) {
      queueMicrotask(() => itemRefs.current[initial]?.focus());
    } else {
      menuRef.current?.focus();
    }
  }, []);

  useEffect(() => {
    if (activeIndex >= 0) itemRefs.current[activeIndex]?.focus();
  }, [activeIndex]);

  const activate = (item: MenuItem) => {
    if (item.disabled) return;
    item.onSelect?.();
    onSelect?.(item.id);
    onClose?.();
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLUListElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      onClose?.();
      restoreFocus();
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setActiveIndex((current) => nextEnabled(items, current, 1));
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      setActiveIndex((current) => nextEnabled(items, current, -1));
      return;
    }
    if (event.key === "Home") {
      event.preventDefault();
      setActiveIndex(firstEnabled(items));
      return;
    }
    if (event.key === "End") {
      event.preventDefault();
      setActiveIndex(lastEnabled(items));
      return;
    }
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      const item = items[activeIndex];
      if (item) activate(item);
      return;
    }
    if (event.key.length === 1 && !event.metaKey && !event.ctrlKey && !event.altKey) {
      const now = Date.now();
      const previous = typeaheadRef.current;
      const query =
        now - previous.at < 600
          ? previous.query + event.key.toLowerCase()
          : event.key.toLowerCase();
      typeaheadRef.current = { query, at: now };
      for (let step = 1; step <= items.length; step += 1) {
        const index =
          (Math.max(activeIndex, -1) + step + items.length) % items.length;
        const item = items[index];
        if (
          item &&
          !item.disabled &&
          typeof item.label === "string" &&
          item.label.toLowerCase().startsWith(query)
        ) {
          event.preventDefault();
          setActiveIndex(index);
          break;
        }
      }
    }
  };

  const classes = ["ui-menu", className].filter(Boolean).join(" ");

  return (
    <ul
      ref={menuRef}
      className={classes}
      role="menu"
      aria-label={ariaLabel}
      tabIndex={-1}
      onKeyDown={handleKeyDown}
    >
      {items.map((item, index) => (
        <MenuRow
          key={item.id}
          item={item}
          index={index}
          active={index === activeIndex}
          itemRef={(node) => {
            itemRefs.current[index] = node;
          }}
          onMouseEnter={() => {
            if (!item.disabled) setActiveIndex(index);
          }}
          onClick={() => activate(item)}
        />
      ))}
    </ul>
  );
}

function MenuRow({
  item,
  active,
  itemRef,
  onMouseEnter,
  onClick,
}: {
  item: MenuItem;
  index: number;
  active: boolean;
  itemRef: (node: HTMLLIElement | null) => void;
  onMouseEnter: () => void;
  onClick: () => void;
}) {
  return (
    <>
      {item.separatorBefore ? (
        <li className="ui-menu__sep" role="separator" />
      ) : null}
      <li
        ref={itemRef}
        className={`ui-menu__item${item.danger ? " ui-menu__item--danger" : ""}`}
        role="menuitem"
        aria-disabled={item.disabled ? true : undefined}
        data-active={active ? "true" : undefined}
        tabIndex={-1}
        onMouseEnter={onMouseEnter}
        onClick={onClick}
      >
        {item.icon}
        <span>{item.label}</span>
        {item.shortcut ? (
          <span className="ui-menu__shortcut">{item.shortcut}</span>
        ) : null}
      </li>
    </>
  );
}
