"""Asks what is public already, for the website: ready says whether this version has a release, and
stage-scoop shows the Scoop command when StartWiz has the same version."""

import argparse
from http.client import HTTPException
import json
from pathlib import Path
import subprocess
import sys
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from smoke import ROOT, manifest_version


STARTWIZ_MANIFEST = "https://raw.githubusercontent.com/BatchRouter/StartWiz/main/bucket/mcpwiz.json"
SCOOP_HIDDEN = '<div id="scoop-install" hidden>'
SCOOP_VISIBLE = '<div id="scoop-install">'
SCOOP_TARGETS = {"64bit": "x86_64-pc-windows-msvc", "arm64": "aarch64-pc-windows-msvc"}


def public_files(version):
    """The name and digest of every file of the public release, or nothing before it is out."""
    result = subprocess.run(["gh", "release", "view", f"v{version}", "--json", "isDraft,isPrerelease,assets"],
                            cwd=ROOT, capture_output=True, text=True)
    if result.returncode and result.stderr.strip() == "release not found":
        return {}
    if result.returncode:
        raise RuntimeError(f"GitHub release query failed: {result.stderr.strip()}")
    release = json.loads(result.stdout)
    if release["isDraft"] or release["isPrerelease"]:
        return {}
    return {asset["name"]: asset["digest"] for asset in release["assets"]}


def scoop_matches(manifest, version, digests):
    if not isinstance(manifest, dict) or manifest.get("version") != version:
        return False
    architecture = manifest.get("architecture")
    if not isinstance(architecture, dict):
        return False
    for key, target in SCOOP_TARGETS.items():
        download = architecture.get(key)
        name = f"mcpwiz-{version}-{target}.zip"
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
    args = parser.parse_args()
    version = manifest_version()
    if args.command == "stage-scoop":
        stage_scoop(args.index, version, json.loads(args.digests.read_text(encoding="utf-8")))
        return
    digests = public_files(version)
    if not digests:
        print(f"McpWiz v{version} is awaiting publication.", file=sys.stderr)
    elif args.digests_out:
        args.digests_out.write_text(json.dumps(digests), encoding="utf-8")
    print("true" if digests else "false")


if __name__ == "__main__":
    main()
