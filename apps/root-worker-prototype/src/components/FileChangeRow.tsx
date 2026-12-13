import { memo, useEffect, useId, useRef, useState } from "react";
import { useI18n } from "../i18n/react";
import type { Translator } from "../i18n";
import "../i18n/catalogs/conversation";
import { patchFileCounts, patchFileKind, patchFilePath, type RecordedFileChange, type PatchCounts } from "../lib/recordedFileChange";
import { ChevronDownIcon } from "./icons";

export type OpenRecordedPatch = (item: RecordedFileChange, index: number, trigger: HTMLElement) => void;

export type PatchStatus = "inProgress" | "completed" | "failed" | "declined" | "unknown";

export function patchStatus(item: RecordedFileChange): PatchStatus {
  return ["inProgress", "completed", "failed", "declined"].includes(item.status)
    ? (item.status as PatchStatus)
    : "unknown";
}

export function patchStatusClass(status: PatchStatus) {
  return status === "inProgress" ? "doing" : status === "completed" ? "done" : status === "failed" ? "blocked" : "";
}

export function patchStatusLabel(
  t: Translator<"conversation">,
  status: PatchStatus,
) {
  return t(status === "inProgress" ? "patchRunning" : status === "completed" ? "patchCompleted" : status === "failed" ? "patchFailed" : status === "declined" ? "patchDeclined" : "statusUnknown");
}

export function patchTotals(item: RecordedFileChange) {
  const values = item.changes.map(patchFileCounts);
  const total = values.every(value => value !== null)
    ? values.reduce<PatchCounts>((sum, value) => ({ added: sum.added + value!.added, removed: sum.removed + value!.removed }), { added: 0, removed: 0 })
    : null;
  return { values, total };
}

export function Counts({ value }: { value: PatchCounts | null }) {
  return <span className="patch-counts">{value ? <>
    <span className="patch-plus">+{value.added}</span>
    <span className="patch-minus">−{value.removed}</span>
  </> : "—"}</span>;
}

/** The per-file rows of a patch. Shared by the standalone patch cell and the
 *  in-group patch row so both keep the same navigation and a11y contract. */
export function PatchFileRows({
  item,
  onOpenRecordedPatch,
}: {
  item: RecordedFileChange;
  onOpenRecordedPatch?: OpenRecordedPatch;
}) {
  const { t } = useI18n("conversation");
  const status = patchStatus(item);
  const statusClass = patchStatusClass(status);
  const label = patchStatusLabel(t, status);
  const { values } = patchTotals(item);
  return <>{item.changes.map((file, index) => {
    const path = patchFilePath(file);
    const count = values[index];
    const available = ["completed", "failed", "declined"].includes(status) && count !== null && Boolean(onOpenRecordedPatch);
    const reason = status === "inProgress" ? t("patchRunningDisabled") : !count ? t("patchMissing") : !available ? t("patchUnavailable") : t("patchOpen");
    return <button key={`${index}:${file.path}`} type="button" className={`tool-v3-row patch-row${available ? "" : " unavailable"}`} aria-disabled={!available} title={`${path}\n${label} · ${reason}`} aria-label={`${patchFileKind(file)} ${path} · ${label}${status !== "completed" ? ` · ${t("patchProposal")}` : ""} · ${count ? `+${count.added} −${count.removed}` : "—"} · ${reason}`} data-patch-file-index={index} data-patch-file-path={file.path} onClick={event => { if (available) onOpenRecordedPatch?.(item, index, event.currentTarget); }}>
      <span className={`tool-v3-status-dot ${statusClass}`} aria-hidden="true" />
      <span className="tool-v3-row-main"><span className="patch-kind">{patchFileKind(file)}</span><span className="patch-path">{path}</span></span>
      <Counts value={count} />
    </button>;
  })}</>;
}

type FileChangeRowProps = {
  item: RecordedFileChange;
  isOpen?: boolean;
  onToggleOpen?: (open: boolean) => void;
  onOpenRecordedPatch?: OpenRecordedPatch;
};

export const FileChangeRow = memo(function FileChangeRow({ item, isOpen = false, onToggleOpen, onOpenRecordedPatch }: FileChangeRowProps) {
  const { t } = useI18n("conversation");
  const id = useId();
  const headerRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const previousStatus = useRef(item.status);
  const announced = useRef(false);
  const [announcement, setAnnouncement] = useState("");
  const status = patchStatus(item);
  const statusClass = patchStatusClass(status);
  const label = patchStatusLabel(t, status);
  const { total } = patchTotals(item);
  useEffect(() => {
    if (previousStatus.current === "inProgress" && ["completed", "failed", "declined"].includes(item.status) && !announced.current) {
      announced.current = true;
      setAnnouncement(`apply_patch · ${label}`);
    }
    previousStatus.current = item.status;
  }, [item.status, label]);
  return <article className="tool-row tool-v3-group" data-conversation-row="tool" data-conversation-entry-ids={item.id} data-conversation-entry-count="1">
    <div className="conversation-leading-column" aria-hidden="true" />
    <div className="message-main tool-v3-cluster patch-group">
      <button ref={headerRef} type="button" className="tool-v3-header" aria-expanded={item.changes.length ? isOpen : undefined} aria-controls={item.changes.length ? id : undefined} onClick={() => {
        if (!item.changes.length) return;
        if (isOpen && listRef.current?.contains(document.activeElement)) headerRef.current?.focus();
        onToggleOpen?.(!isOpen);
        }}>
        <strong>apply_patch</strong>
        <span className="tool-v3-header-copy">{item.changes.length ? t("patchFiles", { count: item.changes.length }) : t("patchNoFiles")}</span>
        <span className="tool-v3-trailing">
          <span className="tool-v3-summary"><span className="patch-state">{label}{status !== "completed" ? ` · ${t("patchProposal")}` : ""}</span>
            {item.changes.length ? total ? <Counts value={total} /> : <span className="patch-state">{t("patchIncomplete")}</span> : null}
          </span>
          {item.changes.length ? <span className={`tool-v3-disclosure${isOpen ? " is-open" : ""}`} data-disclosure-state={isOpen ? "expanded" : "collapsed"} aria-hidden="true"><ChevronDownIcon /></span> : null}
        </span>
      </button>
      {item.changes.length ? <div ref={listRef} id={id} className="tool-v3-list" role="group" aria-label={t("patchFilesLabel")} hidden={!isOpen}>
        <PatchFileRows item={item} onOpenRecordedPatch={onOpenRecordedPatch} />
      </div> : null}
    </div>
    <span className="sr-only" role="status" aria-live="polite">{announcement}</span>
  </article>;
}, areFileChangeRowPropsEqual);

function areFileChangeRowPropsEqual(
  previous: Readonly<FileChangeRowProps>,
  next: Readonly<FileChangeRowProps>,
) {
  return (
    previous.item === next.item &&
    previous.isOpen === next.isOpen &&
    previous.onToggleOpen === next.onToggleOpen &&
    previous.onOpenRecordedPatch === next.onOpenRecordedPatch
  );
}
