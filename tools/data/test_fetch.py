"""Checks of fetch.py against a small server on this PC. Needs no network.

python3 -m unittest discover -s tools/data
"""

import contextlib
import gzip
import hashlib
import http.server
import io
import socket
import tempfile
import threading
import tracemalloc
import unittest
from pathlib import Path
from unittest import mock

import fetch

CONTENT = b"RINEX\n" * 5000
PACKED = gzip.compress(CONTENT, mtime=0)


class Server(http.server.BaseHTTPRequestHandler):
    """Sends `answers[path]`: (status, body) or (status, body, promised length)."""

    answers, asked = {}, []

    def do_GET(self):
        self.asked.append(self.path)
        status, body, *length = self.answers.get(self.path, (404, b""))
        self.send_response(status)
        self.send_header("Content-Length", str(length[0] if length else len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


class Fetching(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.into = self.folder / "into"
        Server.answers, Server.asked = {}, []
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
        threading.Thread(target=server.serve_forever, args=(0.01,), daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.base = f"http://127.0.0.1:{server.server_address[1]}"
        for name, value in (("WAITS_S", (0, 0)), ("SILENCE_S", 1)):
            patch = mock.patch.object(fetch, name, value)
            patch.start()
            self.addCleanup(patch.stop)

    def run_list(self, *extra, name="a/day.rnx", path="/day.rnx.gz", size=len(CONTENT), sha=None, base=None, second=None):
        lines = ["sources:", "  - name: s", "    cite: somebody", "files:", f"  - file: {name}", "    source: s", f"    address: {base or self.base}{path}"]
        lines += [f"    second_address: {second}"] if second else []
        lines += [f"    bytes: {size}", f"    sha256: {sha or hashlib.sha256(CONTENT).hexdigest()}"]
        (self.folder / "list.yaml").write_text("\n".join(lines), encoding="utf-8")
        out = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            code = fetch.main(["--manifest", str(self.folder / "list.yaml"), "--into", str(self.into), *extra])
        self.said = out.getvalue()
        return code

    def kept(self):
        return sorted(str(path.relative_to(self.into)) for path in self.into.rglob("*") if path.is_file())

    def silent_address(self):
        with socket.socket() as free:
            free.bind(("127.0.0.1", 0))
            return f"http://127.0.0.1:{free.getsockname()[1]}"

    def test_a_right_file_is_kept_unpacked_and_not_fetched_again(self):
        Server.answers["/day.rnx.gz"] = (200, PACKED)
        self.assertEqual(self.run_list(), fetch.PASSED)
        self.assertEqual((self.into / "a/day.rnx").read_bytes(), CONTENT)
        self.assertEqual(self.kept(), ["a/day.rnx"])
        self.assertIn("somebody", self.said)
        self.assertEqual(self.run_list(), fetch.PASSED)
        self.assertEqual(len(Server.asked), 1)

    def test_a_file_that_is_not_packed(self):
        Server.answers["/one.log"] = (200, CONTENT)
        self.assertEqual(self.run_list(name="one.log", path="/one.log"), fetch.PASSED)
        self.assertEqual(self.kept(), ["one.log"])

    def test_a_file_that_unpacks_to_more_than_the_list_says(self):
        bomb = gzip.compress(CONTENT + bytes(200_000_000), mtime=0)
        Server.answers["/day.rnx.gz"] = (200, bomb)
        tracemalloc.start()
        self.addCleanup(tracemalloc.stop)
        self.assertEqual(self.run_list(), fetch.FAILED)
        self.assertLess(tracemalloc.get_traced_memory()[1], 5_000_000)
        self.assertIn("longer than", self.said)
        self.assertEqual(self.kept(), [])

    def test_a_changed_byte(self):
        changed = bytearray(CONTENT)
        changed[777] ^= 1
        Server.answers["/day.rnx.gz"] = (200, gzip.compress(bytes(changed), mtime=0))
        self.assertEqual(self.run_list(), fetch.FAILED)
        self.assertIn("The maker may have made this file again", self.said)
        self.assertEqual(self.kept(), [])

    def test_a_shorter_file_and_bytes_behind_the_end(self):
        for body in (gzip.compress(CONTENT[:-1]), PACKED + b"more", PACKED + PACKED, PACKED[:40] + bytes(40) + PACKED[80:]):
            Server.answers["/day.rnx.gz"] = (200, body)
            self.assertEqual(self.run_list(), fetch.FAILED, self.said)
            self.assertEqual(self.kept(), [])

    def test_a_server_that_does_not_answer_is_not_run(self):
        self.assertEqual(self.run_list(base=self.silent_address()), fetch.NOT_RUN)
        self.assertIn("NOT RUN", self.said)
        self.assertEqual(self.kept(), [])

    def test_a_server_that_accepts_and_stays_silent_is_not_run(self):
        with socket.create_server(("127.0.0.1", 0)) as mute:
            self.assertEqual(self.run_list(base=f"http://127.0.0.1:{mute.getsockname()[1]}"), fetch.NOT_RUN)
        self.assertEqual(self.kept(), [])

    def test_a_cut_connection_a_busy_server_and_a_page_instead_of_the_file_are_not_run(self):
        for answer in ((200, PACKED[:50], len(PACKED)), (429, b""), (503, b""), (200, b"<html>please log in</html>")):
            Server.answers["/day.rnx.gz"] = answer
            Server.asked.clear()
            self.assertEqual(self.run_list(), fetch.NOT_RUN, self.said)
            self.assertEqual(len(Server.asked), 3)
            self.assertEqual(self.kept(), [])

    def test_a_file_that_its_server_does_not_have_is_a_failure(self):
        self.assertEqual(self.run_list(), fetch.FAILED)
        self.assertEqual(self.kept(), [])

    def test_the_second_address_helps(self):
        Server.answers["/day.rnx.gz"] = (200, PACKED)
        self.assertEqual(self.run_list(base=self.silent_address(), second=self.base + "/day.rnx.gz"), fetch.PASSED)
        self.assertEqual(self.kept(), ["a/day.rnx"])

    def test_a_changed_copy_in_the_folder_is_seen(self):
        Server.answers["/day.rnx.gz"] = (200, PACKED)
        self.run_list()
        (self.into / "a/day.rnx").write_bytes(CONTENT[:-1] + b"x")
        self.assertEqual(self.run_list(), fetch.PASSED)
        self.assertIn("changed", self.said)
        self.assertEqual((self.into / "a/day.rnx").read_bytes(), CONTENT)

    def test_mistakes_in_the_list(self):
        for name in ("../day.rnx", "/etc/day.rnx", "a/../../day.rnx", "a//day.rnx", "..", "a\\day.rnx"):
            self.assertEqual(self.run_list(name=name), fetch.MISTAKE, name)
        self.assertEqual(self.run_list(base="http://example.org"), fetch.MISTAKE)
        self.assertEqual(self.run_list(base="file://"), fetch.MISTAKE)
        self.assertEqual(self.run_list("orbits/"), fetch.MISTAKE)
        self.assertEqual(Server.asked, [])


class TheList(unittest.TestCase):
    def test_every_entry_of_our_list_is_complete(self):
        sources, files = fetch.read_list((fetch.HERE / "manifest.yaml").read_text(encoding="utf-8"))
        self.assertEqual(len({file["file"] for file in files}), len(files))
        for file in files:
            self.assertRegex(file["sha256"], "^[0-9a-f]{64}$")
            self.assertRegex(file["address"], "^(https://|esa-gssc:/)")
        for source in sources.values():
            self.assertTrue(source["licence"] and source["cite"] and source["maker"])


if __name__ == "__main__":
    unittest.main()
