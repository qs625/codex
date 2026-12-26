import type { KeyboardEvent, ReactNode } from "react";

export type SegmentedOption<T extends string = string> = {
  value: T;
  label: ReactNode;
  count?: ReactNode;
  disabled?: boolean;
  controls?: string;
  /** Optional DOM id for the tab button (pairs with a tabpanel's aria-labelledby). */
  id?: string;
};

export type SegmentedProps<T extends string = string> = {
  options: readonly SegmentedOption<T>[];
  value: T;
  onChange: (value: T) => void;
  ariaLabel?: string;
  className?: string;
};

export function nextEnabledIndex<T extends string>(
  options: readonly SegmentedOption<T>[],
  currentIndex: number,
  direction: 1 | -1,
): number {
  if (options.length === 0) return -1;
  for (let step = 1; step <= options.length; step += 1) {
    const index =
      (currentIndex + direction * step + options.length) % options.length;
    if (!options[index]?.disabled) return index;
  }
  return currentIndex;
}

export function Segmented<T extends string = string>({
  options,
  value,
  onChange,
  ariaLabel,
  className,
}: SegmentedProps<T>) {
  const selectedIndex = Math.max(
    0,
    options.findIndex((option) => option.value === value),
  );
  const classes = ["ui-segmented", className].filter(Boolean).join(" ");

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    const direction = event.key === "ArrowRight" ? 1 : -1;
    const nextIndex = nextEnabledIndex(options, selectedIndex, direction);
    const next = options[nextIndex];
    if (!next || next.disabled) return;
    event.preventDefault();
    onChange(next.value);
    const buttons = event.currentTarget.querySelectorAll<HTMLButtonElement>(
      '[role="tab"]',
    );
    buttons[nextIndex]?.focus();
  };

  return (
    <div
      className={classes}
      role="tablist"
      aria-label={ariaLabel}
      onKeyDown={handleKeyDown}
    >
      {options.map((option) => {
        const selected = option.value === value;
        return (
          <button
            key={option.value}
            id={option.id}
            type="button"
            role="tab"
            aria-selected={selected}
            aria-controls={option.controls}
            tabIndex={option.disabled ? -1 : selected ? 0 : -1}
            disabled={option.disabled}
            className="ui-segmented__item"
            onClick={() => onChange(option.value)}
          >
            {option.label}
            {option.count !== undefined && (
              <span className="ui-segmented__count">{option.count}</span>
            )}
          </button>
        );
      })}
    </div>
  );
}
