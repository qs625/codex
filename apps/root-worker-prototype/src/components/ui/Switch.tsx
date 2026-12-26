import { forwardRef, type ButtonHTMLAttributes } from "react";

export type SwitchProps = Omit<
  ButtonHTMLAttributes<HTMLButtonElement>,
  "onChange" | "role"
> & {
  checked: boolean;
  onCheckedChange?: (checked: boolean) => void;
  label?: string;
};

export const Switch = forwardRef<HTMLButtonElement, SwitchProps>(
  function Switch(
    {
      checked,
      onCheckedChange,
      label,
      className,
      disabled,
      "aria-label": ariaLabel,
      ...props
    },
    ref,
  ) {
    const classes = ["ui-switch", className].filter(Boolean).join(" ");
    const accessibleLabel = ariaLabel ?? label;

    return (
      <button
        {...props}
        ref={ref}
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={accessibleLabel}
        className={classes}
        disabled={disabled}
        onClick={(event) => {
          if (disabled) return;
          props.onClick?.(event);
          if (!event.defaultPrevented) onCheckedChange?.(!checked);
        }}
      >
        <span className="ui-switch__track" aria-hidden="true">
          <span className="ui-switch__thumb" />
        </span>
      </button>
    );
  },
);
