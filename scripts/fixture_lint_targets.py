#!/usr/bin/env python3
"""Map the finite fixture lint inventory to configuration-owning roots.

Keep discovery and platform filtering in the existing callers. This table is the
source-audited test_bin relationship, not a suffix-based rewrite of arbitrary
manual Rust tests.
"""

import argparse
import sys

UNIT_ROOTS = (
    ("core-test-support", "common"),
    ("approval-service", "approval-service"),
    ("git-info", "git-info"),
    ("login", "login"),
    ("realtime", "realtime"),
    ("thread-service", "thread-service"),
    ("turn-metadata", "turn-metadata"),
    ("app-server", "app-server"),
    ("memory-service", "service"),
    ("app-server/tests/common", "common"),
    ("tui", "tui"),
    ("exec", "exec"),
    ("mcp-server", "mcp-server"),
    ("mcp-server/tests/common", "common"),
)

# Native integration roots: two existing sharded pairs and six fixture opt-ins.
INTEGRATION_ROOTS = (
    ("login", "login-all-test"),
    ("app-server", "app-server-all-test"),
    ("tui", "tui-all-test"),
    ("tui", "tui-manager_dependency_regression-test"),
    ("tui", "tui-test_backend-test"),
    ("exec", "exec-all-test"),
    ("exec", "exec-event_processor_with_json_output-test"),
    ("mcp-server", "mcp-server-all-test"),
)


def label(package, target):
    return f"//codex-rs/{package}:{target}"


TEST_BIN_ROOTS = {
    label(package, name + "-unit-tests-bin"): label(package, name + "-unit-tests")
    for package, name in UNIT_ROOTS
}
for package, name in INTEGRATION_ROOTS:
    TEST_BIN_ROOTS[label(package, name + "-bin")] = label(package, name)
    TEST_BIN_ROOTS[label(package, name + "-windows-cross-bin")] = label(
        package, name + "-windows-cross"
    )

LIBRARY_ROOTS = {
    label(package, "common"): label(package, "common-fixture-lint")
    for package in (
        "core-test-support",
        "app-server/tests/common",
        "mcp-server/tests/common",
    )
}
CORE_ALIAS = label("core-test-support", "core-test-support")
FIXTURE_PACKAGES = {f"//codex-rs/{package}" for package, _ in UNIT_ROOTS}


def map_targets(targets, libraries=False):
    """Return original coverage under fixture roots; preserve unknowns on error."""
    mapped = []
    unknown = []
    for target in targets:
        target = target.strip()
        if not target:
            continue
        if libraries:
            replacement = LIBRARY_ROOTS.get(target)
            if target == CORE_ALIAS:
                replacement = LIBRARY_ROOTS[label("core-test-support", "common")]
        else:
            replacement = TEST_BIN_ROOTS.get(target)
            if replacement is None and target.split(":")[0] in FIXTURE_PACKAGES:
                unknown.append(target)
        mapped.append(replacement or target)
    return list(dict.fromkeys(mapped)), unknown


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--libraries", action="store_true")
    args = parser.parse_args()
    targets, unknown = map_targets(sys.stdin, libraries=args.libraries)
    if not args.libraries:
        # The wildcard must not independently build fixture libraries in N.
        targets = [
            *["-" + target for target in (*LIBRARY_ROOTS, CORE_ALIAS)],
            *targets,
            *LIBRARY_ROOTS.values(),
        ]
    print("\n".join(dict.fromkeys(targets)))
    if unknown:
        print(
            "Unmapped fixture manual Rust tests (retained, migration incomplete): "
            + ", ".join(unknown),
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
