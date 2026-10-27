from __future__ import annotations

import importlib.util
import os
from pathlib import Path
import shutil
import sys
import tempfile
import threading
import unittest


SCRIPT = Path(__file__).with_name("cargo-target-cow.py")
SPEC = importlib.util.spec_from_file_location("cargo_target_cow", SCRIPT)
assert SPEC and SPEC.loader
cow = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(cow)


class CargoTargetCowTest(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        root = Path(self.temp.name).resolve()
        self.canonical = root / "source_workspace"
        self.dev = root / "source_workspace-dev"
        for checkout in (self.canonical, self.dev):
            (checkout / "codex-rs").mkdir(parents=True)
        self.source = self.canonical / "codex-rs" / "target"
        self.source.mkdir()
        (self.source / "CACHEDIR.TAG").write_text("Signature: 8a477f597d28d172789f06886806bc55\n")
        (self.source / "debug").mkdir()
        (self.source / "debug" / "artifact").write_bytes(b"source bytes")
        self.original_canonical = cow.CANONICAL_CHECKOUT
        self.original_devs = cow.DEV_CHECKOUTS
        self.original_validate = cow._validate_source
        cow.CANONICAL_CHECKOUT = self.canonical
        cow.DEV_CHECKOUTS = frozenset({self.dev})
        cow._validate_source = lambda source: None

    def tearDown(self) -> None:
        cow.CANONICAL_CHECKOUT = self.original_canonical
        cow.DEV_CHECKOUTS = self.original_devs
        cow._validate_source = self.original_validate
        self.temp.cleanup()

    @staticmethod
    def clone(_source_fd: int, _staging_fd: int, source: Path, destination: Path) -> None:
        shutil.copytree(source, destination, copy_function=shutil.copy2)

    @staticmethod
    def rename(_staging_fd: int, _destination_fd: int, source: Path, destination: Path) -> None:
        if destination.exists():
            raise cow.HydrationError("destination appeared")
        try:
            source.rename(destination)
        except OSError as error:
            raise cow.HydrationError(f"destination appeared: {error}") from error

    def hydrate(self, **overrides):
        return cow.hydrate(
            str(self.dev),
            clone=overrides.get("clone", self.clone),
            rename=overrides.get("rename", self.rename),
            active_processes=overrides.get("active_processes", lambda _: []),
            open_directory=overrides.get("open_directory", os.open),
            file_status=overrides.get("file_status", os.fstat),
        )

    def test_hydrates_independent_tree(self) -> None:
        source, destination = self.hydrate()
        artifact = destination / "debug" / "artifact"
        self.assertFalse(artifact.is_symlink())
        self.assertNotEqual(source.joinpath("debug/artifact").stat().st_ino, artifact.stat().st_ino)
        artifact.write_bytes(b"changed")
        self.assertEqual((source / "debug" / "artifact").read_bytes(), b"source bytes")
        self.assertTrue((destination / "CACHEDIR.TAG").is_file())

    def test_existing_destination_is_untouched(self) -> None:
        destination = self.dev / "codex-rs" / "target"
        destination.mkdir()
        marker = destination / "keep"
        marker.write_bytes(b"unchanged")
        with self.assertRaisesRegex(cow.HydrationError, "already exists"):
            self.hydrate()
        self.assertEqual(marker.read_bytes(), b"unchanged")

    def test_rejects_missing_tag(self) -> None:
        cow._validate_source = self.original_validate
        (self.source / "CACHEDIR.TAG").unlink()
        with self.assertRaisesRegex(cow.HydrationError, "lacks CACHEDIR.TAG"):
            self.hydrate()

    def test_rejects_missing_source(self) -> None:
        cow._validate_source = self.original_validate
        shutil.rmtree(self.source)
        with self.assertRaisesRegex(cow.HydrationError, "canonical source target is missing"):
            self.hydrate()

    def test_rejects_non_ignored_source(self) -> None:
        cow._validate_source = self.original_validate
        original_run = cow._run
        cow._run = lambda *args, **kwargs: type("Result", (), {"returncode": 1})()
        try:
            with self.assertRaisesRegex(cow.HydrationError, "not Git-ignored"):
                self.hydrate()
        finally:
            cow._run = original_run

    def test_rejects_unknown_self_and_symlink_paths(self) -> None:
        with self.assertRaisesRegex(cow.HydrationError, "not an allowed"):
            cow.hydrate(str(self.canonical))
        with self.assertRaisesRegex(cow.HydrationError, "not an allowed"):
            cow.hydrate(str(Path(self.temp.name) / "unknown"))
        alias = Path(self.temp.name) / "dev-alias"
        alias.symlink_to(self.dev)
        cow.DEV_CHECKOUTS = frozenset({alias})
        with self.assertRaisesRegex(cow.HydrationError, "non-symlink directory"):
            cow.hydrate(str(alias))

    def test_rejects_nested_destination_symlink(self) -> None:
        outside = Path(self.temp.name) / "outside"
        outside.mkdir()
        shutil.rmtree(self.dev / "codex-rs")
        (self.dev / "codex-rs").symlink_to(outside)
        with self.assertRaisesRegex(cow.HydrationError, "non-symlink directory"):
            self.hydrate()
        self.assertEqual(list(outside.iterdir()), [])

    def test_rejects_nested_source_symlink(self) -> None:
        cow._validate_source = self.original_validate
        real_target = Path(self.temp.name) / "outside-source"
        self.source.rename(real_target)
        self.source.symlink_to(real_target)
        with self.assertRaisesRegex(cow.HydrationError, "non-symlink directory"):
            self.hydrate()

    def test_clone_failure_removes_only_temporary_directory(self) -> None:
        def fail_after_partial_clone(_source_fd, _staging_fd, source, destination) -> None:
            destination.mkdir()
            (destination / "partial").write_bytes(b"partial")
            raise cow.HydrationError("injected clone failure")

        with self.assertRaisesRegex(cow.HydrationError, "injected"):
            self.hydrate(clone=fail_after_partial_clone)
        self.assertFalse((self.dev / "codex-rs" / "target").exists())
        self.assertEqual(list((self.dev / "codex-rs").glob(".target-cow-hydrate-*")), [])
        self.assertEqual((self.source / "debug" / "artifact").read_bytes(), b"source bytes")

    def test_clone_unsupported_fails_closed(self) -> None:
        called = False

        def unsupported(_source_fd, _staging_fd, source, destination) -> None:
            nonlocal called
            called = True
            raise cow.HydrationError("clonefile failed without fallback")

        with self.assertRaisesRegex(cow.HydrationError, "without fallback"):
            self.hydrate(clone=unsupported)
        self.assertTrue(called)
        self.assertFalse((self.dev / "codex-rs" / "target").exists())

    def test_source_change_is_detected_and_cleaned(self) -> None:
        def clone_then_change(source_fd, staging_fd, source, destination) -> None:
            self.clone(source_fd, staging_fd, source, destination)
            (source / "debug" / "artifact").write_bytes(b"changed concurrently")

        with self.assertRaisesRegex(cow.HydrationError, "changed during hydration"):
            self.hydrate(clone=clone_then_change)
        self.assertFalse((self.dev / "codex-rs" / "target").exists())

    def test_concurrent_hydration_publishes_once(self) -> None:
        barrier = threading.Barrier(2)
        results: list[str] = []

        def synchronized_clone(source_fd, staging_fd, source, destination) -> None:
            self.clone(source_fd, staging_fd, source, destination)
            barrier.wait()

        def run() -> None:
            try:
                self.hydrate(clone=synchronized_clone)
                results.append("hydrated")
            except cow.HydrationError:
                results.append("refused")

        threads = [threading.Thread(target=run) for _ in range(2)]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
        self.assertCountEqual(results, ["hydrated", "refused"])
        self.assertTrue((self.dev / "codex-rs" / "target" / "debug" / "artifact").is_file())
        self.assertEqual(list((self.dev / "codex-rs").glob(".target-cow-hydrate-*")), [])

    def test_replaced_staging_is_not_deleted(self) -> None:
        replaced = Path(self.temp.name) / "replacement"
        replaced.mkdir()
        (replaced / "keep").write_bytes(b"owned elsewhere")

        def replace_then_fail(_source_fd, _staging_fd, source, destination) -> None:
            staging = destination.parent
            staging.rmdir()
            staging.symlink_to(replaced)
            raise cow.HydrationError("injected failure")

        with self.assertRaisesRegex(cow.HydrationError, "refusing to clean replaced staging"):
            self.hydrate(clone=replace_then_fail)
        self.assertEqual((replaced / "keep").read_bytes(), b"owned elsewhere")
        Path.unlink(next((self.dev / "codex-rs").glob(".target-cow-hydrate-*")))

    def test_rmtree_rejects_root_identity_mismatch(self) -> None:
        parent = self.dev / "codex-rs"
        candidate = parent / "candidate"
        candidate.mkdir()
        marker = candidate / "keep"
        marker.write_bytes(b"unchanged")
        parent_fd = os.open(parent, os.O_RDONLY | os.O_DIRECTORY)
        try:
            with self.assertRaisesRegex(cow.HydrationError, "replaced directory"):
                cow._rmtree_at(parent_fd, candidate.name, (-1, -1))
        finally:
            os.close(parent_fd)
        self.assertEqual(marker.read_bytes(), b"unchanged")

    def test_rmtree_rejects_nested_identity_mismatch(self) -> None:
        parent = self.dev / "codex-rs"
        candidate = parent / "candidate"
        nested = candidate / "nested"
        nested.mkdir(parents=True)
        marker = nested / "keep"
        marker.write_bytes(b"unchanged")
        parent_fd = os.open(parent, os.O_RDONLY | os.O_DIRECTORY)
        original_rmtree = cow._rmtree_at

        def corrupt_nested_identity(parent_descriptor, name, expected_identity):
            if name == "nested":
                expected_identity = (-1, -1)
            return original_rmtree(parent_descriptor, name, expected_identity)

        cow._rmtree_at = corrupt_nested_identity
        root_metadata = candidate.stat()
        try:
            with self.assertRaisesRegex(cow.HydrationError, "replaced directory"):
                original_rmtree(
                    parent_fd,
                    candidate.name,
                    (root_metadata.st_dev, root_metadata.st_ino),
                )
        finally:
            cow._rmtree_at = original_rmtree
            os.close(parent_fd)
        self.assertEqual(marker.read_bytes(), b"unchanged")

    def test_existing_staging_collision_is_not_deleted(self) -> None:
        original_uuid4 = cow.uuid.uuid4
        cow.uuid.uuid4 = lambda: type("Uuid", (), {"hex": "collision"})()
        staging = self.dev / "codex-rs" / ".target-cow-hydrate-collision"
        staging.mkdir()
        marker = staging / "keep"
        marker.write_bytes(b"owned elsewhere")
        try:
            with self.assertRaisesRegex(cow.HydrationError, "already exists"):
                self.hydrate()
        finally:
            cow.uuid.uuid4 = original_uuid4
        self.assertEqual(marker.read_bytes(), b"owned elsewhere")

    def test_staging_open_failure_closes_fds_and_removes_staging(self) -> None:
        opened: list[int] = []

        def fail_third_open(path, flags, **kwargs):
            if len(opened) == 2:
                raise PermissionError("injected staging open failure")
            descriptor = os.open(path, flags, **kwargs)
            opened.append(descriptor)
            return descriptor

        with self.assertRaisesRegex(PermissionError, "injected staging"):
            self.hydrate(open_directory=fail_third_open)
        self.assertEqual(list((self.dev / "codex-rs").glob(".target-cow-hydrate-*")), [])
        for descriptor in opened:
            with self.assertRaises(OSError):
                os.fstat(descriptor)

    def test_staging_fstat_failure_closes_fds_and_removes_staging(self) -> None:
        with self.assertRaisesRegex(OSError, "injected staging fstat failure"):
            self.hydrate(
                file_status=lambda _: (_ for _ in ()).throw(
                    OSError("injected staging fstat failure")
                )
            )
        self.assertEqual(list((self.dev / "codex-rs").glob(".target-cow-hydrate-*")), [])

    def test_writer_starting_during_clone_is_detected(self) -> None:
        inspections = iter([[], ["123:cargo"]])
        with self.assertRaisesRegex(cow.HydrationError, "started during hydration"):
            self.hydrate(active_processes=lambda _: next(inspections))
        self.assertFalse((self.dev / "codex-rs" / "target").exists())

    def test_process_gate_conservatively_detects_all_exact_cargo_and_rustc(self) -> None:
        responses = {
            ("ps", "-axo", "pid=,ppid=,comm=,args="): type(
                "Result",
                (),
                {
                    "returncode": 0,
                    "stdout": (
                        " 101 1 /usr/local/bin/cargo cargo build --manifest-path relative/Cargo.toml\n"
                        " 102 1 /usr/bin/rustc rustc unrelated.rs\n"
                        " 103 1 /usr/bin/not-cargo not-cargo build\n"
                    ),
                    "stderr": "",
                },
            )(),
        }
        original_run = cow._run
        cow._run = lambda command, **kwargs: responses[tuple(command)]
        try:
            self.assertEqual(cow._active_cargo_processes(self.canonical), ["101:cargo", "102:rustc"])
        finally:
            cow._run = original_run

    def test_destination_parent_replacement_cannot_escape(self) -> None:
        moved = Path(self.temp.name) / "moved-codex-rs"
        outside = Path(self.temp.name) / "outside-after-validation"
        outside.mkdir()

        def clone_then_replace(source_fd, staging_fd, source, destination) -> None:
            self.clone(source_fd, staging_fd, source, destination)
            (self.dev / "codex-rs").rename(moved)
            (self.dev / "codex-rs").symlink_to(outside)

        with self.assertRaisesRegex(cow.HydrationError, "destination parent changed"):
            self.hydrate(clone=clone_then_replace)
        self.assertEqual(list(outside.iterdir()), [])
        self.assertFalse((moved / "target").exists())
        self.assertEqual(list(moved.glob(".target-cow-hydrate-*")), [])

    def test_infer_checkout_uses_git_toplevel(self) -> None:
        original_run = cow._run
        cow._run = lambda command, **kwargs: type(
            "Result",
            (),
            {"returncode": 0, "stdout": f"{self.dev}\n", "stderr": ""},
        )()
        try:
            self.assertEqual(cow._infer_checkout(), str(self.dev))
        finally:
            cow._run = original_run

    @unittest.skipUnless(sys.platform == "darwin", "requires macOS clonefile")
    def test_real_clonefile_and_exclusive_rename_smoke(self) -> None:
        root = Path(self.temp.name) / "native-smoke"
        source = root / "source"
        staging = root / "staging"
        destination = root / "destination"
        source.mkdir(parents=True)
        staging.mkdir()
        (source / "file").write_bytes(b"source")
        cloned = staging / "target"
        source_parent_fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY)
        staging_fd = os.open(staging, os.O_RDONLY | os.O_DIRECTORY)
        try:
            cow._clonefile_at(source_parent_fd, staging_fd, source, cloned)
            cow._rename_exclusive_at(staging_fd, source_parent_fd, cloned, destination)
        finally:
            os.close(staging_fd)
            os.close(source_parent_fd)
        self.assertNotEqual((source / "file").stat().st_ino, (destination / "file").stat().st_ino)
        (destination / "file").write_bytes(b"destination")
        self.assertEqual((source / "file").read_bytes(), b"source")


if __name__ == "__main__":
    unittest.main()
