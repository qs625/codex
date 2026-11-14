const test = require("node:test");
const assert = require("node:assert/strict");
const { cargoTrialPlan } = require("./cargo-trial.cjs");

function rustup(command, args, options) {
  assert.equal(command, "/user/.cargo/bin/rustup");
  return { status: 0, stdout: `/tools/${options.env.RUSTUP_TOOLCHAIN || "default"}/${args[1]}\n` };
}

test("trial selects +toolchain compiler and preserves Cargo arguments", () => {
  const args = ["+nightly", "build", "--manifest-path", "a b/Cargo.toml", "-p", "clean"];
  const plan = cargoTrialPlan(args, {}, "/user", rustup);
  assert.equal(plan.command, "/user/.local/share/morpheus/cargo/v0.102.0-9/cargo");
  assert.deepEqual(plan.args, [...args.slice(1), "--config", "build.gc.enabled=false"]);
  assert.equal(plan.env.RUSTC, "/tools/nightly/rustc");
  assert.equal(plan.env.RUSTDOC, "/tools/nightly/rustdoc");
  assert.deepEqual(args, ["+nightly", "build", "--manifest-path", "a b/Cargo.toml", "-p", "clean"]);
});

test("trial preserves metadata/version options and explicit compiler overrides", () => {
  for (const args of [["metadata", "--no-deps"], ["--version"], ["+stable", "-Vv"]]) {
    const plan = cargoTrialPlan(args, { RUSTC: "/custom/rustc", RUSTDOC: "/custom/rustdoc" }, "/user", rustup);
    const forwarded = args.filter((a) => !a.startsWith("+"));
    assert.deepEqual(plan.args, args[0] === "metadata" ? [...forwarded, "--config", "build.gc.enabled=false"] : forwarded);
    assert.equal(plan.env.RUSTC, "/custom/rustc");
    assert.equal(plan.env.RUSTDOC, "/custom/rustdoc");
  }
});

test("only the dangerous clean subcommand is rejected before launching rustup", () => {
  for (const args of [["clean"], ["-v", "clean"], ["--config", "build.jobs=2", "clean"], ["+stable", "clean", "-p", "app-server"]]) {
    assert.throws(() => cargoTrialPlan(args, {}, "/user", () => { throw new Error("must not execute"); }), /without build locks/);
  }
  assert.equal(cargoTrialPlan(["build", "-p", "clean"], {}, "/user", rustup).args[0], "build");
  assert.throws(() => cargoTrialPlan(["build"], {}, "/user", () => ({ status: 1, stderr: "missing toolchain" })), /missing toolchain/);
});

test("selected builtins put the final GC config after caller configs without rewriting them", () => {
  for (const command of ["build", "metadata", "test"]) {
    const args = [
      "--config", "build.jobs=2",
      "--config=build.gc.enabled=true",
      command,
      "--config", "a b/config.toml",
      "--config", 'build.gc."enabled"=true',
      "--config=registries.example.index='https://example.invalid/index'",
    ];
    const original = [...args];
    const plan = cargoTrialPlan(args, {}, "/user", rustup);
    assert.deepEqual(plan.args, [...original, "--config", "build.gc.enabled=false"]);
    assert.deepEqual(args, original);
  }
});

test("test separator and all test program arguments stay untouched", () => {
  const args = ["+stable", "test", "--manifest-path=--", "--config=build.gc.enabled=true", "--", "--config", "build.gc.enabled=true", "clean", "--"];
  const plan = cargoTrialPlan(args, {}, "/user", rustup);
  assert.deepEqual(plan.args, [
    "test", "--manifest-path=--", "--config=build.gc.enabled=true",
    "--config", "build.gc.enabled=false",
    "--", "--config", "build.gc.enabled=true", "clean", "--",
  ]);
  assert.equal(plan.env.RUSTUP_TOOLCHAIN, "stable");
});

test("other commands, aliases, external arguments and no-command options are forwarded unchanged", () => {
  for (const args of [
    ["check", "--config", "build.gc.enabled=true"],
    ["run", "--", "--config", "build.gc.enabled=true"],
    ["fetch"],
    ["custom", "--config", "custom.conf"],
    ["my-alias", "--config=build.gc.enabled=true"],
    ["--version"], ["-Vv"], ["--help"], ["-h"], [],
    ["--", "build"], ["--", "clean"],
  ]) {
    assert.deepEqual(cargoTrialPlan(args, {}, "/user", rustup).args, args);
  }
});

test("compiler resolution only fills missing overrides and leaves the input environment unchanged", () => {
  const env = { RUSTC: "/custom/rustc", RUSTUP_TOOLCHAIN: "stable", OTHER: "preserved" };
  const calls = [];
  const plan = cargoTrialPlan(["+nightly", "build"], env, "/user", (command, args, options) => {
    calls.push(args);
    return rustup(command, args, options);
  });
  assert.deepEqual(calls, [["which", "rustdoc"]]);
  assert.equal(plan.env.RUSTC, "/custom/rustc");
  assert.equal(plan.env.RUSTDOC, "/tools/nightly/rustdoc");
  assert.equal(plan.env.OTHER, "preserved");
  assert.deepEqual(env, { RUSTC: "/custom/rustc", RUSTUP_TOOLCHAIN: "stable", OTHER: "preserved" });
});
