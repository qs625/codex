// Isolated real Electron entry: never load main.cjs or an installed profile.
const { app, dialog } = require("electron");
const fs = require("node:fs");
const path = require("node:path");
const { runMainEntry, setMainFatalShutdown } = require("./mainEntryGuard.cjs");
const out = process.env.R330_OUTPUT;
if (!out) throw Error("R330_OUTPUT required");
app.setPath("userData", path.join(out, "profile"));
let dialogs = 0, stops = 0;
dialog.showErrorBox = () => { dialogs++; fs.writeFileSync(path.join(out, "default-dialog"), "unexpected"); };
process.on("exit", code => {
  fs.writeFileSync(path.join(out, "exit.json"), JSON.stringify({ code, dialogs, stops }));
});
const mode = process.env.R330_MODE;
void runMainEntry({
  ...(mode === "logging-fails" ? { logError() { throw Error("fixture logger failure"); } } : {}),
  loadMain() {
    setMainFatalShutdown(() => {
      stops++;
      if (mode === "stop-hangs") return new Promise(() => {});
    });
    if (mode === "entry") throw Error("R330 entry original stack");
    void app.whenReady().then(() => {
      if (mode === "normal") { app.quit(); return; }
      if (mode === "rejection") { void Promise.reject(Error("R330 async original stack")); return; }
      setTimeout(() => { throw Error(`R330 ${mode} original stack`); }, 10);
      if (mode === "multiple") setTimeout(() => { throw Error("R330 second fatal"); }, 10);
    });
  },
});
