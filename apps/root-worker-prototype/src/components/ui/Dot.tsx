export type DotVariant = "run" | "warn" | "danger" | "accent" | "idle";

export type DotProps = {
  variant?: DotVariant;
  decorative?: boolean;
  label?: string;
  className?: string;
};

export function Dot({
  variant = "idle",
  decorative = true,
  label,
  className,
}: DotProps) {
  const classes = ["ui-dot", `ui-dot--${variant}`, className]
    .filter(Boolean)
    .join(" ");
  return (
    <span
      className={classes}
      aria-hidden={decorative ? true : undefined}
      role={decorative ? undefined : "img"}
      aria-label={decorative ? undefined : label}
    />
  );
}
