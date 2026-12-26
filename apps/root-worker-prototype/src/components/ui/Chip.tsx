import type { ReactNode } from "react";

export type ChipProps = {
  children: ReactNode;
  className?: string;
  onClick?: () => void;
  disabled?: boolean;
  title?: string;
  ariaLabel?: string;
};

export function Chip({
  children,
  className,
  onClick,
  disabled = false,
  title,
  ariaLabel,
}: ChipProps) {
  if (onClick) {
    const classes = ["ui-chip", "ui-chip--button", className]
      .filter(Boolean)
      .join(" ");
    return (
      <button
        type="button"
        className={classes}
        onClick={onClick}
        disabled={disabled}
        title={title}
        aria-label={ariaLabel}
      >
        {children}
      </button>
    );
  }
  const classes = ["ui-chip", className].filter(Boolean).join(" ");
  return (
    <span className={classes} title={title}>
      {children}
    </span>
  );
}
