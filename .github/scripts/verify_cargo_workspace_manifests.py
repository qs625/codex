#!/usr/bin/env python3

"""Verify that codex-rs Cargo manifests follow workspace manifest policy.

Checks:
- Crates inherit `[workspace.package]` metadata.
- Crates opt into `[lints] workspace = true`.
- Crate names follow the codex-rs directory naming conventions.

Workspace crate features, optional dependencies, and workspace dependency
feature activations are allowed here: this workspace relies on them for both
Cargo and Bazel builds.

Name checks only cover `codex-rs/<crate>/Cargo.toml` and
`codex-rs/utils/<crate>/Cargo.toml`; crates nested elsewhere (e.g. `ext/*`) are
not constrained by the name policy, though the metadata and `[lints]` checks
still apply to every manifest.
"""

from __future__ import annotations

import sys
import tomllib
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
CARGO_RS_ROOT = ROOT / "codex-rs"
WORKSPACE_PACKAGE_FIELDS = ("version", "edition", "license")
TOP_LEVEL_NAME_EXCEPTIONS = {
    "client-identity": "transport-client-identity",
    "client-types": "transport-client-types",
    "codex-backend-openapi-models": "backend-openapi-models",
    "codex-experimental-api-macros": "experimental-api-macros",
    "config": "config-service",
    "core-test-support": "core_test_support",
    "windows-sandbox-rs": "windows-sandbox",
}
UTILITY_NAME_EXCEPTIONS = {
    "path-utils": "utils-path",
}


def main() -> int:
    failures_by_path: dict[str, list[str]] = {}

    for path in manifests_to_verify():
        if errors := manifest_errors(path):
            failures_by_path[manifest_key(path)] = errors

    if not failures_by_path:
        return 0

    print(
        "Cargo manifests under codex-rs must inherit workspace package metadata, "
        "opt into workspace lints, and follow the directory naming conventions."
    )
    print(
        "Cargo only applies `codex-rs/Cargo.toml` `[workspace.lints.clippy]` "
        "entries to a crate when that crate declares:"
    )
    print()
    print("[lints]")
    print("workspace = true")
    print()
    print(
        "Without that opt-in, `cargo clippy` can miss violations that Bazel clippy "
        "catches."
    )
    print()
    print(
        "Package-name checks apply to `codex-rs/<crate>/Cargo.toml` and "
        "`codex-rs/utils/<crate>/Cargo.toml`."
    )
    print()
    for path in sorted(failures_by_path):
        errors = failures_by_path[path]
        print(f"{path}:")
        for error in errors:
            print(f"  - {error}")

    return 1


def manifest_errors(path: Path) -> list[str]:
    manifest = load_manifest(path)
    package = manifest.get("package")
    if not isinstance(package, dict) and path != CARGO_RS_ROOT / "Cargo.toml":
        return []

    errors = []
    if isinstance(package, dict):
        for field in WORKSPACE_PACKAGE_FIELDS:
            if not is_workspace_reference(package.get(field)):
                errors.append(f"set `{field}.workspace = true` in `[package]`")

        lints = manifest.get("lints")
        if not (isinstance(lints, dict) and lints.get("workspace") is True):
            errors.append("add `[lints]` with `workspace = true`")

        expected_names = expected_package_names(path)
        if expected_names is not None:
            actual_name = package.get("name")
            if actual_name not in expected_names:
                allowed = " or ".join(f"`{name}`" for name in expected_names)
                errors.append(
                    f"set `[package].name` to {allowed} (found `{actual_name}`)"
                )

    return errors


def expected_package_names(path: Path) -> tuple[str, ...] | None:
    parts = path.relative_to(CARGO_RS_ROOT).parts
    if len(parts) == 2 and parts[1] == "Cargo.toml":
        directory = parts[0]
        return (TOP_LEVEL_NAME_EXCEPTIONS.get(directory, directory),)
    if len(parts) == 3 and parts[0] == "utils" and parts[2] == "Cargo.toml":
        directory = parts[1]
        return (UTILITY_NAME_EXCEPTIONS.get(directory, f"utils-{directory}"),)
    return None


def is_workspace_reference(value: object) -> bool:
    return isinstance(value, dict) and value.get("workspace") is True


def manifest_key(path: Path) -> str:
    return str(path.relative_to(ROOT))


def load_manifest(path: Path) -> dict:
    return tomllib.loads(path.read_text())


def cargo_manifests() -> list[Path]:
    return sorted(
        path
        for path in CARGO_RS_ROOT.rglob("Cargo.toml")
        if path != CARGO_RS_ROOT / "Cargo.toml"
    )


def manifests_to_verify() -> list[Path]:
    return [CARGO_RS_ROOT / "Cargo.toml", *cargo_manifests()]


if __name__ == "__main__":
    sys.exit(main())
