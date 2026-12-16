import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from release import FILES, metadata, verify


class ReleaseTests(unittest.TestCase):
    def test_channels(self):
        changes = "## 1.2.3\n\nnew\n## 1.2.2\nold"
        self.assertEqual(metadata("1.2.3", changes, True), ("v1.2.3", "new"))
        self.assertEqual(metadata("1.2.3", changes, False), ("v1.2.3-dev", "new"))
        for bad in ("1.2.4", "01.2.3", "1.2", "1.2.3-dev"):
            with self.assertRaises(ValueError):
                metadata(bad, changes, False)

    def test_mixed_or_corrupt_packages(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            sums = ""
            packages = {}
            for name in FILES:
                data = name.encode()
                (root/name).write_bytes(data)
                digest = hashlib.sha256(data).hexdigest()
                packages[name] = {"bytes": len(data), "sha256": digest}
                sums += f"{digest}  {name}\n"
            (root/"verification.json").write_text(json.dumps({"version":"1.2.3-dev","packages":packages}))
            (root/"SHA256SUMS").write_text(sums)
            self.assertEqual(verify(root, "v1.2.3-dev"), sums)
            with self.assertRaises(ValueError):
                verify(root, "v1.2.3")
            (root/FILES[0]).write_bytes(b"tampered")
            with self.assertRaises(ValueError):
                verify(root, "v1.2.3-dev")


if __name__ == "__main__":
    unittest.main()
