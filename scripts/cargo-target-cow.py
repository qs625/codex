#!/usr/bin/env python3
"""Hydrate a clean fixed checkout's Cargo target with APFS clonefile."""

from __future__ import annotations

import argparse
from contextlib import ExitStack
import ctypes
import hashlib
import os
from pathlib import Path
import stat
import subprocess
import sys
import uuid


CANONICAL_CHECKOUT = Path("/Users/bytedance/.morpheus/source_workspace")
DEV_CHECKOUTS = frozenset(
    Path(path)
    for path in (
        "/Users/bytedance/.morpheus/source_workspace-dev",
        "/Users/bytedance/.morpheus/source_workspace-dev-2",
        "/Users/bytedance/.morpheus/source_workspace-dev-3",
    )
)
CLONE_NOFOLLOW = 0x0001
RENAME_EXCL = 0x00000004


class HydrationError(RuntimeError):
    pass


def _run(command: list[str], *, cwd: Path | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        command,
        cwd=cwd,
        check=False,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )


def _exact_checkout(value: str) -> Path:
    checkout = Path(value)
    if not checkout.is_absolute() or Path(os.path.normpath(value)) != checkout:
        raise HydrationError(f"destination checkout must be an exact absolute path: {value}")
    if checkout not in DEV_CHECKOUTS:
        raise HydrationError(f"destination checkout is not an allowed fixed dev checkout: {checkout}")
    _require_real_directory(checkout, "destination checkout")
    _require_real_directory(checkout / "codex-rs", "destination codex-rs")
    return checkout


def _infer_checkout() -> str:
    result = _run(["git", "rev-parse", "--show-toplevel"])
    if result.returncode != 0:
        raise HydrationError(f"cannot locate checkout root: {result.stderr.strip()}")
    return result.stdout.strip()


def _require_real_directory(path: Path, label: str) -> None:
    try:
        metadata = path.lstat()
    except FileNotFoundError as error:
        raise HydrationError(f"{label} is missing: {path}") from error
    if not stat.S_ISDIR(metadata.st_mode) or path.resolve(strict=True) != path:
        raise HydrationError(f"{label} must be an exact non-symlink directory: {path}")


def _validate_source(source: Path) -> None:
    _require_real_directory(CANONICAL_CHECKOUT, "canonical checkout")
    _require_real_directory(source.parent, "canonical codex-rs")
    _require_real_directory(source, "canonical source target")
    tag = source / "CACHEDIR.TAG"
    try:
        tag_metadata = tag.lstat()
    except FileNotFoundError as error:
        raise HydrationError(f"canonical source target lacks CACHEDIR.TAG: {source}") from error
    if not stat.S_ISREG(tag_metadata.st_mode):
        raise HydrationError(f"canonical source target lacks CACHEDIR.TAG: {source}")
    ignored = _run(
        ["git", "check-ignore", "--quiet", "--no-index", "target"],
        cwd=source.parent,
    )
    if ignored.returncode != 0:
        raise HydrationError(f"canonical source target is not Git-ignored: {source}")


def _active_cargo_processes(checkout: Path) -> list[str]:
    processes = _run(["ps", "-axo", "pid=,ppid=,comm=,args="])
    if processes.returncode != 0:
        raise HydrationError(f"cannot inspect Cargo processes: {processes.stderr.strip()}")
    records: list[tuple[str, str]] = []
    for line in processes.stdout.splitlines():
        fields = line.strip().split(None, 3)
        if len(fields) != 4:
            continue
        pid, _parent_pid, executable, _arguments = fields
        records.append((pid, executable))

    active: list[str] = []
    for pid, executable in records:
        if Path(executable).name not in {"cargo", "rustc"}:
            continue
        active.append(f"{pid}:{Path(executable).name}")
    return active


def _tree_fingerprint_at(parent_fd: int, name: str) -> str:
    digest = hashlib.sha256()
    for current, directories, files, current_fd in os.fwalk(
        name,
        topdown=True,
        follow_symlinks=False,
        dir_fd=parent_fd,
    ):
        directories.sort()
        files.sort()
        current_path = Path(current)
        for entry_name in [*directories, *files]:
            metadata = os.stat(entry_name, dir_fd=current_fd, follow_symlinks=False)
            relative = current_path / entry_name
            digest.update(os.fsencode(str(relative)))
            digest.update(
                f"\0{metadata.st_mode}\0{metadata.st_size}\0{metadata.st_mtime_ns}"
                f"\0{metadata.st_ctime_ns}\0{metadata.st_ino}\n".encode()
            )
    return digest.hexdigest()


def _clonefile_at(
    source_parent_fd: int,
    staging_fd: int,
    source: Path,
    destination: Path,
) -> None:
    if sys.platform != "darwin":
        raise HydrationError("APFS clone hydration is supported only on macOS")
    libc = ctypes.CDLL(None, use_errno=True)
    clonefileat = libc.clonefileat
    clonefileat.argtypes = [
        ctypes.c_int,
        ctypes.c_char_p,
        ctypes.c_int,
        ctypes.c_char_p,
        ctypes.c_int,
    ]
    clonefileat.restype = ctypes.c_int
    if (
        clonefileat(
            source_parent_fd,
            os.fsencode(source.name),
            staging_fd,
            os.fsencode(destination.name),
            CLONE_NOFOLLOW,
        )
        != 0
    ):
        error = ctypes.get_errno()
        raise HydrationError(f"clonefileat failed without fallback: {os.strerror(error)}")


def _rename_exclusive_at(
    staging_fd: int,
    destination_parent_fd: int,
    source: Path,
    destination: Path,
) -> None:
    if sys.platform != "darwin":
        raise HydrationError("exclusive directory rename is supported only on macOS")
    libc = ctypes.CDLL(None, use_errno=True)
    renameatx_np = libc.renameatx_np
    renameatx_np.argtypes = [
        ctypes.c_int,
        ctypes.c_char_p,
        ctypes.c_int,
        ctypes.c_char_p,
        ctypes.c_uint,
    ]
    renameatx_np.restype = ctypes.c_int
    if (
        renameatx_np(
            staging_fd,
            os.fsencode(source.name),
            destination_parent_fd,
            os.fsencode(destination.name),
            RENAME_EXCL,
        )
        != 0
    ):
        error = ctypes.get_errno()
        raise HydrationError(f"destination appeared during hydration: {os.strerror(error)}")


def _remove_owned_staging(
    destination_parent_fd: int,
    staging: Path,
    identity: tuple[int, int],
) -> None:
    try:
        metadata = os.stat(staging.name, dir_fd=destination_parent_fd, follow_symlinks=False)
    except FileNotFoundError:
        return
    if not stat.S_ISDIR(metadata.st_mode) or (metadata.st_dev, metadata.st_ino) != identity:
        raise HydrationError(f"refusing to clean replaced staging path: {staging}")
    _rmtree_at(destination_parent_fd, staging.name, identity)


def _rmtree_at(parent_fd: int, name: str, expected_identity: tuple[int, int]) -> None:
    directory_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    directory_fd = os.open(name, directory_flags, dir_fd=parent_fd)
    try:
        opened = os.fstat(directory_fd)
        if (opened.st_dev, opened.st_ino) != expected_identity:
            raise HydrationError(f"refusing to clean replaced directory: {name}")
        for entry in os.listdir(directory_fd):
            metadata = os.stat(entry, dir_fd=directory_fd, follow_symlinks=False)
            entry_identity = (metadata.st_dev, metadata.st_ino)
            if stat.S_ISDIR(metadata.st_mode):
                _rmtree_at(directory_fd, entry, entry_identity)
            else:
                current = os.stat(entry, dir_fd=directory_fd, follow_symlinks=False)
                if (current.st_dev, current.st_ino) != entry_identity:
                    raise HydrationError(f"refusing to clean replaced entry: {entry}")
                os.unlink(entry, dir_fd=directory_fd)
        current = os.stat(name, dir_fd=parent_fd, follow_symlinks=False)
        if (current.st_dev, current.st_ino) != expected_identity:
            raise HydrationError(f"refusing to remove replaced directory: {name}")
    finally:
        os.close(directory_fd)
    os.rmdir(name, dir_fd=parent_fd)


def _require_path_matches_fd(path: Path, descriptor: int, label: str) -> None:
    path_metadata = os.stat(path, follow_symlinks=False)
    descriptor_metadata = os.fstat(descriptor)
    if (
        not stat.S_ISDIR(path_metadata.st_mode)
        or (path_metadata.st_dev, path_metadata.st_ino)
        != (descriptor_metadata.st_dev, descriptor_metadata.st_ino)
    ):
        raise HydrationError(f"{label} changed during hydration: {path}")


def hydrate(
    checkout_value: str,
    *,
    clone=_clonefile_at,
    rename=_rename_exclusive_at,
    active_processes=_active_cargo_processes,
    open_directory=os.open,
    file_status=os.fstat,
) -> tuple[Path, Path]:
    checkout = _exact_checkout(checkout_value)
    source = CANONICAL_CHECKOUT / "codex-rs" / "target"
    destination = checkout / "codex-rs" / "target"
    _validate_source(source)
    if destination.exists() or destination.is_symlink():
        raise HydrationError(f"destination target already exists; refusing to overlay: {destination}")

    active = active_processes(CANONICAL_CHECKOUT)
    if active:
        raise HydrationError(
            "canonical Cargo target may be changing; stop these processes and retry: "
            + ", ".join(active)
        )

    staging = destination.parent / f".target-cow-hydrate-{uuid.uuid4().hex}"
    directory_flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW
    with ExitStack() as descriptors:
        source_parent_fd = open_directory(source.parent, directory_flags)
        descriptors.callback(os.close, source_parent_fd)
        destination_parent_fd = open_directory(destination.parent, directory_flags)
        descriptors.callback(os.close, destination_parent_fd)
        try:
            os.mkdir(staging.name, mode=0o700, dir_fd=destination_parent_fd)
        except FileExistsError as error:
            raise HydrationError(f"exclusive staging path already exists: {staging}") from error
        try:
            staging_fd = open_directory(
                staging.name,
                directory_flags,
                dir_fd=destination_parent_fd,
            )
            descriptors.callback(os.close, staging_fd)
            staging_metadata = file_status(staging_fd)
            staging_identity = (staging_metadata.st_dev, staging_metadata.st_ino)
        except BaseException as error:
            try:
                os.rmdir(staging.name, dir_fd=destination_parent_fd)
            except BaseException as cleanup_error:
                raise HydrationError(f"{error}; staging cleanup also failed: {cleanup_error}") from error
            raise
        try:
            temporary = staging / "target"
            before = _tree_fingerprint_at(source_parent_fd, "target")
            clone(source_parent_fd, staging_fd, source, temporary)
            if active_processes(CANONICAL_CHECKOUT):
                raise HydrationError("canonical Cargo started during hydration; stopping safely")
            after = _tree_fingerprint_at(source_parent_fd, "target")
            if before != after:
                raise HydrationError("canonical source target changed during hydration; stopping safely")
            _require_path_matches_fd(source.parent, source_parent_fd, "canonical source parent")
            _require_path_matches_fd(
                destination.parent,
                destination_parent_fd,
                "destination parent",
            )
            tag_metadata = os.stat("target/CACHEDIR.TAG", dir_fd=staging_fd, follow_symlinks=False)
            if not stat.S_ISREG(tag_metadata.st_mode):
                raise HydrationError("cloned target is incomplete: CACHEDIR.TAG is missing")
            rename(staging_fd, destination_parent_fd, temporary, destination)
        except BaseException as error:
            try:
                _remove_owned_staging(destination_parent_fd, staging, staging_identity)
            except BaseException as cleanup_error:
                raise HydrationError(f"{error}; cleanup also failed: {cleanup_error}") from error
            raise
        else:
            _remove_owned_staging(destination_parent_fd, staging, staging_identity)
    return source, destination


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        prog="cargo-target-cow",
        description="Hydrate a missing fixed dev checkout target from canonical main using APFS CoW.",
    )
    subparsers = parser.add_subparsers(dest="command", required=True)
    hydrate_parser = subparsers.add_parser("hydrate")
    hydrate_parser.add_argument(
        "--checkout",
        help="fixed dev checkout (defaults to the current Git checkout root)",
    )
    args = parser.parse_args(argv)

    checkout_value = args.checkout
    try:
        if checkout_value is None:
            checkout_value = _infer_checkout()
        source, destination = hydrate(checkout_value)
    except (HydrationError, OSError) as error:
        destination = (
            Path(checkout_value) / "codex-rs" / "target"
            if checkout_value
            else Path("<unknown>") / "codex-rs" / "target"
        )
        print(
            f"failure: source={CANONICAL_CHECKOUT / 'codex-rs' / 'target'} "
            f"destination={destination} error={error}",
            file=sys.stderr,
        )
        return 1
    print(f"hydrated: source={source} destination={destination}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
