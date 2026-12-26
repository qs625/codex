import type { ReactNode } from "react";

export type BadgeVariant = "default" | "accent" | "ok" | "warn" | "danger";

export type BadgeProps = {
  variant?: BadgeVariant;
  className?: string;
  children: ReactNode;
};

export function Badge({
  variant = "default",
  className,
  children,
}: BadgeProps) {
  const classes = [
    "ui-badge",
    variant === "default" ? "" : `ui-badge--${variant}`,
    className,
  ]
    .filter(Boolean)
    .join(" ");
  return <span className={classes}>{children}</span>;
}
