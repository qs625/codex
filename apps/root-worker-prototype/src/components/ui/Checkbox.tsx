import type { InputHTMLAttributes, ReactNode } from "react";

export type CheckboxProps = Omit<
  InputHTMLAttributes<HTMLInputElement>,
  "type"
> & {
  label?: ReactNode;
};

export function Checkbox({
  label,
  className,
  children,
  ...props
}: CheckboxProps) {
  const classes = ["ui-check", className].filter(Boolean).join(" ");

  return (
    <label className={classes}>
      <input {...props} type="checkbox" />
      <span className="ui-check__box" aria-hidden="true">
        ✓
      </span>
      {label ?? children}
    </label>
  );
}
