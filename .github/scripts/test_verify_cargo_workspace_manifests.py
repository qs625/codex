"""Regression coverage for naming policy and the unchanged manifest safeguards."""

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

    def errors(self, path, internal_names=()):
        return policy.manifest_errors(path, set(internal_names), set(), set(), set())

    def test_ordinary_names_and_complete_diagnostic(self):
        for name in ("widget", "codex-widget"):
            with self.subTest(name=name):
                self.assertEqual(self.errors(self.manifest("widget", name)), [])
        for name in ("unrelated", "codex-codex-widget"):
            with self.subTest(name=name):
                self.assertEqual(
                    self.errors(self.manifest("widget", name)),
                    [
                        "set `[package].name` to `codex-widget` or `widget` "
                        f"(found `{name}`)"
                    ],
                )

    def test_prefixed_directory_cannot_gain_another_prefix(self):
        self.assertEqual(self.errors(self.manifest("codex-widget", "codex-widget")), [])
        for name in ("widget", "codex-codex-widget"):
            self.assertEqual(len(self.errors(self.manifest("codex-widget", name))), 1)

    def test_semantic_and_existing_exceptions_are_single_valued(self):
        mappings = {
            "client-identity": "transport-client-identity",
            "client-types": "transport-client-types",
            "config": "config-service",
            "core-test-support": "core_test_support",
            "windows-sandbox-rs": "codex-windows-sandbox",
        }
        for directory, expected in mappings.items():
            with self.subTest(directory=directory):
                self.assertEqual(self.errors(self.manifest(directory, expected)), [])
                for wrong in (directory, f"codex-{directory}"):
                    self.assertEqual(
                        len(self.errors(self.manifest(directory, wrong))), 1
                    )

    def test_utils_and_nested_naming_boundary(self):
        self.assertEqual(self.errors(self.manifest("utils/widget", "codex-utils-widget")), [])
        self.assertEqual(len(self.errors(self.manifest("utils/widget", "widget"))), 1)
        self.assertEqual(self.errors(self.manifest("utils/path-utils", "codex-utils-path")), [])
        self.assertEqual(
            len(self.errors(self.manifest("utils/path-utils", "codex-utils-path-utils"))), 1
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

    def test_feature_optional_alias_path_and_target_guards(self):
        path = self.manifest(
            "widget",
            "widget",
            """
[features]
test-support = []
[dependencies]
external = { version = "1", optional = true, features = ["serde"] }
alias = { package = "internal-package", version = "1", features = ["support"] }
local = { path = "../peer", default-features = false }
[target.'cfg(windows)'.build-dependencies]
target-alias = { package = "internal-package", version = "1", features = ["windows"] }
[dev-dependencies]
dev-alias = { package = "internal-package", version = "1", features = ["test"] }
""",
        )
        self.assertEqual(
            self.errors(path, ("internal-package",)),
            [
                "remove `[features]`; new workspace crate features are not allowed",
                "remove `optional = true` from `[dependencies].external`; new optional "
                "dependencies are not allowed because they create crate features",
                "remove `features = [...]` from workspace dependency "
                "`[dependencies].alias`; new workspace crate feature activations are not allowed",
                "remove `default-features = false` from workspace dependency "
                "`[dependencies].local`; new workspace crate feature toggles are not allowed",
                "remove `features = [...]` from workspace dependency "
                "`[dev-dependencies].dev-alias`; new workspace crate feature activations are not allowed",
                "remove `features = [...]` from workspace dependency "
                "`[target.cfg(windows).build-dependencies].target-alias`; "
                "new workspace crate feature activations are not allowed",
            ],
        )

    def test_exact_feature_exception_and_stale_detection_through_main(self):
        (self.cargo / "Cargo.toml").write_text("[workspace]\n")
        path = self.manifest(
            "code-mode", "codex-code-mode",
            '\n[features]\nsandbox = ["v8/v8_enable_sandbox"]\n',
        )
        exceptions = {
            "codex-rs/code-mode/Cargo.toml": {"sandbox": ("v8/v8_enable_sandbox",)}
        }
        with patch.object(policy, "MANIFEST_FEATURE_EXCEPTIONS", exceptions):
            self.assertEqual(policy.main(), 0)
            path.write_text(path.read_text().replace("v8_enable_sandbox", "wrong"))
            with contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(policy.main(), 1)
            self.assertIn("limit `[features]` to the existing exception list", output.getvalue())
            self.manifest("code-mode", "codex-code-mode")
            with contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(policy.main(), 1)
            self.assertIn("remove the stale `[features]` exception", output.getvalue())

    def test_optional_and_internal_exception_lifecycle(self):
        path = self.manifest(
            "widget", "widget",
            '\n[dependencies]\npeer = { path = "../peer", optional = true, features = ["support"] }\n',
        )
        key = ("codex-rs/widget/Cargo.toml", "dependencies", "peer")
        with (
            patch.object(policy, "OPTIONAL_DEPENDENCY_EXCEPTIONS", {key}),
            patch.object(policy, "INTERNAL_DEPENDENCY_FEATURE_EXCEPTIONS", {key: ("support",)}),
        ):
            used_optional, used_internal = set(), set()
            self.assertEqual(
                policy.manifest_errors(path, set(), set(), used_optional, used_internal), []
            )
            self.assertEqual(used_optional, {key})
            self.assertEqual(used_internal, {key})
            path.write_text(path.read_text().replace('["support"]', '["wrong"]'))
            self.assertIn("limit workspace dependency features", self.errors(path)[0])
            failures = {}
            with patch.object(policy, "MANIFEST_FEATURE_EXCEPTIONS", {}):
                policy.add_unused_exception_errors(failures, set(), set(), set())
            self.assertEqual(len(failures["codex-rs/widget/Cargo.toml"]), 2)


if __name__ == "__main__":
    unittest.main()
