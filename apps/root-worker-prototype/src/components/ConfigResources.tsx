import { configT } from "../i18n/catalogs/config";
import { useI18n } from "../i18n/react";
import { useEffect, useState } from "react";
import { MarkdownContent } from "../lib/markdown";
import { OpenIcon, RefreshIcon } from "./icons";
import type { ConfigWorkspaceReadResponse, ConfigWorkspaceScope } from "../types";

export function ConfigResources({ section, scope, snapshot, onReload, onOpenFile }: {
  section: "instructions" | "skills";
  scope: ConfigWorkspaceScope;
  snapshot: ConfigWorkspaceReadResponse;
  onReload: () => void;
  onOpenFile: (path: string) => void;
}) {
  useI18n("config");
  const resources = snapshot[section];
  const [selected, setSelected] = useState(resources.sources[0]?.path ?? "");
  const [attempt, setAttempt] = useState(0);
  const [preview, setPreview] = useState<{ path: string; content: string } | null>(null);
  const [error, setError] = useState(false);
  const [loading, setLoading] = useState(false);
  const source = resources.sources.find((item) => item.path === selected);
  useEffect(() => {
    setSelected((value) => resources.sources.some((item) => item.path === value) ? value : resources.sources[0]?.path ?? "");
  }, [resources]);
  useEffect(() => {
    let current = true;
    setPreview(null); setError(false);
    if (!source || resources.unavailableReason) { setLoading(false); return; }
    setLoading(true);
    void window.codexDesktop.readWorkspaceResource({
      request: { threadId: snapshot.context.threadId, scope },
      context: snapshot.context, section, path: source.path,
    }).then((value) => {
      if (current && value.path === source.path) setPreview(value);
    }).catch(() => { if (current) setError(true); })
      .finally(() => { if (current) setLoading(false); });
    return () => { current = false; };
  }, [source?.path, resources, snapshot.context, scope, section, attempt]);

  const ready = preview?.path === source?.path && !loading && !error;
  return <div className="config-resources">
    <div className="config-section-heading"><h2>{section === "instructions" ? configT("instructions") : configT("skills")}</h2>
      <button type="button" className="config-open-file" title={configT(resources.unavailableReason || !resources.sources.length ? "retrySources" : "refreshSources")} aria-label={configT(resources.unavailableReason || !resources.sources.length ? "retrySources" : "refreshSources")} onClick={onReload}><RefreshIcon /></button></div>
    {resources.roots.length > 0 && <div className="config-resource-roots" aria-label={configT("sources")}><strong>{configT("sources")}</strong>
      {resources.roots.map((path) => <div className="config-workspace-path" key={path}>{path}</div>)}
    </div>}
    {resources.unavailableReason && <p role="status">{configT("sourcesUnavailable")}</p>}
    {!resources.sources.length && !resources.unavailableReason && <p>{configT("noSourcesReturned")}</p>}
    {resources.sources.length > 0 && <div className="config-resource-columns">
      <div className="config-resource-list" role="list" aria-label={configT("resourceSources", { section: section === "skills" ? configT("skills") : configT("instructions") })}>
        {resources.sources.map((item, index) => <div className="config-resource-row" role="listitem" key={item.path}>
          <button className="config-resource-select" type="button" aria-pressed={selected === item.path} tabIndex={selected === item.path ? 0 : -1}
          onClick={() => setSelected(item.path)} onKeyDown={(event) => {
            if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
            event.preventDefault();
            const next = event.key === "Home" ? 0 : event.key === "End" ? resources.sources.length - 1
              : (index + (event.key === "ArrowDown" ? 1 : -1) + resources.sources.length) % resources.sources.length;
            setSelected(resources.sources[next]!.path);
            event.currentTarget.closest(".config-resource-list")?.querySelectorAll<HTMLButtonElement>(".config-resource-select")[next]?.focus();
          }}>
          <strong>{item.name}</strong>{!item.enabled && <span>{configT("disabled")}</span>}
          <small>{item.path}</small>
        </button>
          <button type="button" className="config-resource-open config-open-file" disabled={selected !== item.path || !ready}
            title={configT("openFile")} aria-label={configT("openFile")}
            onClick={() => onOpenFile(item.path)}><OpenIcon /></button>
        </div>)}
      </div>
      <section className="config-resource-detail" aria-label={configT("selectedSourcePreview")} aria-busy={loading}>
        {source && <>
          {loading && <p role="status">{configT("readingSelectedSource")}</p>}
          {error && <p role="alert">{configT("sourceCouldNotBeRead")}<button type="button" className="config-open-file" title={configT("retrySourceRead")} aria-label={configT("retrySourceRead")} onClick={() => setAttempt((value) => value + 1)}><RefreshIcon /></button></p>}
          {ready && preview && <article className="config-resource-content">
            {preview.content ? <MarkdownContent readOnlySource text={preview.content} /> : <p>{configT("emptySourceFile")}</p>}
          </article>}
        </>}
      </section>
    </div>}
  </div>;
}
