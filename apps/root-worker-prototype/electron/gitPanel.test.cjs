const test = require("node:test");
const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const {
  GIT_GRAPH_MAX_COUNT,
  GIT_REF_MAX_COUNT,
  buildGitCommitFileDiffArgs,
  buildGitCommitFilesArgs,
  buildGitLogArgs,
  buildGitRefsArgs,
  configureGitPanelTransport,
  isGitPathWithinRoot,
  isValidCommitHash,
  languageFromPath,
  normalizeGitPath,
  parseGitCommitFiles,
  parseGitGraph,
  parseGitRefs,
  parseGitStatus,
  readGitCommitFileDiff,
  readGitFileDiff,
  readGitSnapshot,
} = require("./gitPanel.cjs");

// The panel talks to git and the working tree through the app-server protocol.
// Tests run the same protocol surface against the local machine so the real-git
// coverage below stays meaningful without an app-server process.
configureGitPanelTransport(localProtocolTransport);

async function localProtocolTransport(method, params = {}) {
  if (method === "command/exec") {
    return runLocalCommand(params);
  }
  if (method === "fs/getMetadata") {
    const stat = fs.statSync(params.path);
    return {
      isDirectory: stat.isDirectory(),
      isFile: stat.isFile(),
    };
  }
  if (method === "fs/readFile") {
    return {
      dataBase64: fs.readFileSync(params.path).toString("base64"),
    };
  }
  throw new Error(`Unsupported test transport method: ${method}`);
}

function runLocalCommand({ command, cwd, timeoutMs }) {
  const [executable, ...args] = command;
  try {
    const stdout = execFileSync(executable, args, {
      cwd,
      encoding: "utf8",
      maxBuffer: 1024 * 1024,
      timeout: timeoutMs ?? 5000,
    });
    return { exitCode: 0, stdout, stderr: "" };
  } catch (error) {
    return {
      exitCode: typeof error?.status === "number" ? error.status : 1,
      stdout: typeof error?.stdout === "string" ? error.stdout : "",
      stderr: typeof error?.stderr === "string" ? error.stderr : "",
    };
  }
}

test("parseGitGraph reads git graph commit records", () => {
  const graph = parseGitGraph(
    [
      "* \x1fabc123\x1fabc123\x1fdef456 fed789\x1fHEAD -> main, origin/main\x1fMerge branch 'feature'\x1fAlice\x1f2 hours ago",
      "| * \x1fdef456\x1fdef456\x1f\x1ffeature/demo\x1fAdd demo\x1fBob\x1fyesterday",
      "|/",
    ].join("\n"),
  );

  assert.deepEqual(graph, [
    {
      type: "commit",
      graph: "* ",
      hash: "abc123",
      shortHash: "abc123",
      parents: ["def456", "fed789"],
      refs: ["HEAD -> main", "origin/main"],
      subject: "Merge branch 'feature'",
      author: "Alice",
      relativeTime: "2 hours ago",
    },
    {
      type: "commit",
      graph: "| * ",
      hash: "def456",
      shortHash: "def456",
      parents: [],
      refs: ["feature/demo"],
      subject: "Add demo",
      author: "Bob",
      relativeTime: "yesterday",
    },
    {
      type: "connector",
      graph: "|/",
    },
  ]);
});

test("parseGitGraph matches the git log pretty format used by readGitSnapshot", () => {
  const graph = parseGitGraph(
    "* \x1fabc123\x1fabc123\x1fparent1 parent2\x1fHEAD -> feature/demo\x1fFix graph panel\x1fAlice\x1f1 minute ago",
  );

  assert.equal(graph[0].subject, "Fix graph panel");
  assert.equal(graph[0].author, "Alice");
  assert.equal(graph[0].relativeTime, "1 minute ago");
  assert.deepEqual(graph[0].parents, ["parent1", "parent2"]);
  assert.deepEqual(graph[0].refs, ["HEAD -> feature/demo"]);
});

test("parseGitGraph preserves connector-only topology rows", () => {
  const graph = parseGitGraph(
    [
      "| * \x1fdef456\x1fdef456\x1f\x1ffeature/demo\x1fAdd demo\x1fBob\x1fyesterday",
      "|\\",
      "| |",
      "|/",
    ].join("\n"),
  );

  assert.deepEqual(graph.slice(1), [
    { type: "connector", graph: "|\\" },
    { type: "connector", graph: "| |" },
    { type: "connector", graph: "|/" },
  ]);
});

test("buildGitLogArgs keeps the git graph history bounded", () => {
  const args = buildGitLogArgs();

  assert.equal(GIT_GRAPH_MAX_COUNT, 120);
  assert.ok(args.includes("--graph"));
  assert.ok(args.includes("--decorate=short"));
  assert.ok(args.includes(`--max-count=${GIT_GRAPH_MAX_COUNT}`));
});

test("buildGitLogArgs can target a selected ref without shell interpolation", () => {
  const args = buildGitLogArgs("origin/feature/demo");

  assert.equal(args.at(-1), "origin/feature/demo");
  assert.ok(args.includes(`--max-count=${GIT_GRAPH_MAX_COUNT}`));
});

test("buildGitRefsArgs keeps branch selection refs bounded", () => {
  const args = buildGitRefsArgs();

  assert.equal(GIT_REF_MAX_COUNT, 200);
  assert.ok(args.includes(`--count=${GIT_REF_MAX_COUNT}`));
  assert.ok(args.includes("refs/heads"));
  assert.ok(args.includes("refs/remotes"));
  assert.ok(args.includes("refs/tags"));
});

test("parseGitRefs dedupes refs and keeps the current head first", () => {
  const refs = parseGitRefs(
    [
      "feature/demo\0refs/heads/feature/demo\0",
      "main\0refs/heads/main\0*",
      "origin/HEAD\0refs/remotes/origin/HEAD\0",
      "origin/main\0refs/remotes/origin/main\0",
      "main\0refs/heads/main\0*",
    ].join("\n"),
  );

  assert.deepEqual(refs, [
    { name: "main", fullName: "refs/heads/main", head: true },
    { name: "feature/demo", fullName: "refs/heads/feature/demo", head: false },
    { name: "origin/main", fullName: "refs/remotes/origin/main", head: false },
  ]);
});

test("parseGitCommitFiles reads name-status output including renames and copies", () => {
  const files = parseGitCommitFiles(
    [
      "M",
      "src/app.ts",
      "A",
      "README.md",
      "R100",
      "src/old.ts",
      "src/new.ts",
      "C80",
      "src/base.ts",
      "src/copy.ts",
      "",
    ].join("\0"),
  );

  assert.deepEqual(files, [
    { path: "src/app.ts", originalPath: null, status: "M", score: null },
    { path: "README.md", originalPath: null, status: "A", score: null },
    {
      path: "src/new.ts",
      originalPath: "src/old.ts",
      status: "R",
      score: "100",
    },
    {
      path: "src/copy.ts",
      originalPath: "src/base.ts",
      status: "C",
      score: "80",
    },
  ]);
});

test("buildGitCommitFilesArgs validates the command shape for one commit", () => {
  const args = buildGitCommitFilesArgs("abc1234");

  assert.deepEqual(args, [
    "show",
    "--name-status",
    "--format=",
    "--find-renames",
    "--find-copies",
    "-z",
    "abc1234",
  ]);
  assert.equal(isValidCommitHash("abc1234"), true);
  assert.equal(isValidCommitHash("--bad"), false);
});

test("buildGitCommitFileDiffArgs validates the command shape for one commit file", () => {
  const args = buildGitCommitFileDiffArgs("abc1234", {
    path: "src/new.ts",
    originalPath: "src/old.ts",
  });

  assert.deepEqual(args, [
    "show",
    "--format=",
    "--no-ext-diff",
    "--find-renames",
    "--find-copies",
    "abc1234",
    "--",
    "src/new.ts",
    "src/old.ts",
  ]);
});

test("parseGitStatus groups staged and unstaged porcelain entries", () => {
  const changes = parseGitStatus(
    [
      " M src/app.ts",
      "M  src/index.ts",
      "AM src/both.ts",
      "?? README.md",
      "R  src/new.ts",
      "src/old.ts",
      "",
    ].join("\0"),
  );

  assert.deepEqual(changes, [
    {
      path: "src/app.ts",
      originalPath: null,
      stagedStatus: null,
      unstagedStatus: "M",
      staged: false,
      unstaged: true,
    },
    {
      path: "src/index.ts",
      originalPath: null,
      stagedStatus: "M",
      unstagedStatus: null,
      staged: true,
      unstaged: false,
    },
    {
      path: "src/both.ts",
      originalPath: null,
      stagedStatus: "A",
      unstagedStatus: "M",
      staged: true,
      unstaged: true,
    },
    {
      path: "README.md",
      originalPath: null,
      stagedStatus: "?",
      unstagedStatus: "?",
      staged: false,
      unstaged: true,
    },
    {
      path: "src/new.ts",
      originalPath: "src/old.ts",
      stagedStatus: "R",
      unstagedStatus: null,
      staged: true,
      unstaged: false,
    },
  ]);
});

test("parseGitStatus reads unstaged rename entries", () => {
  const changes = parseGitStatus(
    [" R src/new.ts", "src/old.ts", ""].join("\0"),
  );

  assert.deepEqual(changes, [
    {
      path: "src/new.ts",
      originalPath: "src/old.ts",
      stagedStatus: null,
      unstagedStatus: "R",
      staged: false,
      unstaged: true,
    },
  ]);
});

test("normalizeGitPath accepts repository-relative paths and rejects escapes", () => {
  assert.equal(normalizeGitPath(" src/app.ts "), "src/app.ts");
  assert.equal(normalizeGitPath("../outside.ts"), null);
  assert.equal(normalizeGitPath("/absolute.ts"), null);
  assert.equal(normalizeGitPath("C:\\absolute.ts"), null);
  assert.equal(normalizeGitPath("src/\0app.ts"), null);
});

test("languageFromPath preserves Git diff preview language mapping", () => {
  assert.equal(languageFromPath("src/App.TSX"), "typescript");
  assert.equal(languageFromPath("docs/guide.mdx"), "markdown");
  assert.equal(languageFromPath("config/settings.yaml"), "yaml");
  assert.equal(languageFromPath("assets/blob.bin"), "plaintext");
  assert.equal(languageFromPath("src/App.jsx"), "javascript");
  assert.equal(languageFromPath("README.markdown"), "markdown");
  assert.equal(languageFromPath("scripts/setup.zsh"), "shell");
  assert.equal(languageFromPath("scripts/setup.fish"), "shell");
});

test("languageFromPath requires a real extension and does not read extension-less names as languages", () => {
  assert.equal(languageFromPath("rs"), "plaintext");
  assert.equal(languageFromPath("go"), "plaintext");
  assert.equal(languageFromPath("Makefile"), "plaintext");
  assert.equal(languageFromPath("src/rs"), "plaintext");
  assert.equal(languageFromPath("src/Makefile"), "plaintext");
  assert.equal(languageFromPath("src/lib.rs"), "rust");
});

test("readGitFileDiff reads unstaged modified files from index to working tree", async (t) => {
  const repo = createTempGitRepo(t);
  writeRepoFile(repo, "src/app.ts", "export const value = 1;\n");
  git(repo, ["add", "src/app.ts"]);
  git(repo, ["commit", "-m", "initial"]);
  writeRepoFile(repo, "src/app.ts", "export const value = 2;\n");

  const diff = await readGitFileDiff(repo, {
    path: "src/app.ts",
    staged: false,
  });

  assert.equal(diff.available, true);
  assert.equal(diff.staged, false);
  assert.equal(diff.status, "M");
  assert.equal(diff.oldContent, "export const value = 1;\n");
  assert.equal(diff.newContent, "export const value = 2;\n");
  assert.equal(diff.oldLabel, "Index");
  assert.equal(diff.newLabel, "Working tree");
});

test("readGitFileDiff accepts in-repo paths whose names start with ..", async (t) => {
  const repo = createTempGitRepo(t);
  writeRepoFile(repo, "..cache/x.ts", "export const value = 1;\n");
  git(repo, ["add", "--", "..cache/x.ts"]);
  git(repo, ["commit", "-m", "initial"]);
  writeRepoFile(repo, "..cache/x.ts", "export const value = 2;\n");

  const diff = await readGitFileDiff(repo, {
    path: "..cache/x.ts",
    staged: false,
  });

  assert.equal(diff.available, true);
  assert.equal(diff.oldContent, "export const value = 1;\n");
  assert.equal(diff.newContent, "export const value = 2;\n");
});

test("isGitPathWithinRoot is segment-aware for dot-prefixed names", () => {
  const root = path.resolve("/ws/repo");
  assert.equal(isGitPathWithinRoot(root, "..cache/x.ts"), true);
  assert.equal(isGitPathWithinRoot(root, "src/..cache/x.ts"), true);
  assert.equal(isGitPathWithinRoot(root, "../outside.ts"), false);
  assert.equal(isGitPathWithinRoot(root, ".."), false);
  assert.equal(isGitPathWithinRoot(root, "/elsewhere/x.ts"), false);
});

test("readGitFileDiff rejects paths that escape the repository root", async (t) => {
  const repo = createTempGitRepo(t);
  const outside = `${repo}-outside.ts`;
  fs.writeFileSync(outside, "outside\n");
  t.after(() => fs.rmSync(outside, { force: true }));
  writeRepoFile(repo, "src/app.ts", "export const value = 1;\n");
  git(repo, ["add", "src/app.ts"]);
  git(repo, ["commit", "-m", "initial"]);
  writeRepoFile(repo, "src/app.ts", "export const value = 2;\n");

  const escaped = await readGitFileDiff(repo, {
    path: "../outside.ts",
    staged: false,
  });
  assert.equal(escaped.available, false);
  assert.equal(escaped.error, "Invalid file path.");

  const parent = await readGitFileDiff(repo, {
    path: "..",
    staged: false,
  });
  assert.equal(parent.available, false);
  assert.equal(parent.error, "Invalid file path.");
});

test("readGitSnapshot includes the caller-spelled tree root", async (t) => {
  const repo = createTempGitRepo(t);
  writeRepoFile(repo, "src/app.ts", "export const value = 1;\n");
  git(repo, ["add", "src/app.ts"]);
  git(repo, ["commit", "-m", "initial"]);

  const snapshot = await readGitSnapshot(repo);

  assert.equal(snapshot.available, true);
  assert.equal(snapshot.root, fs.realpathSync(repo));
  assert.equal(snapshot.treeRoot, repo);
});

test("readGitSnapshot treats exactly-cap output as success and over-cap as failure", async (t) => {
  if (process.platform === "win32") {
    t.skip("Windows sandbox does not accept a custom output cap");
    return;
  }
  const repo = path.resolve("workspace");
  const logStdout = (size) => "x".repeat(size);
  let logOutput = logStdout(1024 * 1024);
  configureGitPanelTransport(async (method, params = {}) => {
    assert.equal(method, "command/exec");
    assert.equal(params.outputBytesCap, 1024 * 1024 + 1);
    const command = params.command.join(" ");
    if (command === "git rev-parse --show-toplevel") {
      return { exitCode: 0, stdout: repo, stderr: "" };
    }
    if (command === "git rev-parse --show-prefix") {
      return { exitCode: 0, stdout: "", stderr: "" };
    }
    if (command === "git branch --show-current") {
      return { exitCode: 0, stdout: "main\n", stderr: "" };
    }
    if (command === "git status --porcelain=v1 -z") {
      return { exitCode: 0, stdout: "", stderr: "" };
    }
    if (command.startsWith("git log")) {
      return { exitCode: 0, stdout: logOutput, stderr: "" };
    }
    return { exitCode: 0, stdout: "", stderr: "" };
  });
  t.after(() => configureGitPanelTransport(localProtocolTransport));

  const atCap = await readGitSnapshot(repo);
  assert.equal(atCap.available, true);
  assert.equal(atCap.error, null);

  logOutput = logStdout(1024 * 1024 + 1);
  const overCap = await readGitSnapshot(repo);
  assert.equal(overCap.available, true);
  assert.equal(overCap.error, "Git snapshot is incomplete.");
});

test("readGitCommitFileDiff reads modified files from a commit", async (t) => {
  const repo = createTempGitRepo(t);
  writeRepoFile(repo, "src/app.ts", "export const value = 1;\n");
  git(repo, ["add", "src/app.ts"]);
  git(repo, ["commit", "-m", "initial"]);
  writeRepoFile(repo, "src/app.ts", "export const value = 2;\n");
  git(repo, ["add", "src/app.ts"]);
  git(repo, ["commit", "-m", "update app"]);
  const hash = git(repo, ["rev-parse", "HEAD"]).trim();

  const diff = await readGitCommitFileDiff(repo, {
    hash,
    path: "src/app.ts",
    status: "M",
  });

  assert.equal(diff.available, true);
  assert.equal(diff.staged, false);
  assert.equal(diff.status, "M");
  assert.equal(diff.modeLabel, "commit");
  assert.equal(diff.commit, hash);
  assert.equal(diff.oldLabel, `${hash.slice(0, 7)}^`);
  assert.equal(diff.newLabel, hash.slice(0, 7));
  assert.equal(diff.oldContent, "export const value = 1;\n");
  assert.equal(diff.newContent, "export const value = 2;\n");
  assert.match(diff.unifiedDiff, /export const value = 2/);
});

test("readGitCommitFileDiff handles renamed files in a commit", async (t) => {
  const repo = createTempGitRepo(t);
  writeRepoFile(repo, "src/old-name.ts", "rename me\n");
  git(repo, ["add", "src/old-name.ts"]);
  git(repo, ["commit", "-m", "initial"]);
  git(repo, ["mv", "src/old-name.ts", "src/new-name.ts"]);
  git(repo, ["commit", "-m", "rename app"]);
  const hash = git(repo, ["rev-parse", "HEAD"]).trim();

  const diff = await readGitCommitFileDiff(repo, {
    hash,
    path: "src/new-name.ts",
    originalPath: "src/old-name.ts",
    status: "R",
  });

  assert.equal(diff.available, true);
  assert.equal(diff.status, "R");
  assert.equal(diff.originalPath, "src/old-name.ts");
  assert.equal(diff.oldContent, "rename me\n");
  assert.equal(diff.newContent, "rename me\n");
});

test("readGitFileDiff reads staged modified files from HEAD to index", async (t) => {
  const repo = createTempGitRepo(t);
  writeRepoFile(repo, "src/app.ts", "export const value = 1;\n");
  git(repo, ["add", "src/app.ts"]);
  git(repo, ["commit", "-m", "initial"]);
  writeRepoFile(repo, "src/app.ts", "export const value = 2;\n");
  git(repo, ["add", "src/app.ts"]);

  const diff = await readGitFileDiff(repo, {
    path: "src/app.ts",
    staged: true,
  });

  assert.equal(diff.available, true);
  assert.equal(diff.staged, true);
  assert.equal(diff.status, "M");
  assert.equal(diff.oldContent, "export const value = 1;\n");
  assert.equal(diff.newContent, "export const value = 2;\n");
  assert.equal(diff.oldLabel, "HEAD");
  assert.equal(diff.newLabel, "Index");
});

test("readGitFileDiff handles added, deleted, and renamed staged files", async (t) => {
  const repo = createTempGitRepo(t);
  writeRepoFile(repo, "src/delete-me.ts", "delete me\n");
  writeRepoFile(repo, "src/old-name.ts", "rename me\n");
  git(repo, ["add", "src/delete-me.ts", "src/old-name.ts"]);
  git(repo, ["commit", "-m", "initial"]);

  writeRepoFile(repo, "src/added.ts", "new file\n");
  git(repo, ["rm", "src/delete-me.ts"]);
  git(repo, ["mv", "src/old-name.ts", "src/new-name.ts"]);
  git(repo, ["add", "src/added.ts"]);

  const added = await readGitFileDiff(repo, {
    path: "src/added.ts",
    staged: true,
  });
  const deleted = await readGitFileDiff(repo, {
    path: "src/delete-me.ts",
    staged: true,
  });
  const renamed = await readGitFileDiff(repo, {
    path: "src/new-name.ts",
    originalPath: "src/old-name.ts",
    staged: true,
  });

  assert.equal(added.status, "A");
  assert.equal(added.oldContent, "");
  assert.equal(added.newContent, "new file\n");
  assert.equal(deleted.status, "D");
  assert.equal(deleted.oldContent, "delete me\n");
  assert.equal(deleted.newContent, "");
  assert.equal(renamed.status, "R");
  assert.equal(renamed.originalPath, "src/old-name.ts");
  assert.equal(renamed.oldContent, "rename me\n");
  assert.equal(renamed.newContent, "rename me\n");
});

test("readGitFileDiff requires the requested original path to match", async (t) => {
  const repo = createTempGitRepo(t);
  writeRepoFile(repo, "src/old-name.ts", "rename me\n");
  git(repo, ["add", "src/old-name.ts"]);
  git(repo, ["commit", "-m", "initial"]);
  git(repo, ["mv", "src/old-name.ts", "src/new-name.ts"]);

  const diff = await readGitFileDiff(repo, {
    path: "src/new-name.ts",
    originalPath: "src/not-the-original.ts",
    staged: true,
  });

  assert.equal(diff.available, false);
  assert.equal(diff.root, fs.realpathSync(repo));
  assert.equal(diff.path, "src/new-name.ts");
  assert.equal(diff.originalPath, "src/not-the-original.ts");
  assert.equal(diff.staged, true);
  assert.match(diff.error ?? "", /Git changes list/);
});

test("readGitFileDiff returns a typed unavailable diff for binary content", async (t) => {
  const repo = createTempGitRepo(t);
  fs.mkdirSync(path.join(repo, "src"), { recursive: true });
  fs.writeFileSync(path.join(repo, "src/blob.bin"), Buffer.from([0, 1, 2, 3]));
  git(repo, ["add", "src/blob.bin"]);

  const diff = await readGitFileDiff(repo, {
    path: "src/blob.bin",
    staged: true,
  });

  assert.equal(diff.available, false);
  assert.equal(diff.binary, true);
  assert.equal(diff.status, "A");
  assert.match(diff.error ?? "", /Binary files/);
});

test("readGitCommitFileDiff returns a typed unavailable diff for binary content", async (t) => {
  const repo = createTempGitRepo(t);
  fs.mkdirSync(path.join(repo, "src"), { recursive: true });
  fs.writeFileSync(path.join(repo, "src/blob.bin"), Buffer.from([0, 1, 2, 3]));
  git(repo, ["add", "src/blob.bin"]);
  git(repo, ["commit", "-m", "add binary"]);
  const hash = git(repo, ["rev-parse", "HEAD"]).trim();

  const diff = await readGitCommitFileDiff(repo, {
    hash,
    path: "src/blob.bin",
    status: "A",
  });

  assert.equal(diff.available, false);
  assert.equal(diff.binary, true);
  assert.equal(diff.status, "A");
  assert.equal(diff.modeLabel, "commit");
  assert.match(diff.error ?? "", /Binary files/);
});

test("readGitCommitFileDiff returns unavailable when commit files cannot be read", async (t) => {
  const repo = createTempGitRepo(t);
  writeRepoFile(repo, "src/app.ts", "export const value = 1;\n");
  git(repo, ["add", "src/app.ts"]);
  git(repo, ["commit", "-m", "initial"]);

  const diff = await readGitCommitFileDiff(repo, {
    hash: "abcdef1",
    path: "src/app.ts",
    originalPath: "src/old-app.ts",
  });

  assert.equal(diff.available, false);
  assert.equal(diff.root, fs.realpathSync(repo));
  assert.equal(diff.path, "src/app.ts");
  assert.equal(diff.originalPath, "src/old-app.ts");
  assert.equal(diff.staged, false);
  assert.match(diff.error ?? "", /Failed to read commit files/);
});

test("readGitCommitFileDiff handles added and deleted files in a commit", async (t) => {
  const repo = createTempGitRepo(t);
  writeRepoFile(repo, "src/delete-me.ts", "delete me\n");
  git(repo, ["add", "src/delete-me.ts"]);
  git(repo, ["commit", "-m", "initial"]);
  writeRepoFile(repo, "src/added.ts", "new file\n");
  git(repo, ["rm", "src/delete-me.ts"]);
  git(repo, ["add", "src/added.ts"]);
  git(repo, ["commit", "-m", "change files"]);
  const hash = git(repo, ["rev-parse", "HEAD"]).trim();

  const added = await readGitCommitFileDiff(repo, {
    hash,
    path: "src/added.ts",
  });
  const deleted = await readGitCommitFileDiff(repo, {
    hash,
    path: "src/delete-me.ts",
  });

  assert.equal(added.available, true);
  assert.equal(added.status, "A");
  assert.equal(added.oldContent, "");
  assert.equal(added.newContent, "new file\n");
  assert.equal(added.oldLabel, `${hash.slice(0, 7)}^`);
  assert.equal(added.newLabel, hash.slice(0, 7));
  assert.equal(deleted.available, true);
  assert.equal(deleted.status, "D");
  assert.equal(deleted.oldContent, "delete me\n");
  assert.equal(deleted.newContent, "");
});

function createTempGitRepo(t) {
  requireGit(t);
  const repo = fs.mkdtempSync(path.join(os.tmpdir(), "morpheus-git-panel-"));
  t.after(() => {
    fs.rmSync(repo, { force: true, recursive: true });
  });
  git(repo, ["init"]);
  git(repo, ["config", "user.email", "test@example.com"]);
  git(repo, ["config", "user.name", "Test User"]);
  return repo;
}

function requireGit(t) {
  try {
    execFileSync("git", ["--version"], { stdio: "ignore" });
  } catch {
    t.skip("git is required for readGitFileDiff integration coverage");
  }
}

function writeRepoFile(repo, relativePath, content) {
  const target = path.join(repo, relativePath);
  fs.mkdirSync(path.dirname(target), { recursive: true });
  fs.writeFileSync(target, content);
}

function git(repo, args) {
  return execFileSync("git", args, {
    cwd: repo,
    encoding: "utf8",
    env: {
      ...process.env,
      GIT_AUTHOR_DATE: "2026-01-01T00:00:00Z",
      GIT_COMMITTER_DATE: "2026-01-01T00:00:00Z",
    },
  });
}
