import { useEffect, useState } from "react";
import { MarkdownContent } from "../lib/markdown";
import type { ConfigWorkspaceReadResponse, ConfigWorkspaceScope } from "../types";

export function ConfigResources({ section, scope, snapshot, onReload, onOpenFile, onCopy }: {
  section: "instructions" | "skills";
  scope: ConfigWorkspaceScope;
  snapshot: ConfigWorkspaceReadResponse;
  onReload: () => void;
  onOpenFile: (path: string) => void;
  onCopy: (path: string) => void;
}) {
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
    <div className="config-section-heading"><h2>{section === "instructions" ? "Instructions" : "Skills"}</h2>
      <button type="button" className="config-link" onClick={onReload}>Refresh sources</button></div>
    <p className="config-workspace-muted">Read-only disk preview · Running thread loaded sources: Unavailable.</p>
    {resources.unavailableReason && <p role="status">{resources.unavailableReason} <button type="button" onClick={onReload}>Retry sources</button></p>}
    {!resources.sources.length && !resources.unavailableReason && <p>No sources returned. <button type="button" onClick={onReload}>Retry sources</button></p>}
    {resources.sources.length > 0 && <div className="config-resource-columns">
      <div className="config-resource-list" role="listbox" aria-label={`${section} sources`}>
        {resources.sources.map((item, index) => <button type="button" role="option" aria-selected={selected === item.path} tabIndex={selected === item.path ? 0 : -1}
          key={item.path} onClick={() => setSelected(item.path)} onKeyDown={(event) => {
            if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) return;
            event.preventDefault();
            const next = event.key === "Home" ? 0 : event.key === "End" ? resources.sources.length - 1
              : (index + (event.key === "ArrowDown" ? 1 : -1) + resources.sources.length) % resources.sources.length;
            setSelected(resources.sources[next]!.path);
            (event.currentTarget.parentElement?.children[next] as HTMLElement)?.focus();
          }}>
          <strong>{item.name}</strong><span>{item.enabled ? "Present" : "Disabled"}</span>
          <small>{item.path}</small>
        </button>)}
      </div>
      <section className="config-resource-detail" aria-label="Selected source preview" aria-busy={loading}>
        {source && <>
          <div className="config-resource-actions">
            <button type="button" disabled={!ready} onClick={() => onOpenFile(source.path)}>Open in editor</button>
            <button type="button" onClick={() => onCopy(source.path)}>Copy path</button>
          </div>
          <div className="config-workspace-path">{source.path}</div>
          <small className="config-workspace-muted">Preview only · does not prove historical injection or loading.</small>
          {loading && <p role="status">Reading selected source…</p>}
          {error && <p role="alert">Source could not be read. <button type="button" onClick={() => setAttempt((value) => value + 1)}>Retry source read</button></p>}
          {ready && preview && <article className="config-resource-content">
            {preview.content ? <MarkdownContent readOnlySource text={preview.content} /> : <p>Empty source file.</p>}
          </article>}
        </>}
      </section>
    </div>}
    {(resources.roots.length > 0 || resources.omissions.length > 0) && <details className="config-resource-notes"><summary>Discovery sources & limitations</summary>
      {resources.roots.map((path) => <div className="config-workspace-path" key={path}>{path}</div>)}
      {resources.omissions.map((text) => <p key={text}>{text}</p>)}
    </details>}
  </div>;
}
