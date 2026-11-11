import { type FormEvent, type KeyboardEvent, useEffect, useRef } from "react";
import { useI18n } from "../i18n/react";
import "../i18n/catalogs/shell";

export type SelfCommandProject = {
  id: "/self";
  path: "/self";
  workspace: string;
  hidden: boolean;
  system: boolean;
};

export function isSelfCommandShortcut(event: {
  ctrlKey: boolean;
  key: string;
  metaKey: boolean;
}) {
  return (event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "p";
}

export function normalizeSelfCommandText(value: string) {
  return value.trim();
}

export function isSelfCommandSubmitDisabled({
  isSubmitting,
  project,
  text,
}: {
  isSubmitting: boolean;
  project: SelfCommandProject | null;
  text: string;
}) {
  return isSubmitting || !project || normalizeSelfCommandText(text).length === 0;
}

export function SelfCommandDialog({
  error,
  isOpen,
  isSubmitting,
  onClose,
  onSubmit,
  onTextChange,
  project,
  text,
  unavailableMessage,
}: {
  error: string | null;
  isOpen: boolean;
  isSubmitting: boolean;
  onClose: () => void;
  onSubmit: () => void;
  onTextChange: (value: string) => void;
  project: SelfCommandProject | null;
  text: string;
  unavailableMessage: string | null;
}) {
  const { t } = useI18n("shell");
  const textareaRef = useRef<HTMLTextAreaElement | null>(null);
  const submitDisabled = isSelfCommandSubmitDisabled({
    isSubmitting,
    project,
    text,
  });

  useEffect(() => {
    if (!isOpen) {
      return;
    }
    window.setTimeout(() => textareaRef.current?.focus(), 0);
  }, [isOpen]);

  if (!isOpen) {
    return null;
  }

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!submitDisabled) {
      onSubmit();
    }
  }

  function handleKeyDown(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
      event.preventDefault();
      if (!submitDisabled) {
        onSubmit();
      }
    }
  }

  return (
    <div className="self-command-layer" onMouseDown={onClose}>
      <form
        aria-labelledby="self-command-title"
        aria-modal="true"
        className="self-command-shell"
        onMouseDown={(event) => event.stopPropagation()}
        onSubmit={handleSubmit}
        role="dialog"
      >
        <header className="self-command-header">
          <div>
            <span className="self-command-eyebrow">/self</span>
            <h2 id="self-command-title">{t("selfTitle")}</h2>
          </div>
          <button
            aria-label={t("selfClose")}
            className="self-command-close"
            onClick={onClose}
            type="button"
          >
            x
          </button>
        </header>
        <div className="self-command-target">
          {project ? project.workspace : unavailableMessage}
        </div>
        <textarea
          aria-label={t("selfInput")}
          className="self-command-input"
          disabled={!project || isSubmitting}
          onChange={(event) => onTextChange(event.target.value)}
          onKeyDown={handleKeyDown}
          placeholder={t("selfPlaceholder")}
          ref={textareaRef}
          rows={5}
          value={text}
        />
        {error ? <div className="self-command-error">{error}</div> : null}
        <footer className="self-command-actions">
          <button
            className="self-command-secondary"
            onClick={onClose}
            type="button"
          >
            {t("cancel")}
          </button>
          <button
            className="self-command-primary"
            disabled={submitDisabled}
            type="submit"
          >
            {isSubmitting ? t("sending") : t("sendSelf")}
          </button>
        </footer>
      </form>
    </div>
  );
}
