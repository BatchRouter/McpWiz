"""Prepare the MCP Registry entry for the published McpWiz bundle."""

import argparse
import json
from pathlib import Path
import sys
from urllib.error import HTTPError
from urllib.parse import quote
from urllib.request import Request, urlopen

from publish import release_view, remote_assets
from release import REGISTRY_ENTRY, bundle_name, check_metadata_versions, manifest_version, sha256sum


REGISTRY = "https://registry.modelcontextprotocol.io"


def published_entry(name, version):
    url = f"{REGISTRY}/v0.1/servers/{quote(name, safe='')}/versions/{quote(version, safe='')}"
    try:
        with urlopen(Request(url, headers={"Accept": "application/json"}), timeout=20) as response:
            return json.loads(response.read(256 * 1024))["server"]
    except HTTPError as error:
        if error.code == 404:
            return None
        raise


def package_files(server):
    return [(package.get("identifier"), package.get("fileSha256")) for package in server.get("packages", [])]


def stamp(bundle, output):
    """Write server.json with the digest of the bundle that the public release serves."""
    version = manifest_version()
    check_metadata_versions(version)
    if bundle.name != bundle_name(version):
        raise ValueError(f"Expected {bundle_name(version)}, got {bundle.name}")
    digest = sha256sum(bundle)
    public = remote_assets(release_view(f"v{version}"), version).get(bundle.name)
    if public != f"sha256:{digest}":
        raise ValueError(f"The public release serves {public}, not the checked bundle sha256:{digest}")
    entry = json.loads(REGISTRY_ENTRY.read_text(encoding="utf-8"))
    (package,) = entry["packages"]
    package["fileSha256"] = digest
    output.write_text(json.dumps(entry, indent=2) + "\n", encoding="utf-8")

    existing = published_entry(entry["name"], version)
    if existing is None:
        print("false")
        return
    if package_files(existing) != package_files(entry):
        raise ValueError(f"{entry['name']} {version} is already in the registry with different packages")
    print(f"{entry['name']} {version} is already in the MCP Registry.", file=sys.stderr)
    print("true")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bundle", type=Path, help="The checked .mcpb from the release build")
    parser.add_argument("--out", required=True, type=Path, help="Where to write the stamped server.json")
    args = parser.parse_args()
    stamp(args.bundle, args.out)


if __name__ == "__main__":
    main()
