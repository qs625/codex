#!/usr/bin/env node
"use strict";

const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

// Pinned local trial. Installation copies this file to the user's cargo/bin/cargo.
function cargoTrialPlan(args, env = process.env, home = os.homedir(), run = spawnSync) {
  const forwarded = [...args];
  const childEnv = { ...env };
  if (forwarded[0]?.startsWith("+")) {
    childEnv.RUSTUP_TOOLCHAIN = forwarded.shift().slice(1);
  }
  // Parse only Cargo's leading global options to identify the subcommand.
  let command;
  for (let i = 0; i < forwarded.length; i++) {
    const arg = forwarded[i];
    if (arg === "--") break;
    if (["--config", "--color", "--explain", "-Z", "-C"].includes(arg)) { i++; continue; }
    if (arg.startsWith("-")) continue;
    command = arg;
    break;
  }
  if (command === "clean") {
    throw new Error("Fork Cargo clean removes shared worktree caches without build locks. Use ~/.cargo/bin/cargo clean only for an idle checkout's local output; never point it at the shared root.");
  }
  if (["build", "metadata", "test"].includes(command)) {
    const separator = forwarded.indexOf("--");
    forwarded.splice(separator === -1 ? forwarded.length : separator, 0, "--config", "build.gc.enabled=false");
  }
  const rustup = path.join(home, ".cargo/bin/rustup");
  for (const [key, tool] of [["RUSTC", "rustc"], ["RUSTDOC", "rustdoc"]]) {
    if (childEnv[key]) continue;
    const result = run(rustup, ["which", tool], { env: childEnv, encoding: "utf8" });
    if (result.error || result.status !== 0) throw new Error(result.stderr?.trim() || `rustup could not resolve ${tool}`);
    childEnv[key] = result.stdout.trim();
  }
  return {
    command: path.join(home, ".local/share/morpheus/cargo/v0.102.0-9/cargo"),
    args: forwarded,
    env: childEnv,
  };
}

if (require.main === module) {
  try {
    const plan = cargoTrialPlan(process.argv.slice(2));
    const result = spawnSync(plan.command, plan.args, { env: plan.env, stdio: "inherit" });
    if (result.error) throw result.error;
    process.exitCode = result.status ?? 1;
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}

module.exports = { cargoTrialPlan };
