"""Checks of fetch.py against a small server on this PC. Needs no network.

python3 -m unittest discover -s tools/data
"""

import contextlib
import errno
import gzip
import hashlib
import http.server
import io
import os
import resource
import socket
import ssl
import subprocess
import sys
import tempfile
import threading
import time
import tracemalloc
import unittest
import urllib.error
from pathlib import Path
from unittest import mock

import fetch

CONTENT = b"RINEX\n" * 5000
PACKED = gzip.compress(CONTENT, mtime=0)


class Server(http.server.BaseHTTPRequestHandler):
    """Sends `answers[path]`: (status, body), (status, body, promised length), or what a function does with the connection."""

    answers, asked = {}, []

    def do_GET(self):
        self.asked.append(self.path)
        answer = self.answers.get(self.path, (404, b""))
        if callable(answer):
            with contextlib.suppress(OSError):
                answer(self)
            return
        status, body, *length = answer
        self.send_response(status)
        self.send_header("Content-Length", str(length[0] if length else len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        self.do_GET()

    def log_message(self, *_):
        pass


class AtAServer(unittest.TestCase):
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

    def quickly(self, *extra, **keys):
        """Runs the list with short limits, and is sure that it ends soon."""
        begin = time.monotonic()
        with mock.patch.object(fetch, "LONGEST_S", 0.3):
            code = self.run_list(*extra, **keys)
        self.assertLess(time.monotonic() - begin, 5)
        return code

    def kept(self):
        return sorted(str(path.relative_to(self.into)) for path in self.into.rglob("*") if path.is_file())

    def silent_address(self):
        with socket.socket() as free:
            free.bind(("127.0.0.1", 0))
            return f"http://127.0.0.1:{free.getsockname()[1]}"


class Fetching(AtAServer):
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

    def test_a_busy_server_is_given_the_time_that_it_asks_for(self):
        for asked, waits in (("7", [7, 10]), ("9999", [60, 60]), ("3", [3, 10]), ("Sat, 02 Jan 2027 20:00:00 GMT", [2, 10])):
            Server.answers["/day.rnx.gz"] = lambda connection, asked=asked: connection.wfile.write(
                f"HTTP/1.1 429 Too Many\r\nRetry-After: {asked}\r\nContent-Length: 0\r\n\r\n".encode())
            with mock.patch.object(fetch, "WAITS_S", (2, 10)), mock.patch.object(fetch.time, "sleep") as sleep:
                self.assertEqual(self.run_list(), fetch.NOT_RUN)
            self.assertEqual([call.args[0] for call in sleep.call_args_list], waits)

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


    def test_a_full_disk_is_our_fault_and_not_the_servers(self):
        Server.answers["/day.rnx.gz"] = (200, PACKED)
        before = resource.getrlimit(resource.RLIMIT_FSIZE)
        self.addCleanup(resource.setrlimit, resource.RLIMIT_FSIZE, before)
        # No file of this process may pass 10,000 bytes: writing fails as on a full disk. The list itself is shorter.
        resource.setrlimit(resource.RLIMIT_FSIZE, (10_000, before[1]))
        self.assertEqual(self.run_list(), fetch.MISTAKE, self.said)
        self.assertIn("this PC could not", self.said)
        self.assertNotIn("answer", self.said)
        self.assertEqual(len(Server.asked), 1)
        self.assertEqual(self.kept(), [])

    def test_a_place_that_cannot_hold_the_file_is_our_fault(self):
        Server.answers["/day.rnx.gz"] = (200, PACKED)
        self.into.mkdir()
        (self.into / "a").write_text("a file where the folder should be")
        self.assertEqual(self.run_list(), fetch.MISTAKE)
        self.assertEqual(self.kept(), ["a"])
        (self.into / "b/day.rnx").mkdir(parents=True)
        self.assertEqual(self.run_list(name="b/day.rnx"), fetch.MISTAKE)
        self.assertNotIn("answer", self.said)

    def test_a_connection_that_this_pc_refuses_is_our_fault(self):
        for cause in (ssl.SSLCertVerificationError("self-signed"), OSError(errno.EMFILE, "Too many open files")):
            with mock.patch.object(fetch, "open_address", side_effect=urllib.error.URLError(cause)):
                self.assertEqual(self.run_list(), fetch.MISTAKE, self.said)
        with mock.patch.object(fetch, "open_address", side_effect=urllib.error.URLError(ConnectionRefusedError())):
            self.assertEqual(self.run_list(), fetch.NOT_RUN)

    def test_an_address_that_cannot_be_used_is_a_mistake_in_the_list(self):
        for base in (self.base + "/with space", "https://", "https://host:port", "https:/one", "https://h\u00f6st", "esa-gssc:x", "esa-gssc:/a b", "ftp://example.org"):
            self.assertEqual(self.run_list(base=base), fetch.MISTAKE, base)
            self.assertEqual(self.run_list(second=base + "/x.gz"), fetch.MISTAKE, base)
        self.assertEqual(Server.asked, [])

    def test_sizes_sums_and_names_that_make_no_sense(self):
        for size in (-5, 0, "many", "1_000"):
            self.assertEqual(self.run_list(size=size), fetch.MISTAKE, size)
        self.assertEqual(self.run_list(sha="12ab"), fetch.MISTAKE)
        self.run_list()
        text = (self.folder / "list.yaml").read_text()
        with self.assertRaisesRegex(ValueError, "twice"):
            fetch.read_list(text + "\n" + text[text.index("  - file"):])

    def test_a_dripping_server_is_stopped(self):
        def drip(connection, head):
            connection.wfile.write(head)
            for byte in PACKED * 9:
                connection.wfile.write(bytes([byte]))
                time.sleep(0.02)

        content = b"HTTP/1.1 200 OK\r\nContent-Length: %d\r\n\r\n" % len(PACKED)
        for head in (content, b"HTTP/1.1 200 OK\r\nX: "):  # in the content, and in the lines before it
            Server.answers["/day.rnx.gz"] = lambda connection, head=head: drip(connection, head)
            self.assertEqual(self.quickly(), fetch.NOT_RUN, self.said)
            self.assertIn("after 0.3 s", self.said)
            self.assertEqual(self.kept(), [])

    def test_after_the_time_for_all_files_no_try_begins(self):
        Server.answers["/day.rnx.gz"] = (200, PACKED)
        with mock.patch.object(fetch, "TOGETHER_S", -1):
            self.assertEqual(self.run_list(), fetch.NOT_RUN)
        self.assertIn("Run it again", self.said)
        self.assertEqual(Server.asked, [])

    def test_a_first_piece_of_one_byte(self):
        def one_byte_first(connection):
            connection.wfile.write(b"HTTP/1.1 200 OK\r\nContent-Length: %d\r\n\r\n" % len(PACKED) + PACKED[:1])
            time.sleep(0.2)
            connection.wfile.write(PACKED[1:])

        Server.answers["/day.rnx.gz"] = one_byte_first
        self.assertEqual(self.run_list(), fetch.PASSED, self.said)

    def test_no_link_leads_a_write_out_of_the_folder(self):
        outside = self.folder / "outside"
        outside.write_text("precious")
        (self.into / "a").mkdir(parents=True)
        Server.answers["/day.rnx.gz"] = (200, PACKED)
        for name in ("day.rnx.part", "day.rnx.0.part"):
            (self.into / "a" / name).symlink_to(outside)
        with mock.patch.object(fetch.secrets, "token_hex", return_value="0"):  # somebody guessed the name
            self.assertEqual(self.run_list(), fetch.MISTAKE)
        self.assertEqual(self.run_list(), fetch.PASSED)
        (self.into / "a/day.rnx").unlink()
        (self.into / "a/day.rnx").symlink_to(outside)
        self.assertEqual(self.run_list(), fetch.PASSED)
        self.assertEqual(outside.read_text(), "precious")
        self.assertFalse((self.into / "a/day.rnx").is_symlink())

    def test_two_runs_at_once_do_not_disturb_each_other(self):
        second = []

        def half_then_the_other_run(connection):
            connection.wfile.write(b"HTTP/1.1 200 OK\r\nContent-Length: %d\r\n\r\n" % len(PACKED) + PACKED[:60])
            Server.answers["/day.rnx.gz"] = (200, PACKED)
            time.sleep(0.2)  # the first run has written its half
            command = [sys.executable, fetch.__file__, "--manifest", str(self.folder / "list.yaml"), "--into", str(self.into)]
            second.append((subprocess.run(command, capture_output=True).returncode, (self.into / "a/day.rnx").read_bytes()))
            connection.wfile.write(PACKED[60:])

        Server.answers["/day.rnx.gz"] = half_then_the_other_run
        with mock.patch.object(fetch, "SILENCE_S", 20):
            self.assertEqual(self.run_list(), fetch.PASSED, self.said)
        self.assertEqual(second, [(fetch.PASSED, CONTENT)])
        self.assertEqual(len(Server.asked), 2)  # no try was lost
        self.assertEqual((self.into / "a/day.rnx").read_bytes(), CONTENT)
        self.assertEqual(self.kept(), ["a/day.rnx"])

    def test_what_an_ended_run_left_is_removed_and_a_young_part_is_not(self):
        (self.into / "a").mkdir(parents=True)
        for name, age in (("day.rnx.1.part", 2 * fetch.LEFT_OVER_S), ("day.rnx.2.part", 5), ("other.3.part", 2 * fetch.LEFT_OVER_S)):
            (self.into / "a" / name).write_text("half")
            os.utime(self.into / "a" / name, (time.time() - age,) * 2)
        Server.answers["/day.rnx.gz"] = (200, PACKED)
        self.assertEqual(self.run_list(), fetch.PASSED)
        self.assertEqual(self.kept(), ["a/day.rnx", "a/day.rnx.2.part", "a/other.3.part"])

    def test_a_wrong_copy_does_not_stay_when_no_server_answers(self):
        (self.into / "a").mkdir(parents=True)
        (self.into / "a/day.rnx").write_bytes(b"wrong")
        self.assertEqual(self.run_list(base=self.silent_address()), fetch.NOT_RUN)
        self.assertEqual(self.kept(), [])

    def test_a_server_that_sends_us_to_an_open_address(self):
        def elsewhere(connection):
            connection.wfile.write(b"HTTP/1.1 302 Found\r\nLocation: http://example.org/day.rnx.gz\r\nContent-Length: 0\r\n\r\n")

        Server.answers["/day.rnx.gz"] = elsewhere
        self.assertEqual(self.run_list(), fetch.NOT_RUN)
        self.assertIn("not an https address", self.said)


class TheWebClientOfEsa(AtAServer):
    """The same server plays gssc.esa.int: three pages, then the file."""

    def setUp(self):
        super().setUp()
        patch = mock.patch.object(fetch, "GSSC", self.base + "/")
        patch.start()
        self.addCleanup(patch.stop)
        Server.answers = {"/login.html": (200, b"<html>"), "/loginok.html": (200, b"<html>"), "/chdir.html": (200, b"Operation successful!"),
                          "/?download&filename=day.rnx.gz": (200, PACKED)}

    def get(self, **keys):
        return self.quickly(base="esa-gssc:", path="/gnss/day.rnx.gz", **keys)

    def test_the_way_to_a_file(self):
        self.assertEqual(self.get(), fetch.PASSED, self.said)

    def test_a_folder_or_a_file_that_is_not_there_is_a_failure(self):
        Server.answers["/chdir.html"] = (200, b"Error: file does not exist")
        self.assertEqual(self.get(), fetch.FAILED, self.said)
        Server.answers["/chdir.html"] = (200, b"Operation successful!")
        del Server.answers["/?download&filename=day.rnx.gz"]
        self.assertEqual(self.get(), fetch.FAILED, self.said)

    def test_a_folder_that_is_not_opened_for_another_reason_is_not_run(self):
        Server.answers["/chdir.html"] = (200, b"please log in")
        self.assertEqual(self.get(), fetch.NOT_RUN, self.said)

    def test_pages_without_end_and_pages_that_drip(self):
        def endless(connection):
            connection.wfile.write(b"HTTP/1.1 200 OK\r\n\r\n")
            for _ in range(300):
                connection.wfile.write(bytes(1_000_000))

        def drip(connection):
            connection.wfile.write(b"HTTP/1.1 200 OK\r\n\r\n")
            for _ in range(200):
                connection.wfile.write(b".")
                time.sleep(0.05)

        Server.answers["/login.html"] = endless
        tracemalloc.start()
        self.addCleanup(tracemalloc.stop)
        self.assertEqual(self.run_list(base="esa-gssc:", path="/gnss/day.rnx.gz"), fetch.PASSED, self.said)
        self.assertLess(tracemalloc.get_traced_memory()[1], 8_000_000)
        Server.answers["/login.html"] = drip
        self.into = self.folder / "again"
        self.assertEqual(self.get(), fetch.NOT_RUN, self.said)
        self.assertIn("had not opened the file", self.said)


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
