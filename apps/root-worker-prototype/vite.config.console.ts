// Standalone library build for the console (non-Electron) conversation view.
//
// Build: pnpm --dir apps/root-worker-prototype run build:console
// Output: dist-console/console.js + dist-console/console.css
//
// The bundle reuses the renderer's real ConversationVirtualList and the shared
// styles.css / CloudAgentConsole.css sources; nothing is copied or forked.
// React is bundled in so the console page needs no module import map.
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

const entry = fileURLToPath(new URL("./src/consoleEntry.tsx", import.meta.url));

export default defineConfig({
  plugins: [react()],
  // React ships CJS dev/prod branches that read `process.env.NODE_ENV`. A plain
  // browser page has no `process`, so bake the production value at build time.
  define: {
    "process.env.NODE_ENV": JSON.stringify("production"),
  },
  build: {
    outDir: "dist-console",
    emptyOutDir: true,
    // One stylesheet for the whole bundle; the console page only needs a single
    // <link> and gets the exact same rules the desktop renderer uses.
    cssCodeSplit: false,
    lib: {
      entry,
      formats: ["es"],
      fileName: () => "console.js",
    },
    rollupOptions: {
      output: {
        assetFileNames: (asset) =>
          asset.names.some((name) => name.endsWith(".css"))
            ? "console.css"
            : "assets/[name][extname]",
      },
    },
  },
});
