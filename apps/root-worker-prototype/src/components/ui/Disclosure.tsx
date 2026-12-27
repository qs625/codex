import {
  forwardRef,
  type ButtonHTMLAttributes,
  type HTMLAttributes,
  type ReactNode,
} from "react";

export type DisclosureSize = "sm" | "md";

type DisclosureStateProps = Omit<HTMLAttributes<HTMLSpanElement>, "children"> & {
  isOpen: boolean;
};

export function DisclosureChevron({
  isOpen,
  className,
  ...props
}: DisclosureStateProps) {
  return (
    <span
      {...props}
      className={[
        "ui-disclosure__chevron",
        isOpen ? "is-open" : "",
        className,
      ]
        .filter(Boolean)
        .join(" ")}
      data-disclosure-state={isOpen ? "expanded" : "collapsed"}
      aria-hidden="true"
    >
      <svg viewBox="0 0 24 24" aria-hidden="true">
        <path d="m7 10 5 5 5-5" />
      </svg>
    </span>
  );
}

export type DisclosureProps = Omit<
  ButtonHTMLAttributes<HTMLButtonElement>,
  "children"
> & {
  isOpen: boolean;
  label: string;
  size?: DisclosureSize;
  children?: ReactNode;
};

export const Disclosure = forwardRef<HTMLButtonElement, DisclosureProps>(
  function Disclosure(
    {
      isOpen,
      label,
      size = "md",
      className,
      children,
      type = "button",
      "aria-label": ariaLabel,
      title,
      ...props
    },
    ref,
  ) {
    const classes = [
      "ui-disclosure",
      size === "sm" ? "ui-disclosure--sm" : "",
      isOpen ? "is-open" : "",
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
        aria-expanded={isOpen}
        title={title ?? ariaLabel ?? label}
      >
        <DisclosureChevron isOpen={isOpen} />
        {children}
      </button>
    );
  },
);
