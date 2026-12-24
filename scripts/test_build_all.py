#!/usr/bin/env python3
"""Isolated orchestration tests; no real packages, credentials or installed apps."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent


class BuildAllTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="ShareScreen-build-flow-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        (self.root / "scripts").mkdir()
        (self.root / "dist").mkdir()
        shutil.copyfile(ROOT / "scripts/build_all.sh", self.root / "scripts/build_all.sh")
        (self.root / "scripts/test_build_all.py").write_text("# Fixture: orchestration tests already run by the outer test.\n")
        shutil.copyfile(ROOT / "VERSION", self.root / "VERSION")
        shutil.copyfile(ROOT / "Cargo.toml", self.root / "Cargo.toml")
        self.receipt = self.root / "dist/verification.json"
        self.receipt.write_text('"old receipt"')
        self.environment = {**os.environ, "SHARESCREEN_LLVM_MINGW": str(self.root / "toolchain"), "SHARESCREEN_HOST_CXX": "c++"}

    def test_verified_archive_rejects_mixed_pair(self):
        from archive_release import archive, PACKAGES
        import hashlib
        root = self.root / "dist"
        for name in PACKAGES:
            (root / name).write_bytes(name.encode())
        self.receipt.write_text(json.dumps({"version":"0.13.0-dev","packages":{
            name:{"sha256":hashlib.sha256(name.encode()).hexdigest()} for name in PACKAGES}}))
        saved = archive(root)
        self.assertEqual(saved,archive(root))
        (root / PACKAGES[0]).write_bytes(b"changed")
        with self.assertRaises(ValueError):
            archive(root)
        self.assertEqual((saved / PACKAGES[0]).read_bytes(),PACKAGES[0].encode())

    def run_build(self):
        return subprocess.run(["bash", "scripts/build_all.sh"], cwd=self.root, env=self.environment, capture_output=True, text=True)

    def test_stable_release_without_identity_fails_before_packaging(self):
        self.environment["SHARESCREEN_REQUIRE_STABLE_SIGNATURE"] = "1"
        self.environment.pop("SHARESCREEN_MAC_SIGN_IDENTITY", None)
        result = self.run_build()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("固定簽章", result.stderr)
        self.assertFalse(self.receipt.exists())
        self.assertFalse((self.root / "dist/.build-all-lock").exists())

    def test_existing_lock_preserves_previous_receipt(self):
        (self.root / "dist/.build-all-lock").mkdir()
        result = self.run_build()
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.receipt.read_text(), '"old receipt"')
        self.assertTrue((self.root / "dist/.build-all-lock").is_dir())

    def test_preflight_failure_removes_stale_receipt_and_own_lock(self):
        result = self.run_build()
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(self.receipt.exists())
        self.assertFalse((self.root / "dist/.build-all-lock").exists())
        status = json.loads((self.root / "dist/build-status.json").read_text())
        self.assertEqual(status, {"state": "failed", "stage": "建置環境檢查"})

    def test_success_runs_stages_in_order_and_publishes_completion_last(self):
        compiler = self.root / "toolchain/bin/x86_64-w64-mingw32-clang"
        compiler.parent.mkdir(parents=True)
        compiler.write_text("#!/bin/sh\nexit 0\n")
        compiler.chmod(0o755)
        stages = ["verify", "check_receiver_geometry", "make_windows", "make_app", "make_mac_dmg"]
        for name in stages:
            (self.root / f"scripts/{name}.sh").write_text(f"#!/bin/bash\nprintf '%s\\n' '{name}' >> dist/order.txt\n")
        (self.root / "scripts/check_distribution.py").write_text(
            "from pathlib import Path\n"
            "with Path('dist/order.txt').open('a') as f: f.write('check_distribution\\n')\n"
            "Path('dist/verification.json').write_text('{}')\n")
        result = self.run_build()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / "dist/order.txt").read_text().splitlines(), stages + ["check_distribution"])
        self.assertEqual(json.loads((self.root / "dist/build-status.json").read_text()), {"state":"complete", "stage":"完成"})
        self.assertTrue(self.receipt.exists())
        self.assertFalse((self.root / "dist/.build-all-lock").exists())

    def test_a_clean_commit_that_passed_verify_is_not_tested_again(self):
        compiler = self.root / "toolchain/bin/x86_64-w64-mingw32-clang"
        compiler.parent.mkdir(parents=True)
        compiler.write_text("#!/bin/sh\nexit 0\n")
        compiler.chmod(0o755)
        stages = ["verify", "check_receiver_geometry", "make_windows", "make_app", "make_mac_dmg"]
        for name in stages:
            (self.root / f"scripts/{name}.sh").write_text(f"#!/bin/bash\nprintf '%s\\n' '{name}' >> dist/order.txt\n")
        (self.root / "scripts/check_distribution.py").write_text("from pathlib import Path\nPath('dist/verification.json').write_text('{}')\n")
        (self.root / ".gitignore").write_text("/dist/\n/target/\n/toolchain/\n")
        git = lambda *args: subprocess.run(["git", *args], cwd=self.root, check=True, capture_output=True, text=True).stdout.strip()
        git("init", "-q")
        git("add", "-A")
        git("-c", "user.name=t", "-c", "user.email=t@example.invalid", "commit", "-q", "-m", "fixture")
        (self.root / "target").mkdir()
        (self.root / "target/verified-tree").write_text(git("rev-parse", "HEAD^{tree}") + "\n")
        result = self.run_build()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("verify", (self.root / "dist/order.txt").read_text().splitlines())
        # An uncommitted change is not what passed: verify runs again.
        (self.root / "dist/order.txt").unlink()
        (self.root / "VERSION").write_text((self.root / "VERSION").read_text())
        (self.root / "scripts/extra.txt").write_text("new\n")
        result = self.run_build()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / "dist/order.txt").read_text().splitlines()[0], "verify")

    def test_cargo_version_mismatch_fails_preflight(self):
        compiler = self.root / "toolchain/bin/x86_64-w64-mingw32-clang"
        compiler.parent.mkdir(parents=True)
        compiler.write_text("#!/bin/sh\nexit 0\n")
        compiler.chmod(0o755)
        (self.root / "VERSION").write_text("99.0.0\n")
        result = self.run_build()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Cargo.toml workspace version must equal VERSION", result.stderr)
        self.assertFalse(self.receipt.exists())
        status = json.loads((self.root / "dist/build-status.json").read_text())
        self.assertEqual(status, {"state": "failed", "stage": "建置環境檢查"})

    def test_failed_stage_stops_before_packaging_and_keeps_failure_status(self):
        compiler = self.root / "toolchain/bin/x86_64-w64-mingw32-clang"
        compiler.parent.mkdir(parents=True)
        compiler.write_text("#!/bin/sh\nexit 0\n")
        compiler.chmod(0o755)
        (self.root / "scripts/verify.sh").write_text("#!/bin/bash\nexit 7\n")
        (self.root / "scripts/check_receiver_geometry.sh").write_text("#!/bin/bash\ntouch dist/should-not-exist\n")
        result = self.run_build()
        self.assertEqual(result.returncode, 7)
        self.assertFalse((self.root / "dist/should-not-exist").exists())
        self.assertFalse(self.receipt.exists())
        self.assertFalse((self.root / "dist/.build-all-lock").exists())
        self.assertEqual(json.loads((self.root / "dist/build-status.json").read_text()), {"state": "failed", "stage": "程式測試"})
        self.assertIn("建置未完成：程式測試。", result.stderr)


if __name__ == "__main__":
    unittest.main()
