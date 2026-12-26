import {
  cloneElement,
  isValidElement,
  useId,
  type ReactElement,
  type ReactNode,
} from "react";

export type FieldProps = {
  label: ReactNode;
  htmlFor: string;
  children: ReactNode;
  hint?: ReactNode;
  error?: ReactNode;
  source?: ReactNode;
  className?: string;
  hintId?: string;
  errorId?: string;
};

function mergeDescribedBy(
  existing: unknown,
  generated: string | undefined,
): string | undefined {
  if (!generated) return typeof existing === "string" ? existing : undefined;
  if (typeof existing !== "string" || existing.length === 0) return generated;
  if (existing.split(/\s+/).includes(generated)) return existing;
  return `${existing} ${generated}`;
}

export function Field({
  label,
  htmlFor,
  children,
  hint,
  error,
  source,
  className,
  hintId,
  errorId,
}: FieldProps) {
  const generatedId = useId();
  const resolvedHintId = hint ? (hintId ?? `${generatedId}-hint`) : undefined;
  const resolvedErrorId = error ? (errorId ?? `${generatedId}-error`) : undefined;
  const describedBy = [resolvedHintId, resolvedErrorId]
    .filter(Boolean)
    .join(" ") || undefined;

  let control = children;
  if (isValidElement(children)) {
    const child = children as ReactElement<Record<string, unknown>>;
    const childProps = child.props;
    control = cloneElement(child, {
      id: childProps.id ?? htmlFor,
      "aria-describedby": mergeDescribedBy(
        childProps["aria-describedby"],
        describedBy,
      ),
      "aria-invalid": error ? true : childProps["aria-invalid"],
    });
  }

  const classes = [
    "ui-field",
    source ? "ui-field--with-source" : "",
    className,
  ]
    .filter(Boolean)
    .join(" ");

  return (
    <div className={classes}>
      <label className="ui-field__label" htmlFor={htmlFor}>
        {label}
      </label>
      <div className="ui-field__control">
        {control}
        {hint ? (
          <div className="ui-field__hint" id={resolvedHintId}>
            {hint}
          </div>
        ) : null}
        {error ? (
          <div className="ui-field__error" id={resolvedErrorId} role="alert">
            {error}
          </div>
        ) : null}
      </div>
      {source ? <div className="ui-field__source">{source}</div> : null}
    </div>
  );
}
