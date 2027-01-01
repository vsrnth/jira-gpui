import hashlib
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch
import zlib

from ui.verify_desktop_evidence import verify


def png(width, height):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0)
    rows = (b"\0" + b"\x80" * width) * height
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


class DesktopEvidence(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "visual-evidence.json"
        self.env = dict(kind="device", name="macOS at 2×", width=1360, height=800)
        self.image = self.save("result.png", png(2720, 1600), kind="image", role="result")
        self.check = dict(id="desk", status="pass", state="Reader", observed="Fits",
                          environment=self.env, steps=["Open issue"], artifacts=[self.image])
        self.receipt = dict(
            schemaVersion="uizze.visual-evidence.v1", platform="macos", scope="Desktop",
            comparison="existing-system", baseline="Original desktop", unresolved=[],
            sources=[self.save("view.rs", b"fn view() {}")],
            requiredChecks=[dict(id="desk", kind="visual")], checks=[self.check],
        )

    def save(self, name, data, **fields):
        (self.path.parent / name).write_bytes(data)
        return dict(path=name, sha256=hashlib.sha256(data).hexdigest(), **fields)

    def run_check(self):
        self.path.write_text(json.dumps(self.receipt))
        return verify(self.path)

    def test_native_images_and_optional_before(self):
        before = self.save("old.png", png(2720, 1600), kind="image", role="previous desktop pass")
        self.check["artifacts"].append(before)
        self.assertIn("2 PNGs", self.run_check())
        (self.path.parent / "old.png").write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "old.png"):
            self.run_check()
        self.check["artifacts"].pop()
        self.receipt["platform"] = "linux-wayland"
        self.env.update(name="Linux Wayland at 1.25x", width=2176, height=1280)
        self.assertIn("linux-wayland", self.run_check())

    def test_rejects_incomplete_or_invalid_evidence(self):
        for record, key, bad in [
            (self.receipt, "platform", "web"), (self.receipt, "unresolved", ["blocked"]),
            (self.receipt, "requiredChecks", [dict(id="missing", kind="visual")]),
            (self.receipt, "checks", [self.check, self.check]), (self.receipt, "sources", []),
            (self.check, "artifacts", [self.image, dict(self.image, role="before")]),
            (self.check, "status", "blocked"), (self.check, "steps", []), (self.check, "observed", ""),
            (self.env, "kind", "browser"), (self.env, "width", 1440), (self.env, "name", "macOS 1×"),
            (self.image, "path", "missing.png"), (self.image, "role", "before"),
            (self.image, "sha256", "0" * 64), (self.receipt["sources"][0], "sha256", "0" * 64),
        ]:
            with self.subTest(key=key, value=bad), patch.dict(record, {key: bad}):
                with self.assertRaises(ValueError):
                    self.run_check()

    def test_truncated_image_with_correct_hash(self):
        self.image.update(self.save("result.png", png(2720, 1600)[:-12]))
        with self.assertRaisesRegex(ValueError, "Invalid PNG"):
            self.run_check()
