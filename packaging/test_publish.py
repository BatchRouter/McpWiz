"""Exercise the release gate without sending any requests to GitHub."""

from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import publish


class ReleaseGate(unittest.TestCase):
    def setUp(self):
        temporary = TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.dist = Path(temporary.name)
        self.version = publish.manifest_version()
        self.tag = "v" + self.version
        self.setup = self.dist / "McpWiz-Setup.ewz"
        self.setup.write_bytes(b"checked installer")
        for name in publish.asset_names(self.version) - {publish.CHECKSUMS}:
            (self.dist / name).write_bytes(name.encode())
        sums = {p.name: publish.sha256sum(p) for p in self.dist.iterdir()}
        (self.dist / publish.CHECKSUMS).write_bytes(publish.checksum_manifest(sums))
        self.assets = [
            {"name": p.name, "digest": "sha256:" + publish.sha256sum(p), "state": "uploaded"}
            for p in self.dist.iterdir()
        ]
        self.complete = dict(tagName=self.tag, isDraft=True, isPrerelease=False, assets=self.assets)
        self.partial = dict(self.complete, assets=[a for a in self.assets if a["name"] != self.setup.name])
        self.gh = self.enterContext(patch.object(publish, "gh"))
        self.view = self.enterContext(patch.object(publish, "release_view"))

    def test_resume_only_missing_installer(self):
        self.view.side_effect = [self.partial, self.complete]
        publish.publish(self.dist, self.version)
        self.assertEqual(self.gh.call_count, 2)
        self.assertEqual(self.gh.call_args_list[0].args, ("release", "upload", self.tag, str(self.setup)))
        self.gh.assert_called_with("release", "edit", self.tag, "--draft=false", "--latest")

    def test_no_publication_without_verified_upload(self):
        self.view.return_value = self.partial
        with self.assertRaisesRegex(ValueError, "complete checked release"):
            publish.publish(self.dist, self.version)
        self.gh.assert_called_once_with("release", "upload", self.tag, str(self.setup))

    def test_never_replace_a_changed_remote_installer(self):
        next(a for a in self.assets if a["name"] == self.setup.name)["digest"] = "sha256:" + "0" * 64
        self.view.return_value = self.complete
        with self.assertRaisesRegex(ValueError, "differs"):
            publish.publish(self.dist, self.version)
        self.gh.assert_not_called()

    def test_local_corruption_or_omission_stops_before_upload(self):
        self.setup.write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "SHA256SUMS"):
            publish.publish(self.dist, self.version)
        self.setup.unlink()
        with self.assertRaisesRegex(ValueError, "incomplete"):
            publish.publish(self.dist, self.version)
        self.view.assert_not_called()
        self.gh.assert_not_called()
