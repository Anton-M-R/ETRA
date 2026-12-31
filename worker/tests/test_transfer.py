"""The host must survive any byte stream that a compromised guest can send."""

import io
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import guest


def frame(body=b"", **header):
    return json.dumps(header).encode() + b"\n" + body


END = frame(end=True)


class Transfer(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.dest = self.root / "dest"
        self.dest.mkdir()

    def receive(self, stream, max_bytes=1000, max_entries=100):
        return guest.receive(io.BytesIO(stream), str(self.dest), max_bytes, max_entries)

    def test_round_trip_keeps_bytes_directories_and_execute_bits(self):
        source = self.root / "source"
        (source / "empty").mkdir(parents=True)
        (source / "a\nb").write_bytes(b"\0\xff\n")
        (source / "run").write_bytes(b"x")
        (source / "run").chmod(0o755)
        os.link(source / "run", source / "same")
        os.symlink("/etc/passwd", source / "link")
        os.mkfifo(source / "pipe")
        stream = io.BytesIO()
        guest.send(str(source), stream)

        omitted = self.receive(stream.getvalue())

        self.assertEqual({o["path"] for o in omitted}, {"link", "pipe"})
        self.assertEqual({p.name for p in self.dest.iterdir()}, {"empty", "a\nb", "run", "same"})
        self.assertEqual((self.dest / "a\nb").read_bytes(), b"\0\xff\n")
        self.assertEqual((self.dest / "run").stat().st_mode & 0o777, 0o711)
        self.assertEqual((self.dest / "run").stat().st_nlink, 1)

    def test_rejects_hostile_streams_without_writing_outside(self):
        file = {"kind": "file", "size": 1, "execute": 0}
        hostile = {
            "parent": frame(b"x", path="../evil", **file),
            "absolute": frame(b"x", path="/evil", **file),
            "dot": frame(b"x", path="./evil", **file),
            "nul": frame(b"x", path="a\0b", **file),
            "surrogate": frame(b"x", path="\ud800", **file),
            "backslash": frame(b"x", path="a\\b", **file),
            "missing parent": frame(b"x", path="a/b", **file),
            "file as parent": frame(b"x", path="a", **file) + frame(b"x", path="a/b", **file),
            "link kind": frame(path="a", kind="symlink", target="/etc"),
            "setuid": frame(b"x", path="a", kind="file", size=1, execute=0o4000),
            "negative size": frame(path="a", kind="file", size=-1, execute=0),
            "boolean size": frame(b"x", path="a", kind="file", size=True, execute=0),
            "not an object": b"[]\n",
            "deep nesting": b"[" * 20000 + b"\n",
            "long header": b" " * 100000 + b"\n",
            "short file": frame(b"", path="a", **file),
        }
        for name, stream in hostile.items():
            with self.subTest(name), self.assertRaises(guest.TransferError):
                self.receive(stream + (b"" if name == "short file" else END))
            for path in self.dest.iterdir():
                path.unlink()
        self.assertEqual([p.name for p in self.root.iterdir()], ["dest"])

    def test_requires_the_end_marker(self):
        with self.assertRaises(guest.TransferError):
            self.receive(frame(path="a", kind="directory"))

    def test_enforces_byte_and_entry_limits(self):
        big = frame(b"xxxx", path="a", kind="file", size=4, execute=0)
        self.receive(big + END, max_bytes=4)
        (self.dest / "a").unlink()
        with self.assertRaisesRegex(guest.TransferError, "limit"):
            self.receive(big + END, max_bytes=3)
        many = b"".join(frame(path=str(i), omitted="symlink") for i in range(3))
        with self.assertRaisesRegex(guest.TransferError, "limit"):
            self.receive(many + END, max_entries=2)

    def test_reports_names_the_host_cannot_store(self):
        """A second name for one path never merges with or replaces the first."""
        stream = (
            frame(path="a", kind="directory")
            + frame(b"1", path="a/f", kind="file", size=1, execute=0)
            + frame(path="a", kind="directory")
            + frame(b"2", path="a/f", kind="file", size=1, execute=0)
            + frame(path="n" * 300, kind="directory")
            + frame(b"3", path="n" * 300 + "/f", kind="file", size=1, execute=0)
            + END
        )
        omitted = self.receive(stream)
        self.assertEqual(len(omitted), 4)
        self.assertEqual((self.dest / "a/f").read_bytes(), b"1")


if __name__ == "__main__":
    unittest.main()
