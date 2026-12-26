import type { InputHTMLAttributes, ReactNode } from "react";

export type RadioProps = Omit<
  InputHTMLAttributes<HTMLInputElement>,
  "type"
> & {
  label?: ReactNode;
};

export function Radio({
  label,
  className,
  children,
  ...props
}: RadioProps) {
  const classes = ["ui-check", className].filter(Boolean).join(" ");

  return (
    <label className={classes}>
      <input {...props} type="radio" />
      <span className="ui-check__radio" aria-hidden="true" />
      {label ?? children}
    </label>
  );
}
