# macOS packager bootstrap

Use Node.js 22.12 or later (required by Packager's dependencies) and pnpm 10.33.0. From the repository root, provision the isolated build tool once per checkout:

```sh
pnpm --dir tools/macos-packager --ignore-workspace install --frozen-lockfile --ignore-scripts
```

Use `--offline` when the pnpm store is already populated. Keep `--ignore-workspace` so pnpm uses this project's lock and installs beneath this directory. A normal workspace install does not provision this tool. The tool directory is outside the app source passed to Packager.

The lock preserves the historical `dlx` dependency graph, including optional `undici@7.30.2` for Electron download proxy support. pnpm accepts the lock in frozen, offline mode with the repository configuration and workspace membership disabled. Fresh resolution in the repository context may omit that optional edge, so keep the frozen lock. The tool does not share the workspace lock or its dependency overrides. Cached and uncached Electron acquisition still need runtime verification.

Run `pnpm package:root-worker-prototype:mac:capsule` as before. macOS packaging requires the local CLI and never runs `dlx` or searches `PATH` for Packager.

For supervised packaging, set `MORPHEUS_ELECTRON_ZIP_DIR` to an absolute path outside the app source containing `electron-v37.10.3-darwin-arm64.zip`. The canonical directory and regular, single-link ZIP must be owned by the packaging user and must not be group- or world-writable. The wrapper verifies the ZIP against the workspace Electron package before clearing staging and again immediately before invoking Packager. Packager reopens the ZIP by path: the supervisor must keep the archive and directory ancestry stable, including excluding concurrent same-user writes or replacement until Packager exits. Omit the variable to keep default acquisition.
