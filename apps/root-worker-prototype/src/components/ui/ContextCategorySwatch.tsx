export type ContextCategorySwatchSize = "sm" | "md";

export type ContextCategorySwatchProps = {
  color: string;
  size?: ContextCategorySwatchSize;
  className?: string;
};

export function ContextCategorySwatch({
  color,
  size = "md",
  className,
}: ContextCategorySwatchProps) {
  const classes = [
    "ui-context-swatch",
    size === "sm" ? "ui-context-swatch--sm" : "",
    className,
  ]
    .filter(Boolean)
    .join(" ");
  return (
    <span
      className={classes}
      style={{ background: color }}
      aria-hidden="true"
    />
  );
}
