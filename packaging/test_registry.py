"""Check the Registry job and bundle digest offline with a synthetic release."""

from contextlib import redirect_stderr, redirect_stdout
import hashlib
from io import StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import registry


class Publication(unittest.TestCase):
    def test_only_checked_version_tags_publish_even_after_reuse(self):
        # A skipped upstream job normally skips all descendants. A cancellation
        # predicate overrides that default, so require both direct results too.
        source = (registry.ROOT / ".github/workflows/build.yml").read_text(encoding="utf-8")
        job = source.split("\n  registry:\n", 1)[1]
        self.assertIn("    needs: [app, checks]\n", job)
        condition = job.split("\n    if: >-\n", 1)[1].split("\n    runs-on:", 1)[0]
        self.assertCountEqual(
            [part.strip() for part in condition.split("&&")],
            ["!cancelled()", "needs.app.result == 'success'", "needs.checks.result == 'success'",
             "github.repository == 'BatchRouter/McpWiz'", "github.event_name == 'push'",
             "startsWith(github.ref, 'refs/tags/v')"],
        )

    def test_publish_only_the_bundle_that_github_serves(self):
        name = f"mcpwiz-{registry.manifest_version()}.mcpb"
        with TemporaryDirectory() as tmp:
            bundle, out = Path(tmp) / name, Path(tmp) / "server.json"
            bundle.write_bytes(b"synthetic bundle")
            digest = hashlib.sha256(bundle.read_bytes()).hexdigest()
            with (patch.object(registry, "public_files", return_value={name: "sha256:" + digest}),
                  patch.object(registry, "published_entry", return_value=None) as existing):
                with redirect_stdout(StringIO()) as result:
                    registry.stamp(bundle, out)
                self.assertEqual(result.getvalue().strip(), "false")
                stamped = json.loads(out.read_text(encoding="utf-8"))
                self.assertEqual(stamped["packages"][0]["fileSha256"], digest)
                self.assertEqual(stamped["packages"][0]["identifier"],
                                 f"https://github.com/BatchRouter/McpWiz/releases/download/v{stamped['version']}/{name}")
                existing.assert_called_once_with(stamped["name"], stamped["version"])
                existing.return_value = stamped
                with redirect_stdout(StringIO()) as result, redirect_stderr(StringIO()):
                    registry.stamp(bundle, out)
                self.assertEqual(result.getvalue().strip(), "true")
                stamped["packages"][0]["fileSha256"] = "a" * 64
                with self.assertRaisesRegex(ValueError, "different packages"):
                    registry.stamp(bundle, out)
                bundle.write_bytes(b"different bundle")
                with self.assertRaisesRegex(ValueError, "public release"):
                    registry.stamp(bundle, out)


if __name__ == "__main__":
    unittest.main()
