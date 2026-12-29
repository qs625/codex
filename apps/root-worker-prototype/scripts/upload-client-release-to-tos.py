#!/usr/bin/env python3
"""Publish one macOS client update ZIP and latest-mac.yml into TOS.

This is the publishing side of the client update chain:

  * the desktop client reads `client-release/latest-mac.yml` (directly from
    TOS or through the control-plane proxy at
    `{base}/api/client-release/latest`),
  * then downloads the ZIP referenced by `files[].url` and verifies its
    sha512 and size before installing it as a Runtime Capsule.

Given a packaged ZIP this script:

  1. computes its size and sha512 (base64, the format `latest-mac.yml` uses),
  2. renders `latest-mac.yml` (version / files[] / path / sha512 / releaseDate),
  3. PUTs the ZIP to `client-release/<zip name>`,
  4. when `--dmg` is given, PUTs the DMG to `client-release/<dmg name>` and to
     `client-release/Root-Worker-Prototype-latest-arm64.dmg`, and records
     dmgPath / dmgSha512 / dmgSize in `latest-mac.yml`,
  5. when `--install-script` is given, PUTs it to `client-release/install.sh`,
  6. PUTs the manifest to `client-release/latest-mac.yml` (unless `--no-latest`).

Objects are written with path-style S3 SigV4, matching
`morpheus-control/scripts/mirror_app_server_to_tos.py` and
`home_store.rs::sign_sigv4`. Credentials come from `--access-key`/
`--secret-key` or `TOS_ACCESS_KEY_ID`/`TOS_SECRET_ACCESS_KEY` (falling back to
`AWS_*`) and are never printed or written anywhere.

Uploads always connect directly to the TOS endpoint: the Bits macOS runner
sets `http_proxy`/`https_proxy` for cargo/npm, and the internal relay rejects
CONNECT tunnels to the TOS S3 endpoint (403 Forbidden). The script therefore
uses an explicit no-proxy opener instead of inheriting the environment proxy.

Usage:
  TOS_ACCESS_KEY_ID=... TOS_SECRET_ACCESS_KEY=... \
    scripts/upload-client-release-to-tos.py \
      --zip ./Root-Worker-Runtime-1.4.0-arm64.zip --version 1.4.0
  scripts/upload-client-release-to-tos.py --zip ./x.zip --version 1.4.0 \
    --manifest-out ./latest-mac.yml --dry-run
"""

from __future__ import annotations

import argparse
import base64
import datetime
import hashlib
import hmac
import os
import re
import sys
import urllib.parse
import urllib.request
from pathlib import Path

DEFAULT_BUCKET = "sia-morpheus-client-update-ce"
DEFAULT_REGION = "cn-east"
DEFAULT_ENDPOINT = "https://tos-s3-cn-east.byted.org"
DEFAULT_PREFIX = "client-release"
# The control-plane feed proxy rewrites files[].url to
# `{origin}{base_path}/api/client-release/download/{name}`; pointing the
# manifest there works both through the proxy and when the client reads the
# manifest straight from TOS (the URL is already absolute).
DEFAULT_DOWNLOAD_BASE_URL = (
    "https://sia-workflow.byted.org/morpheus/api/client-release/download"
)
LATEST_FILE = "latest-mac.yml"
ZIP_CONTENT_TYPE = "application/zip"
DMG_CONTENT_TYPE = "application/octet-stream"
INSTALL_SCRIPT_CONTENT_TYPE = "text/x-shellscript; charset=utf-8"
MANIFEST_CONTENT_TYPE = "text/yaml; charset=utf-8"
# Stable object names consumed by the one-line first-install script.
LATEST_DMG_NAME = "Root-Worker-Prototype-latest-arm64.dmg"
INSTALL_SCRIPT_NAME = "install.sh"

REGION_ENDPOINTS = {
    "china-east": ("https://tos-s3-cn-east.byted.org", "cn-east"),
    "cn-east": ("https://tos-s3-cn-east.byted.org", "cn-east"),
    "cn-east-1": ("https://tos-s3-cn-east.byted.org", "cn-east"),
    "china-north": ("https://tos-s3-cn-north.byted.org", "cn-north"),
    "cn-north": ("https://tos-s3-cn-north.byted.org", "cn-north"),
    "cn-north-1": ("https://tos-s3-cn-north.byted.org", "cn-north"),
}

VERSION_PATTERN = re.compile(
    r"^v?(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)"
    r"(?:-((?:[0-9A-Za-z-]+)(?:\.(?:[0-9A-Za-z-]+))*))?"
    r"(?:\+([0-9A-Za-z-]+(?:\.(?:[0-9A-Za-z-]+))*))?$"
)
RELEASE_NAME_PATTERN = re.compile(r"^[A-Za-z0-9._-]+$")


def die(message: str) -> "NoReturn":
    print(f"[client-release] ERROR: {message}", file=sys.stderr)
    raise SystemExit(1)


def log(message: str) -> None:
    print(f"[client-release] {message}", file=sys.stderr)


def uri_encode(value: str, keep_slash: bool) -> str:
    safe = "-_.~" + ("/" if keep_slash else "")
    return urllib.parse.quote(value, safe=safe)


def amz_now() -> str:
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")


def iso_now() -> str:
    return (
        datetime.datetime.now(datetime.timezone.utc)
        .replace(microsecond=0)
        .isoformat()
        .replace("+00:00", "Z")
    )


def sign_sigv4(
    *,
    method: str,
    host: str,
    uri: str,
    payload_hash: str,
    access_key: str,
    secret_key: str,
    region: str,
    amz_date: str,
    content_type: str | None,
) -> dict[str, str]:
    """Path-style S3 SigV4, matching `home_store.rs::sign_sigv4`."""
    headers = {"host": host, "x-amz-content-sha256": payload_hash, "x-amz-date": amz_date}
    if content_type:
        headers["content-type"] = content_type
    sorted_names = sorted(headers)
    canonical_headers = "".join(f"{name}:{headers[name]}\n" for name in sorted_names)
    signed_headers = ";".join(sorted_names)
    canonical_request = "\n".join(
        [method, uri, "", canonical_headers, signed_headers, payload_hash]
    )
    date = amz_date[:8]
    scope = f"{date}/{region}/s3/aws4_request"
    string_to_sign = "\n".join(
        [
            "AWS4-HMAC-SHA256",
            amz_date,
            scope,
            hashlib.sha256(canonical_request.encode()).hexdigest(),
        ]
    )

    def hmac_sha(key: bytes, message: bytes) -> bytes:
        return hmac.new(key, message, hashlib.sha256).digest()

    key = hmac_sha(("AWS4" + secret_key).encode(), date.encode())
    key = hmac_sha(key, region.encode())
    key = hmac_sha(key, b"s3")
    key = hmac_sha(key, b"aws4_request")
    signature = hmac.new(key, string_to_sign.encode(), hashlib.sha256).hexdigest()
    headers["authorization"] = (
        f"AWS4-HMAC-SHA256 Credential={access_key}/{scope}, "
        f"SignedHeaders={signed_headers}, Signature={signature}"
    )
    return headers


def put_object(
    *,
    endpoint: str,
    region: str,
    bucket: str,
    key: str,
    body: bytes,
    content_type: str,
    access_key: str,
    secret_key: str,
    dry_run: bool,
) -> None:
    endpoint = endpoint.rstrip("/")
    uri = f"/{uri_encode(bucket, False)}/{uri_encode(key, True)}"
    payload_hash = hashlib.sha256(body).hexdigest()
    host = endpoint.split("://", 1)[-1]
    headers = sign_sigv4(
        method="PUT",
        host=host,
        uri=uri,
        payload_hash=payload_hash,
        access_key=access_key,
        secret_key=secret_key,
        region=region,
        amz_date=amz_now(),
        content_type=content_type,
    )
    url = f"{endpoint}{uri}"
    if dry_run:
        log(f"dry-run: would PUT {url} ({len(body)} bytes, sha256={payload_hash})")
        return
    request = urllib.request.Request(
        url,
        data=body,
        method="PUT",
        headers={**headers, "Content-Length": str(len(body))},
    )
    with _direct_opener().open(request, timeout=300) as response:
        status = response.status
        if status not in (200, 201, 204):
            die(f"PUT {url} answered {status}")
    log(f"PUT {url} ok ({len(body)} bytes, sha256={payload_hash})")


def _direct_opener() -> urllib.request.OpenerDirector:
    """Opener that ignores http_proxy/https_proxy and connects straight to TOS."""
    return urllib.request.build_opener(urllib.request.ProxyHandler({}))


def sha512_base64(path: Path) -> str:
    digest = hashlib.sha512()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return base64.b64encode(digest.digest()).decode("ascii")


def normalize_version(version: str) -> str:
    normalized = version.strip()
    if not normalized or len(normalized) > 100 or not VERSION_PATTERN.match(normalized):
        die(
            f"--version {version!r} is not a valid semantic version "
            "(expected MAJOR.MINOR.PATCH, e.g. 1.4.0)"
        )
    return normalized


def validate_release_name(name: str) -> str:
    if not name or name in (".", "..") or not RELEASE_NAME_PATTERN.match(name):
        die(
            f"release file name {name!r} is invalid: expected [A-Za-z0-9._-]+ "
            "(no spaces or path separators)"
        )
    return name


def build_latest_mac_yml(
    *,
    version: str,
    zip_name: str,
    sha512: str,
    size: int,
    download_base_url: str,
    dmg_path: str | None = None,
    dmg_sha512: str | None = None,
    dmg_size: int | None = None,
    release_date: str | None = None,
) -> str:
    """Render a `latest-mac.yml` accepted by `clientUpdateFeed.parseLatestMacYml`."""
    normalized_version = normalize_version(version)
    normalized_name = validate_release_name(zip_name)
    base = download_base_url.rstrip("/")
    if not base:
        die("--download-base-url must not be blank")
    if not isinstance(size, int) or size <= 0:
        die(f"zip size must be a positive integer, received {size!r}")
    if not re.match(r"^[A-Za-z0-9+/]{86}==$", sha512):
        die("sha512 must be a base64 digest of 64 bytes")
    dmg_lines = ""
    if dmg_path is not None:
        if not dmg_sha512 or not re.match(r"^[A-Za-z0-9+/]{86}==$", dmg_sha512):
            die("dmg sha512 must be a base64 digest of 64 bytes")
        if not isinstance(dmg_size, int) or dmg_size <= 0:
            die(f"dmg size must be a positive integer, received {dmg_size!r}")
        dmg_lines = (
            f"dmgPath: {validate_release_name(dmg_path)}\n"
            f"dmgSha512: {dmg_sha512}\n"
            f"dmgSize: {dmg_size}\n"
        )
    release_date = release_date or iso_now()
    return (
        f"version: {normalized_version}\n"
        "files:\n"
        f"  - url: {base}/{normalized_name}\n"
        f"    sha512: {sha512}\n"
        f"    size: {size}\n"
        f"path: {normalized_name}\n"
        f"sha512: {sha512}\n"
        f"{dmg_lines}"
        f"releaseDate: '{release_date}'\n"
    )


# Returns one descriptor per PUT. `sha512` is the hex/base64 digest used by
# `--dry-run`/logs for traceability; `put_object` computes its own sha256 for
# signing and logging.
def plan_uploads(
    *,
    bucket: str,
    prefix: str,
    zip_name: str,
    manifest_body: bytes,
    zip_size: int,
    zip_sha512: str,
    manifest_sha512: str,
    dmg_name: str | None = None,
    dmg_size: int = 0,
    dmg_sha512: str = "",
    install_script_size: int | None = None,
    install_script_sha512: str | None = None,
) -> list[dict[str, object]]:
    prefix = prefix.strip("/")

    def key_for(name: str) -> str:
        return f"{prefix}/{name}" if prefix else name

    uploads: list[dict[str, object]] = [
        {
            "kind": "zip",
            "bucket": bucket,
            "key": key_for(zip_name),
            "bytes": zip_size,
            "sha512": zip_sha512,
        }
    ]
    if dmg_name is not None:
        uploads.append(
            {
                "kind": "dmg",
                "bucket": bucket,
                "key": key_for(dmg_name),
                "bytes": dmg_size,
                "sha512": dmg_sha512,
            }
        )
        if dmg_name != LATEST_DMG_NAME:
            uploads.append(
                {
                    "kind": "dmg-latest",
                    "bucket": bucket,
                    "key": key_for(LATEST_DMG_NAME),
                    "bytes": dmg_size,
                    "sha512": dmg_sha512,
                }
            )
    if install_script_size is not None:
        uploads.append(
            {
                "kind": "install-script",
                "bucket": bucket,
                "key": key_for(INSTALL_SCRIPT_NAME),
                "bytes": install_script_size,
                "sha512": install_script_sha512 or "",
            }
        )
    uploads.append(
        {
            "kind": "manifest",
            "bucket": bucket,
            "key": key_for(LATEST_FILE),
            "bytes": len(manifest_body),
            "sha512": manifest_sha512,
        }
    )
    return uploads


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--zip", type=Path, required=True, help="packaged update ZIP")
    parser.add_argument(
        "--version",
        default=os.environ.get("MORPHEUS_CLIENT_VERSION"),
        help="semantic version written into latest-mac.yml (default: MORPHEUS_CLIENT_VERSION)",
    )
    parser.add_argument(
        "--zip-name",
        help="object/file name inside client-release/ (default: the ZIP basename)",
    )
    parser.add_argument(
        "--dmg",
        type=Path,
        help="optional macOS DMG to publish as the latest first-install image",
    )
    parser.add_argument(
        "--dmg-object-name",
        help="object name inside client-release/ for the versioned DMG "
        "(default: the DMG basename)",
    )
    parser.add_argument(
        "--install-script",
        type=Path,
        help="optional first-install script published as client-release/install.sh",
    )
    parser.add_argument(
        "--bucket",
        default=os.environ.get("TOS_BUCKET") or DEFAULT_BUCKET,
        help=f"TOS bucket (default: {DEFAULT_BUCKET})",
    )
    parser.add_argument(
        "--region",
        default=os.environ.get("TOS_REGION") or DEFAULT_REGION,
        help="TOS region name (China-East / cn-east / China-North / cn-north)",
    )
    parser.add_argument(
        "--endpoint",
        default=os.environ.get("TOS_ENDPOINT"),
        help="override the S3 endpoint (default: derived from --region)",
    )
    parser.add_argument(
        "--prefix",
        default=os.environ.get("CLIENT_RELEASE_PREFIX") or DEFAULT_PREFIX,
        help=f"object key prefix (default: {DEFAULT_PREFIX})",
    )
    parser.add_argument(
        "--download-base-url",
        default=os.environ.get("CLIENT_RELEASE_DOWNLOAD_BASE_URL")
        or DEFAULT_DOWNLOAD_BASE_URL,
        help="base URL used for files[].url (default: control-plane proxy)",
    )
    parser.add_argument(
        "--manifest-out",
        type=Path,
        help="also write the rendered latest-mac.yml to this local path",
    )
    parser.add_argument(
        "--no-latest",
        action="store_true",
        help="do not move client-release/latest-mac.yml to this version",
    )
    parser.add_argument(
        "--access-key",
        default=os.environ.get("TOS_ACCESS_KEY_ID") or os.environ.get("AWS_ACCESS_KEY_ID"),
    )
    parser.add_argument(
        "--secret-key",
        default=os.environ.get("TOS_SECRET_ACCESS_KEY")
        or os.environ.get("AWS_SECRET_ACCESS_KEY"),
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="print the planned PUTs without sending them",
    )
    args = parser.parse_args()

    if not args.version:
        die(
            "--version is required (or set MORPHEUS_CLIENT_VERSION); "
            "latest-mac.yml needs a semantic version higher than the installed client"
        )
    version = normalize_version(args.version)

    zip_path = args.zip
    if not zip_path.is_file():
        die(f"zip not found: {zip_path}")
    zip_size = zip_path.stat().st_size
    if zip_size <= 0:
        die(f"zip is empty: {zip_path}")
    zip_name = validate_release_name(args.zip_name or zip_path.name)
    if not zip_name.lower().endswith(".zip"):
        die(f"release file name {zip_name!r} must end with .zip")

    dmg_path: Path | None = args.dmg
    dmg_name: str | None = None
    dmg_size = 0
    dmg_sha512 = ""
    if dmg_path is not None:
        if not dmg_path.is_file():
            die(f"dmg not found: {dmg_path}")
        dmg_size = dmg_path.stat().st_size
        if dmg_size <= 0:
            die(f"dmg is empty: {dmg_path}")
        dmg_name = validate_release_name(args.dmg_object_name or dmg_path.name)
        if not dmg_name.lower().endswith(".dmg"):
            die(f"dmg object name {dmg_name!r} must end with .dmg")

    install_script_path: Path | None = args.install_script
    install_script_size: int | None = None
    install_script_sha512: str | None = None
    if install_script_path is not None:
        if not install_script_path.is_file():
            die(f"install script not found: {install_script_path}")
        install_script_size = install_script_path.stat().st_size
        if install_script_size <= 0:
            die(f"install script is empty: {install_script_path}")

    normalized_region = args.region.strip().lower().replace("_", "-")
    if args.endpoint:
        endpoint = args.endpoint.rstrip("/")
        if normalized_region not in REGION_ENDPOINTS:
            die(
                f"unknown TOS region {args.region!r}; pass a known region "
                "(cn-east / cn-north) with --endpoint"
            )
        region = REGION_ENDPOINTS[normalized_region][1]
    else:
        if normalized_region not in REGION_ENDPOINTS:
            die(
                f"unknown TOS region {args.region!r}; pass --endpoint to override"
            )
        endpoint, region = REGION_ENDPOINTS[normalized_region]

    if not args.dry_run and (not args.access_key or not args.secret_key):
        die(
            "TOS credentials missing: set TOS_ACCESS_KEY_ID/TOS_SECRET_ACCESS_KEY "
            "or pass --access-key/--secret-key"
        )

    zip_sha512 = sha512_base64(zip_path)
    if dmg_path is not None:
        dmg_sha512 = sha512_base64(dmg_path)
    if install_script_path is not None:
        install_script_sha512 = hashlib.sha512(install_script_path.read_bytes()).hexdigest()
    manifest = build_latest_mac_yml(
        version=version,
        zip_name=zip_name,
        sha512=zip_sha512,
        size=zip_size,
        download_base_url=args.download_base_url,
        dmg_path=LATEST_DMG_NAME if dmg_path is not None else None,
        dmg_sha512=dmg_sha512 if dmg_path is not None else None,
        dmg_size=dmg_size if dmg_path is not None else None,
    )
    manifest_body = manifest.encode("utf-8")
    manifest_sha512 = hashlib.sha512(manifest_body).hexdigest()

    if args.manifest_out:
        args.manifest_out.parent.mkdir(parents=True, exist_ok=True)
        args.manifest_out.write_bytes(manifest_body)
        log(f"wrote manifest {args.manifest_out}")

    prefix = args.prefix.strip("/")
    uploads = plan_uploads(
        bucket=args.bucket,
        prefix=prefix,
        zip_name=zip_name,
        manifest_body=manifest_body,
        zip_size=zip_size,
        zip_sha512=zip_sha512,
        manifest_sha512=manifest_sha512,
        dmg_name=dmg_name,
        dmg_size=dmg_size,
        dmg_sha512=dmg_sha512,
        install_script_size=install_script_size,
        install_script_sha512=install_script_sha512,
    )
    if args.no_latest:
        uploads = [upload for upload in uploads if upload["kind"] != "manifest"]

    zip_key = uploads[0]["key"]
    log(
        f"zip {zip_path} ({zip_size} bytes, sha512={zip_sha512}) "
        f"-> s3://{args.bucket}/{zip_key}"
    )
    # Read each artifact once and reuse the buffer for its versioned + latest
    # PUTs (the DMG is ~220MB; reading it twice would double peak memory).
    dmg_body: bytes | None = None
    install_script_body: bytes | None = None
    for upload in uploads:
        kind = upload["kind"]
        if kind == "zip":
            body = zip_path.read_bytes()
            content_type = ZIP_CONTENT_TYPE
        elif kind in ("dmg", "dmg-latest"):
            assert dmg_path is not None
            if dmg_body is None:
                dmg_body = dmg_path.read_bytes()
            body = dmg_body
            content_type = DMG_CONTENT_TYPE
        elif kind == "install-script":
            assert install_script_path is not None
            if install_script_body is None:
                install_script_body = install_script_path.read_bytes()
            body = install_script_body
            content_type = INSTALL_SCRIPT_CONTENT_TYPE
        elif kind == "manifest":
            body = manifest_body
            content_type = MANIFEST_CONTENT_TYPE
        else:
            die(f"unknown upload kind {kind!r}")
        put_object(
            endpoint=endpoint,
            region=region,
            bucket=args.bucket,
            key=upload["key"],
            body=body,
            content_type=content_type,
            access_key=args.access_key or "",
            secret_key=args.secret_key or "",
            dry_run=args.dry_run,
        )

    print(
        f'{{"version":"{version}","zip":"{zip_name}","sha512":"{zip_sha512}",'
        f'"size":{zip_size},"bucket":"{args.bucket}","prefix":"{prefix}"}}'
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
