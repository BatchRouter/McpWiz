"""Check local website links and McpWiz's version-pinned release references."""

import argparse
from html.parser import HTMLParser
from pathlib import Path
import re
import tomllib
from urllib.parse import unquote, urlsplit


REPOSITORY = Path(__file__).resolve().parents[1]


class Links(HTMLParser):
    def __init__(self):
        super().__init__()
        self.urls = []

    def handle_starttag(self, tag, attrs):
        self.urls.extend(value for key, value in attrs if key in {"href", "src"} and value)


def check_site(root):
    index = root / "index.html"
    if not index.is_file() or index.stat().st_size == 0:
        raise ValueError(f"Missing website entry point: {index}")
    check_release_references(index.read_text(encoding="utf-8"))
    for path in sorted(root.rglob("*")):
        relative = path.relative_to(root)
        if path.is_symlink() or any(part.startswith(".") for part in relative.parts):
            raise ValueError(f"Unexpected hidden or linked website entry: {relative}")
        if not path.is_file() or path.suffix.lower() != ".html":
            continue
        links = Links()
        links.feed(path.read_text(encoding="utf-8"))
        for href in links.urls:
            url = urlsplit(href)
            if url.scheme or url.netloc or not url.path:
                continue
            ref = unquote(url.path)
            destination = root / ref.removeprefix("/McpWiz/") if ref.startswith("/McpWiz/") else path.parent / ref
            destination = destination.resolve()
            if destination.is_dir():
                destination /= "index.html"
            if not destination.is_relative_to(root) or not destination.is_file():
                raise ValueError(f"Missing local target in {relative}: {href}")


def check_release_references(html):
    with (REPOSITORY / "Cargo.toml").open("rb") as manifest:
        version = tomllib.load(manifest)["package"]["version"]
    prefix = "https://github.com/BatchRouter/McpWiz/releases/"
    tags = set(re.findall(re.escape(prefix) + r"(?:download|tag)/(v[0-9.]+)", html))
    if tags != {f"v{version}"}:
        raise ValueError(f"Expected website links pinned to v{version}, found {sorted(tags)}")
    for filename in (f"mcpwiz-{version}.mcpb", "install.sh", "SHA256SUMS", "McpWiz-Setup.ewz"):
        if f'{prefix}download/v{version}/{filename}"' not in html:
            raise ValueError(f"Missing public release link for {filename}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    check_site(args.root.resolve())
