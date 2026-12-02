"""Regression coverage for naming policy, workspace metadata, and lints."""

import contextlib
import importlib.util
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


SPEC = importlib.util.spec_from_file_location(
    "manifest_policy", Path(__file__).with_name("verify_cargo_workspace_manifests.py")
)
policy = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(policy)


class ManifestPolicyTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name).resolve()
        self.cargo = self.root / "codex-rs"
        self.cargo.mkdir()
        self.enterContext(patch.object(policy, "ROOT", self.root))
        self.enterContext(patch.object(policy, "CARGO_RS_ROOT", self.cargo))

    def manifest(self, directory, name, extra="", settings=None):
        path = self.cargo / directory / "Cargo.toml"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(
            f'[package]\nname = "{name}"\n'
            + (
                "version.workspace = true\nedition.workspace = true\n"
                "license.workspace = true\n[lints]\nworkspace = true\n"
                if settings is None
                else settings
            )
            + extra
        )
        return path

    def errors(self, path):
        return policy.manifest_errors(path)

    def test_top_level_name_must_match_directory(self):
        for directory in ("widget", "codex-widget"):
            with self.subTest(directory=directory):
                self.assertEqual(self.errors(self.manifest(directory, directory)), [])
        for name in ("unrelated", "codex-codex-widget"):
            with self.subTest(name=name):
                self.assertEqual(
                    self.errors(self.manifest("widget", name)),
                    [
                        "set `[package].name` to `widget` "
                        f"(found `{name}`)"
                    ],
                )

    def test_semantic_and_existing_exceptions_are_single_valued(self):
        mappings = {
            "client-identity": "transport-client-identity",
            "client-types": "transport-client-types",
            "codex-backend-openapi-models": "backend-openapi-models",
            "codex-experimental-api-macros": "experimental-api-macros",
            "config": "config-service",
            "core-test-support": "core_test_support",
            "windows-sandbox-rs": "windows-sandbox",
        }
        for directory, expected in mappings.items():
            with self.subTest(directory=directory):
                self.assertEqual(self.errors(self.manifest(directory, expected)), [])
                for wrong in (directory, f"codex-{directory}"):
                    self.assertEqual(
                        len(self.errors(self.manifest(directory, wrong))), 1
                    )

    def test_utils_and_nested_naming_boundary(self):
        self.assertEqual(self.errors(self.manifest("utils/widget", "utils-widget")), [])
        self.assertEqual(len(self.errors(self.manifest("utils/widget", "widget"))), 1)
        self.assertEqual(self.errors(self.manifest("utils/path-utils", "utils-path")), [])
        self.assertEqual(
            len(self.errors(self.manifest("utils/path-utils", "utils-path-utils"))), 1
        )
        self.assertEqual(self.errors(self.manifest("widget/tests/common", "arbitrary")), [])

    def test_metadata_and_lints_are_still_required(self):
        errors = self.errors(
            self.manifest("widget", "widget", settings='version = "1"\n')
        )
        self.assertEqual(
            errors,
            [
                "set `version.workspace = true` in `[package]`",
                "set `edition.workspace = true` in `[package]`",
                "set `license.workspace = true` in `[package]`",
                "add `[lints]` with `workspace = true`",
            ],
        )

    def test_features_and_optional_dependencies_are_allowed(self):
        path = self.manifest(
            "widget",
            "widget",
            """
[features]
default = []
test-support = ["dep:optional-dep"]
[dependencies]
optional-dep = { workspace = true, optional = true }
peer = { path = "../peer", features = ["support"], default-features = false }
""",
        )
        self.assertEqual(self.errors(path), [])

    def test_injected_naming_violation_fails_main(self):
        (self.cargo / "Cargo.toml").write_text("[workspace]\n")
        self.manifest("widget", "widget")
        self.assertEqual(policy.main(), 0)

        bad = self.manifest("widget", "renamed-widget")
        with contextlib.redirect_stdout(io.StringIO()) as output:
            self.assertEqual(policy.main(), 1)
        self.assertIn("set `[package].name` to `widget`", output.getvalue())

        bad.unlink()
        self.manifest("widget", "widget")
        self.assertEqual(policy.main(), 0)


if __name__ == "__main__":
    unittest.main()
