import { useI18n } from "../i18n/react";
import "../i18n/catalogs/files";
import type { PatchHunk } from "../lib/unifiedPatch";

/** A read-only view of supplied ranges, with their original line coordinates. */
export function UnifiedPatchView({ hunks }: { hunks: PatchHunk[] }) {
  const { t } = useI18n("files");
  if (!hunks.length) return <div className="preview-empty">{t("patchEmpty")}</div>;
  return <div className="patch-view">
    <p className="patch-range-note">{t("patchRangesOnly")}</p>
    <div className="patch-view-scroll" tabIndex={0} role="region" aria-label={t("patchChanges")}>
      <table className="patch-view-table" aria-label={t("patchChanges")}>
        <thead><tr>
          <th className="patch-line-number patch-old">{t("patchOldLine")}</th>
          <th className="patch-line-number patch-new">{t("patchNewLine")}</th>
          <th className="patch-line-sign" aria-label={t("patchChangeKind")}>±</th>
          <th className="patch-code">{t("patchChanges")}</th>
        </tr></thead>
        {hunks.map((hunk, hunkIndex) => <tbody key={hunkIndex}>
          {hunkIndex > 0 ? <tr className="patch-gap"><td colSpan={4}>…</td></tr> : null}
          <tr className="patch-hunk"><td colSpan={4}>{hunk.header}</td></tr>
          {hunk.lines.map((line, index) => <tr key={index} className={`patch-line patch-line-${line.kind}`} data-change-kind={line.kind}>
            <td className="patch-line-number patch-old">{line.oldLine}</td>
            <td className="patch-line-number patch-new">{line.newLine}</td>
            <td className="patch-line-sign">{line.kind === "add" ? "+" : line.kind === "remove" ? "−" : ""}</td>
            <td className="patch-code"><code>{line.text}</code></td>
          </tr>)}
        </tbody>)}
      </table>
    </div>
  </div>;
}
