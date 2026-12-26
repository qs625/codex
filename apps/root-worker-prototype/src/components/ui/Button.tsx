import { forwardRef, type ButtonHTMLAttributes, type ReactNode } from "react";

export type ButtonVariant = "primary" | "secondary" | "ghost" | "danger";

export type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  variant?: ButtonVariant;
  size?: "md" | "sm";
  leadingIcon?: ReactNode;
  trailingIcon?: ReactNode;
};

export const Button = forwardRef<HTMLButtonElement, ButtonProps>(
  function Button(
    {
      variant = "secondary",
      size = "md",
      leadingIcon,
      trailingIcon,
      className,
      children,
      type = "button",
      ...props
    },
    ref,
  ) {
    const classes = [
      "ui-btn",
      `ui-btn--${variant}`,
      size === "sm" ? "ui-btn--sm" : "",
      className,
    ]
      .filter(Boolean)
      .join(" ");

    return (
      <button {...props} ref={ref} type={type} className={classes}>
        {leadingIcon}
        {children}
        {trailingIcon}
      </button>
    );
  },
);
