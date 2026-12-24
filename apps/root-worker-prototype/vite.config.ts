import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";

/// Web build entry: the same `index.html` document, pointing at the web entry
/// (`src/web-main.tsx` installs the browser bridge before rendering the shared
/// App). Keeps one HTML file for both Electron and web builds.
function webEntryPlugin(): Plugin {
  return {
    name: "morpheus-web-entry",
    // `pre` so the entry swap happens before Vite extracts and bundles the
    // `<script type="module">` tag from index.html.
    transformIndexHtml: {
      order: "pre",
      handler(html) {
        return html
          .replace("/src/main.tsx", "/src/web-main.tsx")
          .replace(
            "<title>Root Worker Prototype</title>",
            "<title>Morpheus</title>",
          );
      },
    },
  };
}

export default defineConfig(({ command, mode }) => {
  const isWeb = mode === "web";
  return {
    // Relative asset URLs so the web bundle works under any control-plane
    // mount (`/app/`, `/morpheus/app/`) without a runtime-injected base.
    base: command === "build" ? "./" : "/",
    plugins: [react(), ...(isWeb ? [webEntryPlugin()] : [])],
    define: {
      __MORPHEUS_WEB__: JSON.stringify(isWeb),
    },
    build: isWeb
      ? {
          outDir: "dist-web",
          emptyOutDir: true,
        }
      : undefined,
    server: {
      host: "127.0.0.1",
      port: 5173,
      strictPort: true,
    },
  };
});
