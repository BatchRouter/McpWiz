"""Publish the checked asset set after GitHub has verified every uploaded digest."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys

from release import CHECKSUMS, ROOT, asset_names, checksum_manifest, manifest_version, sha256sum


def gh(*arguments):
    subprocess.run(["gh", *arguments], cwd=ROOT, check=True)


def release_view(tag):
    result = subprocess.run(["gh", "release", "view", tag, "--json", "tagName,isDraft,isPrerelease,assets"],
                            cwd=ROOT, capture_output=True, text=True)
    if result.returncode == 0:
        return json.loads(result.stdout)
    if result.stderr.strip() != "release not found":
        raise RuntimeError(f"GitHub release query failed: {result.stderr.strip()}")
    return None


def remote_assets(release, version):
    if release is None or release["tagName"] != f"v{version}" or release["isPrerelease"]:
        raise ValueError("GitHub returned an unexpected release")
    names = asset_names(version)
    assets = {}
    for asset in release["assets"]:
        name, digest = asset["name"], asset["digest"]
        if (name not in names or name in assets or asset["state"] != "uploaded"
                or not re.fullmatch(r"sha256:[0-9a-f]{64}", digest or "")):
            raise ValueError(f"Unexpected release asset, state or digest: {name}")
        assets[name] = digest
    return assets


def publish(dist, version):
    tag = f"v{version}"
    expected_names = asset_names(version)
    entries = list(dist.iterdir())
    if {path.name for path in entries} != expected_names or any(
        path.is_symlink() or not path.is_file() for path in entries
    ):
        raise ValueError("Local release asset set is incomplete or contains unexpected files")
    digests = {name: sha256sum(dist / name) for name in expected_names}
    if checksum_manifest({name: digest for name, digest in digests.items() if name != CHECKSUMS}) != (
        dist / CHECKSUMS
    ).read_bytes():
        raise ValueError("Local assets do not match SHA256SUMS")
    expected = {name: "sha256:" + digest for name, digest in digests.items()}
    release = release_view(tag)
    if release is None:
        notes = ROOT / "docs/releases" / f"{version}.md"
        description = ["--notes-file", str(notes)] if notes.is_file() else ["--generate-notes"]
        gh("release", "create", tag, "--verify-tag", "--target", "main", "--draft", "--title", f"McpWiz {tag}", *description)
        release = release_view(tag)
    assets = remote_assets(release, version)
    if any(digest != expected[name] for name, digest in assets.items()):
        raise ValueError("A GitHub release asset differs from the checked local package")
    if not release["isDraft"]:
        if assets != expected:
            raise ValueError("Published release is missing checked assets")
        return

    missing = sorted(expected_names - assets.keys())
    if missing:
        gh("release", "upload", tag, *(str(dist / name) for name in missing))
    if remote_assets(release_view(tag), version) != expected:
        raise ValueError("GitHub asset digests do not match the complete checked release")
    gh("release", "edit", tag, "--draft=false", "--latest")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("ready")
    publish_command = commands.add_parser("publish")
    publish_command.add_argument("dist", type=Path)
    args = parser.parse_args()
    version = manifest_version()
    if args.command == "publish":
        publish(args.dist.resolve(), version)
        return
    release = release_view(f"v{version}")
    if release is None or release["isDraft"]:
        print(f"McpWiz v{version} is awaiting publication.", file=sys.stderr)
        print("false")
        return
    if remote_assets(release, version).keys() != asset_names(version):
        raise ValueError("Published release is missing expected downloads")
    print("true")


if __name__ == "__main__":
    main()
