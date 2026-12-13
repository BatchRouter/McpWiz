"""Check that the McpWiz website's local HTML links stay within the published tree."""

import argparse
from html.parser import HTMLParser
from pathlib import Path
from urllib.parse import unquote, urlsplit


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


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    check_site(args.root.resolve())
