"""What McpWiz's website needs beyond BuildWiz's checks of every website.

pages.yml names this as its `check:`. BuildWiz runs it on the built website in SITE. A run that
publishes waits for the public release, and then shows the Scoop command when Scoop has it too.
"""

import os
from pathlib import Path
import re
import sys


sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "packaging"))
from publish import SCOOP_HIDDEN, public_files, stage_scoop
from smoke import manifest_version


def check_release_references(html):
    version = manifest_version()
    prefix = "https://github.com/BatchRouter/McpWiz/releases/"
    tags = set(re.findall(re.escape(prefix) + r"(?:download|tag)/(v[0-9.]+)", html))
    if tags != {f"v{version}"}:
        raise ValueError(f"Expected website links pinned to v{version}, found {sorted(tags)}")
    for filename in (f"mcpwiz-{version}.mcpb", "install.sh", "SHA256SUMS", "McpWiz-Setup.ewz"):
        if f'{prefix}download/v{version}/{filename}"' not in html:
            raise ValueError(f"Missing public release link for {filename}")


def main():
    site = Path(os.environ["SITE"])
    for path in sorted(site.rglob("*")):
        relative = path.relative_to(site)
        if any(part.startswith(".") for part in relative.parts):
            raise ValueError(f"Unexpected hidden website entry: {relative}")
    index = site / "index.html"
    html = index.read_text(encoding="utf-8")
    check_release_references(html)
    if html.count(SCOOP_HIDDEN) != 1:
        raise ValueError("The homepage must contain one hidden Scoop install section")
    if os.environ.get("PUBLISH") != "true":
        return
    version = manifest_version()
    own = os.environ.get("GITHUB_REPOSITORY") == "BatchRouter/McpWiz"
    digests = public_files(version) if own else {}
    if digests:
        stage_scoop(index, version, digests)
    else:
        print(f"McpWiz v{version} is awaiting publication.", file=sys.stderr)
        Path(os.environ["HOLD"]).touch()


if __name__ == "__main__":
    main()
