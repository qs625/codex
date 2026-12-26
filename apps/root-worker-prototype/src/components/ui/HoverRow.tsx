import type {
  CSSProperties,
  HTMLAttributes,
  KeyboardEvent,
  ReactNode,
} from "react";

export type HoverRowProps = Omit<HTMLAttributes<HTMLDivElement>, "onClick"> & {
  current?: boolean;
  selected?: boolean;
  disabled?: boolean;
  depth?: number;
  leading?: ReactNode;
  name?: ReactNode;
  actions?: ReactNode;
  onClick?: () => void;
};

export function HoverRow({
  current = false,
  selected,
  disabled = false,
  depth,
  leading,
  name,
  actions,
  onClick,
  className,
  children,
  style,
  role = "button",
  onKeyDown,
  ...props
}: HoverRowProps) {
  const classes = ["ui-row", className].filter(Boolean).join(" ");
  const rowStyle = {
    ...style,
    ...(depth !== undefined ? { "--ui-row-depth": depth } : {}),
  } as CSSProperties;

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    onKeyDown?.(event);
    if (event.defaultPrevented) return;
    if (event.target !== event.currentTarget) return;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      if (!disabled) onClick?.();
    }
  };

  return (
    <div
      {...props}
      role={role}
      className={classes}
      style={rowStyle}
      data-depth={depth !== undefined ? depth : undefined}
      aria-current={current ? "true" : undefined}
      aria-selected={selected !== undefined ? selected : undefined}
      aria-disabled={disabled ? true : undefined}
      tabIndex={disabled ? -1 : (props.tabIndex ?? 0)}
      onClick={() => {
        if (!disabled) onClick?.();
      }}
      onKeyDown={handleKeyDown}
    >
      {leading}
      <span className="ui-row__name">{name ?? children}</span>
      {actions ? (
        <span
          className="ui-row__actions"
          onClick={(event) => event.stopPropagation()}
          onKeyDown={(event) => event.stopPropagation()}
        >
          {actions}
        </span>
      ) : null}
    </div>
  );
}
