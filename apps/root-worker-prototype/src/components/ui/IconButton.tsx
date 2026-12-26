import { forwardRef, type ButtonHTMLAttributes } from "react";

export type IconButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  label: string;
  active?: boolean;
  danger?: boolean;
  size?: "md" | "sm";
  pressed?: boolean;
};

export const IconButton = forwardRef<HTMLButtonElement, IconButtonProps>(
  function IconButton(
    {
      label,
      active = false,
      danger = false,
      size = "md",
      pressed,
      className,
      children,
      type = "button",
      "aria-label": ariaLabel,
      "aria-pressed": ariaPressed,
      ...props
    },
    ref,
  ) {
    const classes = [
      "ui-icon-btn",
      active ? "ui-icon-btn--on" : "",
      danger ? "ui-icon-btn--danger" : "",
      size === "sm" ? "ui-icon-btn--sm" : "",
      className,
    ]
      .filter(Boolean)
      .join(" ");

    return (
      <button
        {...props}
        ref={ref}
        type={type}
        className={classes}
        aria-label={ariaLabel ?? label}
        aria-pressed={pressed ?? (active ? true : ariaPressed)}
      >
        {children}
      </button>
    );
  },
);
