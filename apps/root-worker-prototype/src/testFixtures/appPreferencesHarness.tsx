import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import { AppPreferences } from "../components/AppPreferences";
import { ApplicationSettings } from "../components/ApplicationSettings";
import { LocaleProvider } from "../i18n/react";
import { localeStore } from "../i18n";
import "../styles.css";

let mounts = 0;
function StatefulApp() {
  const [draft, setDraft] = useState("Keep this draft");
  const [config, setConfig] = useState(false);
  const [tab, setTab] = useState("Thread");
  const [open, setOpen] = useState(false);
  useEffect(() => { mounts++; }, []);
  Object.assign(window, { preferencesHarness: { mounts: () => mounts, store: localeStore } });
  return <main>
    <aside className="sidebar" style={{ width: 160, height: "100vh" }}>
      <AppPreferences onOpenConfig={() => setConfig(true)} onOpenChange={setOpen} />
    </aside>
    <section style={{ marginLeft: 160 }}>
      <input aria-label="Draft" value={draft} onChange={(event) => setDraft(event.target.value)} />
      <button onClick={() => setTab("Other")}>Outside target</button>
      <div data-testid="facts">{JSON.stringify({ attachment: "image-1", thread: "thread-1", tab, activeTurn: "running" })}</div>
      {config ? <div data-testid="config"><ApplicationSettings /></div> : null}
      <output data-testid="expanded">{String(open)}</output>
    </section>
  </main>;
}
createRoot(document.getElementById("root")!).render(<LocaleProvider><StatefulApp /></LocaleProvider>);
