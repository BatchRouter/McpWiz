"""Publish the checked asset set after GitHub has verified every uploaded digest."""

import argparse
from http.client import HTTPException
import json
from pathlib import Path
import re
import subprocess
import sys
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from release import CHECKSUMS, ROOT, asset_name, asset_names, checksum_manifest, manifest_version, sha256sum


STARTWIZ_MANIFEST = "https://raw.githubusercontent.com/BatchRouter/StartWiz/main/bucket/mcpwiz.json"
SCOOP_HIDDEN = '<div id="scoop-install" hidden>'
SCOOP_VISIBLE = '<div id="scoop-install">'
SCOOP_TARGETS = {"64bit": "x86_64-pc-windows-msvc", "arm64": "aarch64-pc-windows-msvc"}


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
    names = asset_names(version) | {"McpWiz-Setup.ewz"}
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
    expected_names = asset_names(version) | {"McpWiz-Setup.ewz"}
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


def scoop_matches(manifest, version, digests):
    if not isinstance(manifest, dict) or manifest.get("version") != version:
        return False
    architecture = manifest.get("architecture")
    if not isinstance(architecture, dict):
        return False
    for key, target in SCOOP_TARGETS.items():
        download = architecture.get(key)
        name = asset_name(version, target)
        url = f"https://github.com/BatchRouter/McpWiz/releases/download/v{version}/{name}"
        digest = digests.get(name)
        if (not isinstance(download, dict) or not digest
                or download.get("url") != url or download.get("hash") != digest.removeprefix("sha256:")):
            return False
    return True


def stage_scoop(index, version, digests):
    markup = index.read_text(encoding="utf-8")
    if markup.count(SCOOP_HIDDEN) != 1:
        raise ValueError("The staged homepage must contain one hidden Scoop install section")
    try:
        request = Request(STARTWIZ_MANIFEST, headers={"Cache-Control": "no-cache"})
        with urlopen(request, timeout=10) as response:
            body = response.read(64 * 1024 + 1)
        if len(body) > 64 * 1024:
            raise ValueError("Scoop manifest exceeds the size limit")
        manifest = json.loads(body)
    except HTTPError as error:
        reason = "Scoop manifest is awaiting publication" if error.code == 404 else f"Scoop manifest HTTP {error.code}"
        print(f"{reason}. Keeping the portable install available.", file=sys.stderr)
        return
    except (HTTPException, OSError, ValueError):
        print("Could not read the public Scoop manifest. Keeping the portable install available.", file=sys.stderr)
        return
    if scoop_matches(manifest, version, digests):
        index.write_text(markup.replace(SCOOP_HIDDEN, SCOOP_VISIBLE), encoding="utf-8", newline="\n")
        print("Verified the public Scoop manifest for both Windows architectures.")
    else:
        print("Scoop manifest differs from the release. Keeping the portable install available.", file=sys.stderr)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    ready = commands.add_parser("ready")
    ready.add_argument("--digests-out", type=Path)
    stage_scoop_command = commands.add_parser("stage-scoop")
    stage_scoop_command.add_argument("index", type=Path)
    stage_scoop_command.add_argument("digests", type=Path)
    publish_command = commands.add_parser("publish")
    publish_command.add_argument("dist", type=Path)
    args = parser.parse_args()
    version = manifest_version()
    if args.command == "publish":
        publish(args.dist.resolve(), version)
        return
    if args.command == "stage-scoop":
        stage_scoop(args.index, version, json.loads(args.digests.read_text(encoding="utf-8")))
        return
    release = release_view(f"v{version}")
    if release is None or release["isDraft"]:
        print(f"McpWiz v{version} is awaiting publication.", file=sys.stderr)
        print("false")
        return
    digests = remote_assets(release, version)
    # The existing 0.3.0 release predates per-product EWZ installers.
    required = asset_names(version)
    if digests.keys() != required | {"McpWiz-Setup.ewz"} and not (version == "0.3.0" and digests.keys() == required):
        raise ValueError("Published release is missing expected downloads")
    if args.digests_out:
        args.digests_out.write_text(json.dumps(digests), encoding="utf-8")
    print("true")


if __name__ == "__main__":
    main()
