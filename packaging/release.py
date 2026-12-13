"""Build and validate the allowlisted McpWiz portable release assets."""

import argparse
from collections import defaultdict
import gzip
import hashlib
import io
import json
from pathlib import Path
import re
import shutil
import stat
import struct
import subprocess
import tarfile
import tomllib
import zipfile


ROOT = Path(__file__).resolve().parents[1]
TARGETS = (
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
)
NOTICES = "THIRD_PARTY_NOTICES.md"
RUST_COPYRIGHT = "RUST-COPYRIGHT.html"
CHECKSUMS = "SHA256SUMS"
BUNDLE_MANIFEST = ROOT / "packaging/mcpb/manifest.json"
REGISTRY_ENTRY = ROOT / "server.json"
CRATES_IO = "registry+https://github.com/rust-lang/crates.io-index"


def manifest_version():
    with (ROOT / "Cargo.toml").open("rb") as manifest:
        package = tomllib.load(manifest)["package"]
    version = package["version"]
    if package["name"] != "mcpwiz" or not re.fullmatch(r"\d+\.\d+\.\d+", version, re.ASCII):
        raise ValueError("Cargo.toml must declare McpWiz and a stable MAJOR.MINOR.PATCH version")
    return version


def binary_name(target):
    return "mcpwiz.exe" if "-windows-" in target else "mcpwiz"


def asset_name(version, target):
    extension = "zip" if "-windows-" in target else "tar.gz"
    return f"mcpwiz-{version}-{target}.{extension}"


def bundle_name(version):
    return f"mcpwiz-{version}.mcpb"


def asset_names(version):
    return {asset_name(version, target) for target in TARGETS} | {bundle_name(version), "install.sh", CHECKSUMS}


def check_metadata_versions(version):
    """The bundle manifest and MCP Registry entry are released with the Cargo version."""
    bundle = json.loads(BUNDLE_MANIFEST.read_text(encoding="utf-8"))
    registry = json.loads(REGISTRY_ENTRY.read_text(encoding="utf-8"))
    identifiers = [package.get("identifier") for package in registry.get("packages", [])]
    url = f"https://github.com/BatchRouter/McpWiz/releases/download/v{version}/{bundle_name(version)}"
    if bundle.get("version") != version or registry.get("version") != version or identifiers != [url]:
        raise ValueError(f"packaging/mcpb/manifest.json and server.json must describe McpWiz {version} and {url}")


def license_files(package, folder):
    paths = set()
    declared = package.get("license_file")
    if declared:
        paths.add((folder / declared).resolve(strict=True))
    prefixes = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE")
    for path in folder.iterdir():
        if path.is_file() and path.name.upper().startswith(prefixes):
            paths.add(path.resolve(strict=True))
        if path.is_dir() and path.name.upper() == "LICENSES":
            paths.update(file.resolve(strict=True) for file in path.rglob("*") if file.is_file())
    if any(not path.is_relative_to(folder) for path in paths):
        raise ValueError(f"License path outside crate: {package['name']}")
    return sorted(paths)


def dependency_notices(target):
    output = subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target], cwd=ROOT,
    )
    metadata = json.loads(output)
    resolved = {node["id"] for node in metadata["resolve"]["nodes"]}
    packages = sorted(metadata["packages"], key=lambda package: (package["name"], package["version"]))
    lines = ["# McpWiz third-party notices", "", f"Locked Rust dependencies and upstream license texts for `{target}`.",
             "Rust standard library notices are included in `RUST-COPYRIGHT.html`.", ""]
    attributions = defaultdict(list)
    for package in packages:
        manifest = Path(package["manifest_path"]).resolve()
        if package["id"] not in resolved or manifest == ROOT / "Cargo.toml":
            continue
        name, version = package["name"], package["version"]
        if package["source"] != CRATES_IO:
            raise ValueError(f"Expected a public crates.io dependency: {name} {version}")
        sources = [path.read_text(encoding="utf-8-sig", errors="replace").strip()
                   for path in license_files(package, manifest.parent)]
        texts = {source for source in sources if source}
        if not texts:
            raise ValueError(f"Missing upstream license text: {name} {version}")
        label = f"{name} {version}"
        license_name = package.get("license") or "See license text below"
        lines.append(f"- [{label}](https://crates.io/crates/{name}/{version}) · {license_name}")
        for license_text in texts:
            attributions[license_text].append(label)
    for license_text, labels in sorted(attributions.items(), key=lambda item: (item[1], item[0])):
        lines.extend(["", "### " + ", ".join(labels), "", license_text, ""])
    return "\n".join(lines).encode("utf-8")


def check_architecture(binary, target):
    arm = target.startswith("aarch64-")
    if "-windows-" in target:
        if binary[:2] != b"MZ" or len(binary) < 64:
            raise ValueError(f"Expected a Windows executable for {target}")
        offset = struct.unpack_from("<I", binary, 60)[0]
        machine = 0xAA64 if arm else 0x8664
        signature = b"PE\0\0" + struct.pack("<H", machine)
        compatible = binary[offset:offset + 6] == signature
    elif "-linux-" in target:
        machine = 183 if arm else 62
        compatible = binary.startswith(b"\x7fELF\x02\x01") and binary[18:20] == struct.pack("<H", machine)
    else:
        cpu = 0x0100000C if arm else 0x01000007
        compatible = binary.startswith(struct.pack("<II", 0xFEEDFACF, cpu))
    if not compatible:
        raise ValueError(f"Executable architecture does not match {target}")


def build_package(target, binary, output_dir):
    binary_bytes = binary.read_bytes()
    check_architecture(binary_bytes, target)
    sysroot = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
    payload = {
        binary_name(target): (binary_bytes, 0o755),
        "LICENSE": ((ROOT / "LICENSE").read_bytes(), 0o644),
        NOTICES: (dependency_notices(target), 0o644),
        RUST_COPYRIGHT: ((sysroot / "share/doc/rust/COPYRIGHT-library.html").read_bytes(), 0o644),
    }
    output_dir.mkdir(parents=True, exist_ok=True)
    path = output_dir / asset_name(manifest_version(), target)
    if path.suffix == ".zip":
        with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            for name, (body, mode) in payload.items():
                member = zipfile.ZipInfo(name)
                member.create_system = 3
                member.external_attr = (stat.S_IFREG | mode) << 16
                archive.writestr(member, body, compress_type=zipfile.ZIP_DEFLATED)
    else:
        with path.open("wb") as stream, gzip.GzipFile(fileobj=stream, mode="wb", mtime=0) as compressed:
            with tarfile.open(fileobj=compressed, mode="w", format=tarfile.USTAR_FORMAT) as archive:
                for name, (body, mode) in payload.items():
                    member = tarfile.TarInfo(name)
                    member.size = len(body)
                    member.mode = mode
                    archive.addfile(member, io.BytesIO(body))
    return path


def checked_contents(path, target):
    executable = binary_name(target)
    expected_names = {executable, "LICENSE", NOTICES, RUST_COPYRIGHT}
    if path.suffix == ".zip":
        with zipfile.ZipFile(path) as archive:
            entries = archive.infolist()
            names = [entry.filename for entry in entries]
            if set(names) != expected_names or len(names) != len(expected_names):
                raise ValueError(f"Unexpected entries in {path.name}: {names}")
            if any(not stat.S_ISREG(entry.external_attr >> 16) for entry in entries):
                raise ValueError(f"Non-file entry in {path.name}")
            contents = {entry.filename: archive.read(entry) for entry in entries}
    else:
        with tarfile.open(path, "r:gz") as archive:
            entries = archive.getmembers()
            names = [entry.name for entry in entries]
            if set(names) != expected_names or len(names) != len(expected_names):
                raise ValueError(f"Unexpected entries in {path.name}: {names}")
            if any(not entry.isfile() for entry in entries) or archive.getmember(executable).mode != 0o755:
                raise ValueError(f"Invalid file type or executable mode in {path.name}")
            contents = {entry.name: archive.extractfile(entry).read() for entry in entries}
    check_architecture(contents[executable], target)
    if (any(not body for body in contents.values())
            or contents["LICENSE"].replace(b"\r\n", b"\n") != (ROOT / "LICENSE").read_bytes().replace(b"\r\n", b"\n")):
        raise ValueError(f"Empty file or incorrect project license in {path.name}")
    return contents


def sha256sum(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def checksum_manifest(digests):
    return "".join(f"{digest}  {name}\n" for name, digest in sorted(digests.items())).encode("ascii")


def assemble_release(dist):
    version = manifest_version()
    archives = {asset_name(version, target): target for target in TARGETS}
    entries = list(dist.iterdir())
    present = {path.name for path in entries}
    required = archives.keys() | {bundle_name(version)}
    if not required <= present <= asset_names(version) or any(
        path.is_symlink() or not path.is_file() for path in entries
    ):
        raise ValueError(f"Expected all six native archives, the MCP Bundle and only release files, found {sorted(present)}")
    for name, target in archives.items():
        checked_contents(dist / name, target)
    from mcpb import checked_bundle
    checked_bundle(dist / bundle_name(version), dist)
    shutil.copyfile(ROOT / "install.sh", dist / "install.sh")
    digests = {name: sha256sum(dist / name) for name in asset_names(version) - {CHECKSUMS}}
    (dist / CHECKSUMS).write_bytes(checksum_manifest(digests))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    version = commands.add_parser("version")
    version.add_argument("--tag", help="Require this release tag to match Cargo.toml")
    pack = commands.add_parser("pack")
    pack.add_argument("--target", required=True, choices=TARGETS)
    pack.add_argument("--binary", required=True, type=Path)
    pack.add_argument("--out", required=True, type=Path)
    assemble = commands.add_parser("assemble")
    assemble.add_argument("dist", type=Path)
    args = parser.parse_args()
    if args.command == "version":
        value = manifest_version()
        check_metadata_versions(value)
        if args.tag and args.tag != "v" + value:
            parser.error(f"Release tag {args.tag!r} does not match Cargo version {value}")
        print(value)
    elif args.command == "pack":
        print(build_package(args.target, args.binary, args.out).as_posix())
    else:
        assemble_release(args.dist)


if __name__ == "__main__":
    main()
