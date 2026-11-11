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
  assert.deepEqual(plan.args, args.slice(1));
  assert.equal(plan.env.RUSTC, "/tools/nightly/rustc");
  assert.equal(plan.env.RUSTDOC, "/tools/nightly/rustdoc");
  assert.deepEqual(args, ["+nightly", "build", "--manifest-path", "a b/Cargo.toml", "-p", "clean"]);
});

test("trial preserves metadata/version options and explicit compiler overrides", () => {
  for (const args of [["metadata", "--no-deps"], ["--version"], ["+stable", "-Vv"]]) {
    const plan = cargoTrialPlan(args, { RUSTC: "/custom/rustc", RUSTDOC: "/custom/rustdoc" }, "/user", rustup);
    assert.deepEqual(plan.args, args.filter((a) => !a.startsWith("+")));
    assert.equal(plan.env.RUSTC, "/custom/rustc");
  }
});

test("only the dangerous clean subcommand is rejected before launching rustup", () => {
  for (const args of [["clean"], ["-v", "clean"], ["--config", "build.jobs=2", "clean"], ["+stable", "clean", "-p", "app-server"]]) {
    assert.throws(() => cargoTrialPlan(args, {}, "/user", () => { throw new Error("must not execute"); }), /without build locks/);
  }
  assert.equal(cargoTrialPlan(["build", "-p", "clean"], {}, "/user", rustup).args[0], "build");
  assert.throws(() => cargoTrialPlan(["build"], {}, "/user", () => ({ status: 1, stderr: "missing toolchain" })), /missing toolchain/);
});
