"""Focused regression checks; no Bazel, Rust compiler or Rust test process."""

import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location(
    "fixture_lint_targets", ROOT / "scripts/fixture_lint_targets.py"
)
mapping = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mapping)


class MappingTests(unittest.TestCase):
    def test_source_audited_inventory(self):
        self.assertEqual(len(mapping.TEST_BIN_ROOTS), 30)
        self.assertEqual(len(mapping.LIBRARY_ROOTS), 3)
        self.assertEqual(
            mapping.TEST_BIN_ROOTS[
                "//codex-rs/memory-service:service-unit-tests-bin"
            ],
            "//codex-rs/memory-service:service-unit-tests",
        )

    def test_unknown_fixture_test_is_retained_and_rejected(self):
        unknown = "//codex-rs/login:hand-written-manual-test"
        targets, errors = mapping.map_targets([unknown])
        self.assertEqual(targets, [unknown])
        self.assertEqual(errors, [unknown])

    def test_unrelated_manual_test_is_unchanged(self):
        target = "//codex-rs/other:custom-bin"
        self.assertEqual(mapping.map_targets([target]), ([target], []))

    def test_windows_libraries_do_not_add_unit_tests(self):
        inputs = [*mapping.LIBRARY_ROOTS, mapping.CORE_ALIAS, "//other:library"]
        targets, errors = mapping.map_targets(inputs, libraries=True)
        self.assertFalse(errors)
        self.assertEqual(set(targets), {*mapping.LIBRARY_ROOTS.values(), "//other:library"})
        self.assertFalse(any("unit-tests" in target for target in targets))

    def test_real_list_scripts_keep_platform_filters(self):
        inventory = [
            "//codex-rs/app-server:app-server-unit-tests-bin",
            "//codex-rs/app-server:app-server-all-test-bin",
            "//codex-rs/app-server:app-server-all-test-windows-cross-bin",
            "//codex-rs/login:login-all-test-bin",
        ]
        with tempfile.TemporaryDirectory() as directory:
            temp = Path(directory)
            for name in [
                "scripts/list-bazel-clippy-targets.sh",
                "tools/argument-comment-lint/list-bazel-targets.sh",
                "scripts/fixture_lint_targets.py",
            ]:
                destination = temp / name
                destination.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(ROOT / name, destination)
            query = temp / ".github/scripts/run-bazel-query-ci.sh"
            query.parent.mkdir(parents=True)
            query.write_text('#!/bin/sh\nprintf "%s\\n" "$FIXTURE_QUERY_LABELS"\n')
            query.chmod(0o755)
            cases = [
                ("scripts/list-bazel-clippy-targets.sh", "Linux", [], False, True),
                ("scripts/list-bazel-clippy-targets.sh", "Windows",
                 ["--windows-cross-compile"], True, False),
                ("tools/argument-comment-lint/list-bazel-targets.sh", "Linux", [], False, True),
            ]
            for script, platform, args, has_cross, has_native in cases:
                env = dict(os.environ, RUNNER_OS=platform,
                           FIXTURE_QUERY_LABELS="\n".join(inventory))
                result = subprocess.run(
                    ["bash", str(temp / script), *args], cwd=temp,
                    env=env, capture_output=True, text=True, check=True,
                )
                labels = result.stdout.splitlines()
                self.assertEqual(
                    "//codex-rs/app-server:app-server-all-test-windows-cross" in labels,
                    has_cross,
                )
                self.assertEqual(
                    "//codex-rs/app-server:app-server-all-test" in labels,
                    has_native,
                )
                self.assertIn("//codex-rs/app-server:app-server-unit-tests", labels)
                for original, anchor in mapping.LIBRARY_ROOTS.items():
                    self.assertIn("-" + original, labels)
                    self.assertIn(anchor, labels)
                self.assertIn("-" + mapping.CORE_ALIAS, labels)


class LauncherTests(unittest.TestCase):
    def run_launcher(self, passthrough, args, **overrides):
        with tempfile.TemporaryDirectory() as directory:
            temp = Path(directory)
            marker = temp / "codex-rs/utils/cargo-bin/repo_root.marker"
            marker.parent.mkdir(parents=True)
            marker.touch()
            probe = temp / "probe"
            probe.write_text(
                "#!/usr/bin/env python3\n"
                "import json,os,sys\n"
                "with open(os.environ['CAPTURE'],'a') as f:\n"
                " f.write(json.dumps({'args':sys.argv[1:],'cwd':os.getcwd(),"
                "'cargo':os.environ.get('CARGO_BIN_EXE_probe'),"
                "'coverage':os.environ.get('RUST_LLVM_COV'),"
                "'insta':os.environ.get('INSTA_WORKSPACE_ROOT')})+'\\n')\n"
                "if '--list' in sys.argv:\n"
                " print('keep: test\\nsuite::skip: test')\n"
                " sys.exit(0)\n"
                "sys.exit(int(os.environ.get('PROBE_EXIT','0')))\n"
            )
            probe.chmod(0o755)
            template = (ROOT / "workspace_root_test_launcher.sh.tpl").read_text()
            substitutions = {
                "__TEST_BIN__": "probe",
                "__WORKSPACE_ROOT_MARKER__": "codex-rs/utils/cargo-bin/repo_root.marker",
                "__RUNFILE_ENV_EXPORTS__": "",
                "__WORKSPACE_ROOT_SETUP__": "",
                "__PASSTHROUGH__": 'exec_test_bin "$@"\n\n' if passthrough else "",
            }
            for key, value in substitutions.items():
                template = template.replace(key, value)
            launcher = temp / "launcher"
            launcher.write_text(template)
            capture = temp / "capture.jsonl"
            env = {k: v for k, v in os.environ.items()
                   if not k.startswith(("TEST", "RULES_RUST_TEST", "INSTA", "RUNFILES", "CODEX_BAZEL_TEST"))}
            env.update(RUNFILES_DIR=str(temp), CAPTURE=str(capture),
                       CARGO_BIN_EXE_probe="logical/probe", RUST_LLVM_COV="coverage/probe")
            env.update(overrides)
            result = subprocess.run(["bash", str(launcher), *args], cwd=temp,
                                    env=env, capture_output=True, text=True)
            calls = [json.loads(line) for line in capture.read_text().splitlines()]
            return result, calls, str(temp.resolve())

    def test_native_passthrough_preserves_argv_env_cwd_exit_without_enumeration(self):
        args = ["one argument", "*", '"quoted"', "--exact"]
        result, calls, cwd = self.run_launcher(
            True, args, PROBE_EXIT="17", TESTBRIDGE_TEST_ONLY="other",
            CODEX_BAZEL_TEST_SKIP_FILTERS="suite::skip", TEST_TOTAL_SHARDS="2",
            TEST_SHARD_INDEX="0",
        )
        self.assertEqual(result.returncode, 17)
        self.assertEqual(len(calls), 1)
        self.assertEqual(calls[0], {
            "args": args, "cwd": cwd, "cargo": "logical/probe",
            "coverage": "coverage/probe", "insta": None,
        })

    def test_native_passthrough_does_not_add_testbridge_filter(self):
        result, calls, _ = self.run_launcher(True, [], TESTBRIDGE_TEST_ONLY="other")
        self.assertEqual(result.returncode, 0)
        self.assertEqual([call["args"] for call in calls], [[]])

    def test_legacy_skip_filter_still_enumerates_and_filters(self):
        result, calls, _ = self.run_launcher(
            False, [], CODEX_BAZEL_TEST_SKIP_FILTERS="suite::skip"
        )
        self.assertEqual(result.returncode, 0)
        self.assertEqual(calls[0]["args"], ["--list", "--format", "terse"])
        self.assertEqual(calls[1]["args"], ["keep", "--exact"])

    def test_legacy_sharding_still_selects_a_partition(self):
        result, calls, _ = self.run_launcher(
            False, [], TEST_TOTAL_SHARDS="1", TEST_SHARD_INDEX="0"
        )
        self.assertEqual(result.returncode, 0)
        self.assertEqual(calls[0]["args"], ["--list", "--format", "terse"])
        self.assertEqual(calls[1]["args"], ["keep", "suite::skip", "--exact"])


if __name__ == "__main__":
    unittest.main()
