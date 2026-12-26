import {
  forwardRef,
  useEffect,
  useId,
  useRef,
  useState,
  type ButtonHTMLAttributes,
  type KeyboardEvent,
} from "react";

export type SelectOption<T extends string = string> = {
  value: T;
  label: string;
  disabled?: boolean;
};

type SelectControlAttributes = Omit<
  ButtonHTMLAttributes<HTMLButtonElement>,
  | "children"
  | "className"
  | "disabled"
  | "id"
  | "onChange"
  | "onClick"
  | "onKeyDown"
  | "ref"
  | "type"
  | "value"
>;

export type SelectProps<T extends string = string> = SelectControlAttributes & {
  options: readonly SelectOption<T>[];
  value: T | null | undefined;
  onChange: (value: T) => void;
  id?: string;
  ariaLabel?: string;
  placeholder?: string;
  disabled?: boolean;
  className?: string;
};

function nextEnabledOption<T extends string>(
  options: readonly SelectOption<T>[],
  start: number,
  direction: 1 | -1,
): number {
  if (options.length === 0) return -1;
  for (let step = 1; step <= options.length; step += 1) {
    const index =
      (start + direction * step + options.length) % options.length;
    if (!options[index]?.disabled) return index;
  }
  return start >= 0 && !options[start]?.disabled ? start : -1;
}

function firstEnabledOption<T extends string>(
  options: readonly SelectOption<T>[],
): number {
  return options.findIndex((option) => !option.disabled);
}

function lastEnabledOption<T extends string>(
  options: readonly SelectOption<T>[],
): number {
  for (let index = options.length - 1; index >= 0; index -= 1) {
    if (!options[index]?.disabled) return index;
  }
  return -1;
}

function SelectComponent<T extends string = string>(
  {
    options,
    value,
    onChange,
    id,
    ariaLabel,
    placeholder,
    disabled = false,
    className,
    ...triggerProps
  }: SelectProps<T>,
  ref: React.ForwardedRef<HTMLButtonElement>,
) {
  const generatedId = useId();
  const triggerId = id ?? `ui-select-${generatedId}`;
  const listboxId = `${triggerId}-listbox`;
  const rootRef = useRef<HTMLDivElement | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const menuRef = useRef<HTMLUListElement | null>(null);
  const typeaheadRef = useRef({ query: "", at: 0 });
  const [open, setOpen] = useState(false);
  const [activeIndex, setActiveIndex] = useState(-1);
  const [flipUp, setFlipUp] = useState(false);
  const [alignRight, setAlignRight] = useState(false);

  const selectedIndex = options.findIndex((option) => option.value === value);
  const selected = selectedIndex >= 0 ? options[selectedIndex] : undefined;

  const setTriggerRef = (node: HTMLButtonElement | null) => {
    triggerRef.current = node;
    if (typeof ref === "function") ref(node);
    else if (ref) ref.current = node;
  };

  const close = (restoreFocus: boolean) => {
    setOpen(false);
    setActiveIndex(-1);
    if (restoreFocus) {
      triggerRef.current?.focus();
    }
  };

  const openMenu = (preferredIndex?: number) => {
    if (disabled) return;
    const initial =
      preferredIndex !== undefined && !options[preferredIndex]?.disabled
        ? preferredIndex
        : selectedIndex >= 0 && !options[selectedIndex]?.disabled
          ? selectedIndex
          : firstEnabledOption(options);
    setActiveIndex(initial);
    setOpen(true);
  };

  const selectAt = (index: number) => {
    const option = options[index];
    if (!option || option.disabled) return;
    onChange(option.value);
    close(true);
  };

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: PointerEvent) => {
      if (
        rootRef.current &&
        event.target instanceof Node &&
        !rootRef.current.contains(event.target)
      ) {
        close(false);
      }
    };
    document.addEventListener("pointerdown", handlePointerDown);
    return () => document.removeEventListener("pointerdown", handlePointerDown);
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const trigger = triggerRef.current;
    const menu = menuRef.current;
    if (!trigger || !menu) return;
    const triggerRect = trigger.getBoundingClientRect();
    const menuRect = menu.getBoundingClientRect();
    const spaceBelow = window.innerHeight - triggerRect.bottom;
    const spaceAbove = triggerRect.top;
    setFlipUp(spaceBelow < menuRect.height + 12 && spaceAbove > spaceBelow);
    setAlignRight(
      triggerRect.left + menuRect.width > window.innerWidth - 8 &&
        triggerRect.right > menuRect.width,
    );
  }, [open, options.length]);

  useEffect(() => {
    if (!open) return;
    const active = menuRef.current?.querySelector<HTMLElement>(
      '[data-active="true"]',
    );
    active?.scrollIntoView({ block: "nearest" });
  }, [open, activeIndex]);

  const typeahead = (key: string) => {
    const now = Date.now();
    const previous = typeaheadRef.current;
    const query =
      now - previous.at < 600 ? previous.query + key.toLowerCase() : key.toLowerCase();
    typeaheadRef.current = { query, at: now };
    if (!query) return false;
    for (let step = 1; step <= options.length; step += 1) {
      const index =
        (Math.max(activeIndex, -1) + step + options.length) % options.length;
      const option = options[index];
      if (
        option &&
        !option.disabled &&
        option.label.toLowerCase().startsWith(query)
      ) {
        setActiveIndex(index);
        return true;
      }
    }
    return false;
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (disabled) return;
    if (!open) {
      if (
        event.key === "Enter" ||
        event.key === " " ||
        event.key === "ArrowDown"
      ) {
        event.preventDefault();
        openMenu(
          event.key === "ArrowDown"
            ? selectedIndex >= 0
              ? selectedIndex
              : firstEnabledOption(options)
            : undefined,
        );
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        openMenu(lastEnabledOption(options));
      }
      return;
    }

    if (event.key === "Escape") {
      event.preventDefault();
      close(true);
      return;
    }
    if (event.key === "Tab") {
      close(false);
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setActiveIndex((current) =>
        nextEnabledOption(options, current, 1),
      );
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      setActiveIndex((current) =>
        nextEnabledOption(options, current, -1),
      );
      return;
    }
    if (event.key === "Home") {
      event.preventDefault();
      setActiveIndex(firstEnabledOption(options));
      return;
    }
    if (event.key === "End") {
      event.preventDefault();
      setActiveIndex(lastEnabledOption(options));
      return;
    }
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      selectAt(activeIndex);
      return;
    }
    if (event.key.length === 1 && !event.metaKey && !event.ctrlKey && !event.altKey) {
      if (typeahead(event.key)) event.preventDefault();
    }
  };

  const classes = ["ui-select", className].filter(Boolean).join(" ");
  const menuClasses = [
    "ui-select__menu",
    flipUp ? "ui-select__menu--up" : "",
    alignRight ? "ui-select__menu--right" : "",
  ]
    .filter(Boolean)
    .join(" ");
  const activeId =
    open && activeIndex >= 0 ? `${triggerId}-option-${activeIndex}` : undefined;

  return (
    <div ref={rootRef} className={classes}>
      <button
        {...triggerProps}
        ref={setTriggerRef}
        id={triggerId}
        type="button"
        className="ui-select__trigger"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listboxId : undefined}
        aria-activedescendant={activeId}
        aria-label={ariaLabel}
        disabled={disabled}
        data-value={selected?.value ?? value ?? ""}
        onClick={() => (open ? close(false) : openMenu())}
        onKeyDown={handleKeyDown}
      >
        <span className="ui-select__value">
          {selected ? selected.label : (placeholder ?? "")}
        </span>
        <span className="ui-select__chev" aria-hidden="true">
          <svg viewBox="0 0 24 24">
            <path d="m7 10 5 5 5-5" />
          </svg>
        </span>
      </button>
      {open ? (
        <ul
          ref={menuRef}
          id={listboxId}
          className={menuClasses}
          role="listbox"
          aria-label={ariaLabel}
        >
          {options.map((option, index) => {
            const isSelected = option.value === value;
            return (
              <li
                key={option.value}
                id={`${triggerId}-option-${index}`}
                role="option"
                aria-selected={isSelected}
                aria-disabled={option.disabled ? true : undefined}
                data-value={option.value}
                data-active={index === activeIndex ? "true" : undefined}
                className="ui-select__option"
                onMouseEnter={() => {
                  if (!option.disabled) setActiveIndex(index);
                }}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => selectAt(index)}
              >
                <span>{option.label}</span>
                {isSelected ? (
                  <span className="ui-select__check" aria-hidden="true">
                    ✓
                  </span>
                ) : null}
              </li>
            );
          })}
        </ul>
      ) : null}
    </div>
  );
}

export const Select = forwardRef(SelectComponent) as <
  T extends string = string,
>(
  props: SelectProps<T> & { ref?: React.ForwardedRef<HTMLButtonElement> },
) => React.ReactElement;
