#!/usr/bin/env python3

from __future__ import annotations

from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))

import wrapper_common


class WrapperCommonTest(unittest.TestCase):
    def test_defaults_to_workspace_and_all_targets(self) -> None:
        parsed = wrapper_common.parse_wrapper_args([])
        final_args = wrapper_common.build_final_args(parsed, Path("/repo/codex-rs/Cargo.toml"))

        self.assertEqual(
            final_args,
            [
                "--manifest-path",
                "/repo/codex-rs/Cargo.toml",
                "--workspace",
                "--no-deps",
                "--",
                "--all-targets",
            ],
        )

    def test_forwarded_cargo_args_keep_single_separator(self) -> None:
        parsed = wrapper_common.parse_wrapper_args(["-p", "app-server", "--", "--tests"])
        final_args = wrapper_common.build_final_args(parsed, Path("/repo/codex-rs/Cargo.toml"))

        self.assertEqual(
            final_args,
            [
                "--manifest-path",
                "/repo/codex-rs/Cargo.toml",
                "--no-deps",
                "-p",
                "app-server",
                "--",
                "--tests",
            ],
        )

    def test_fix_does_not_add_all_targets(self) -> None:
        parsed = wrapper_common.parse_wrapper_args(["--fix", "-p", "app-server"])
        final_args = wrapper_common.build_final_args(parsed, Path("/repo/codex-rs/Cargo.toml"))

        self.assertEqual(
            final_args,
            [
                "--manifest-path",
                "/repo/codex-rs/Cargo.toml",
                "--no-deps",
                "--fix",
                "-p",
                "app-server",
            ],
        )

    def test_explicit_manifest_and_workspace_are_preserved(self) -> None:
        parsed = wrapper_common.parse_wrapper_args(
            [
                "--manifest-path",
                "/tmp/custom/Cargo.toml",
                "--workspace",
                "--no-deps",
                "--",
                "--bins",
            ]
        )
        final_args = wrapper_common.build_final_args(parsed, Path("/repo/codex-rs/Cargo.toml"))

        self.assertEqual(
            final_args,
            [
                "--manifest-path",
                "/tmp/custom/Cargo.toml",
                "--workspace",
                "--no-deps",
                "--",
                "--bins",
            ],
        )

    def test_explicit_package_manifest_does_not_force_workspace(self) -> None:
        parsed = wrapper_common.parse_wrapper_args(
            [
                "--manifest-path",
                "/tmp/custom/Cargo.toml",
            ]
        )
        final_args = wrapper_common.build_final_args(parsed, Path("/repo/codex-rs/Cargo.toml"))

        self.assertEqual(
            final_args,
            [
                "--no-deps",
                "--manifest-path",
                "/tmp/custom/Cargo.toml",
                "--",
                "--all-targets",
            ],
        )

    def test_default_lint_env_promotes_both_strict_lints(self) -> None:
        env: dict[str, str] = {}

        wrapper_common.set_default_lint_env(env)

        self.assertEqual(
            env["DYLINT_RUSTFLAGS"],
            "-D argument-comment-mismatch "
            "-D uncommented-anonymous-literal-argument "
            "-A unknown_lints",
        )
        self.assertEqual(env["CARGO_INCREMENTAL"], "0")

    def test_empty_lib_flag_is_not_a_library_selection(self) -> None:
        for argv in (["--lib="], ["--lib-path="]):
            parsed = wrapper_common.parse_wrapper_args(argv)
            self.assertFalse(parsed.has_library_selection, argv)

    def test_non_empty_lib_flag_is_a_library_selection(self) -> None:
        for argv in (["--lib", "x"], ["--lib=x"], ["--lib-path", "/tmp/lib.so"], ["--lib-path=/tmp/lib.so"]):
            parsed = wrapper_common.parse_wrapper_args(argv)
            self.assertTrue(parsed.has_library_selection, argv)

    def test_normalize_packaged_library_registers_temp_dir_cleanup(self) -> None:
        with tempfile.TemporaryDirectory() as root:
            package = Path(root)
            (package / "bin").mkdir()
            (package / "lib").mkdir()
            library = package / "lib" / "libargument_comment_lint@nightly-2025-09-18-aarch64-apple-darwin.dylib"
            library.write_bytes(b"dylib")
            entrypoint = package / "bin" / "argument-comment-lint"

            registered: list = []
            original_register = wrapper_common.atexit.register
            wrapper_common.atexit.register = registered.append
            try:
                normalized = wrapper_common.normalize_packaged_library(entrypoint)
            finally:
                wrapper_common.atexit.register = original_register

            self.assertEqual(normalized.name, "libargument_comment_lint@nightly-2025-09-18.dylib")
            self.assertTrue(normalized.is_file())
            self.assertEqual(len(registered), 1)
            registered[0]()
            self.assertFalse(normalized.parent.exists())


if __name__ == "__main__":
    unittest.main()
