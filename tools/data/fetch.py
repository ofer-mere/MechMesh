#!/usr/bin/env python3
"""Fetches the files of other people that our comparisons need, and checks each one.

    python3 tools/data/fetch.py                     all files of manifest.yaml
    python3 tools/data/fetch.py recordings/         only files whose name begins so
    python3 tools/data/fetch.py --into <folder>     another folder than tools/data/fetched

The list is `manifest.yaml` beside this file. What counts is the SHA-256 of the unpacked content. A file that is
already there and right is not fetched again. Only Python's standard library is needed. For Linux.

Ends with one line and a number:
  PASSED  0   every file is there and right
  FAILED  1   a file is not what the list says, or its server says that it does not exist
  NOT RUN 3   nothing was wrong, but a server did not answer, so files are missing
  MISTAKE 2   the fault is on this side: in the list, in the call, or this PC cannot keep the files (a full disk)
"""

import argparse
import contextlib
import errno
import hashlib
import http.client
import http.cookiejar
import re
import secrets
import signal
import ssl
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
PASSED, FAILED, MISTAKE, NOT_RUN = 0, 1, 2, 3
PIECE = 64 * 1024
SILENCE_S = 30  # a server that sends nothing for so long does not answer
LONGEST_S = 180  # until a server has opened one file, and again until it has sent it
TOGETHER_S = 900  # for all files: after it no new try begins
LEFT_OVER_S = 3600  # a part of a file that is so old belongs to a run that was ended
PAGE = 1024 * 1024  # more is never read of a page that is not the file itself
WAITS_S = (2, 10)  # before the second and the third try
ASKED_WAIT_S = 60  # as long at most we wait when a busy server says how long
GSSC = "https://gssc.esa.int/webftp/"


class Wrong(Exception):
    """The content is not what the list says."""


class NoAnswer(Exception):
    """Nothing can be said about the content."""

    wait = 0  # seconds that the server asked for


class Mistake(Exception):
    """The fault is on this side, so trying again does not help."""


@contextlib.contextmanager
def talking():
    """Only what the connection does stands inside this, never work on files of this PC: an error here is the server's."""
    try:
        yield
    except urllib.error.HTTPError as error:
        if error.code in (400, 404, 410):
            raise Wrong(f"the server says that there is no such file ({error.code})") from None
        busy = NoAnswer(f"the server answered {error.code}")
        if re.fullmatch(r"\d{1,6}", asked := error.headers.get("Retry-After") or ""):
            busy.wait = min(int(asked), ASKED_WAIT_S)
        raise busy from None
    except http.client.InvalidURL as error:
        raise Mistake(f"the address cannot be used ({error})") from None
    except (OSError, http.client.HTTPException) as error:  # no connection, silence, a cut connection
        cause = error.reason if isinstance(getattr(error, "reason", None), OSError) else error
        if isinstance(cause, ssl.SSLCertVerificationError):
            raise Mistake(f"the certificate of the server is not accepted ({cause})") from None
        if getattr(cause, "errno", None) in (errno.EMFILE, errno.ENFILE, errno.ENOMEM):
            raise Mistake(f"this PC cannot open a connection ({cause})") from None
        raise NoAnswer(f"the server did not answer ({error or type(error).__name__})") from None


@contextlib.contextmanager
def at_most(seconds):
    """Ends what stands inside it after that time, also when a server sends one byte now and then."""

    def stop(*_):
        raise NoAnswer(f"the server had not opened the file after {seconds} s")

    before = signal.signal(signal.SIGALRM, stop)
    signal.setitimer(signal.ITIMER_REAL, seconds)
    try:
        yield
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, before)


def check_address(address):
    """Only https, and plain http to this PC itself, which the tests use."""
    parts = urllib.parse.urlsplit(address)
    if not re.fullmatch(r"[!-~]+", address) or not parts.hostname or parts.port == 0:  # `port` refuses what is no number
        raise ValueError(f"{address!r} is not a web address")
    if parts.scheme != "https" and not (parts.scheme == "http" and parts.hostname == "127.0.0.1"):
        raise ValueError(f"{address} is not an https address")


class SameRules(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request, answer, code, message, headers, address):
        try:
            check_address(address)
        except ValueError as error:
            raise NoAnswer(f"the server sent us on, but {error}") from None
        return super().redirect_request(request, answer, code, message, headers, address)


def read_list(text):
    """Reads the small part of YAML that manifest.yaml uses: named lists of entries with one value on each line."""
    lists, entries, entry = {}, None, None
    for number, line in enumerate(text.splitlines(), 1):
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        if found := re.fullmatch(r"(\w+):", line):
            entries = lists.setdefault(found[1], [])
            entry = None
        elif entries is not None and (found := re.fullmatch(r"  (- |  )(\w+): (.+)", line)):
            if found[1] == "- ":
                entry = {}
                entries.append(entry)
            if entry is None or found[2] in entry:
                raise ValueError(f"line {number} of the list: an entry begins with '- ', and names each key once")
            entry[found[2]] = found[3].strip().strip('"')
        else:
            raise ValueError(f"line {number} of the list is not understood: {line!r}")
    sources = {source["name"]: source for source in lists.get("sources", [])}
    seen = set()
    for file in lists.get("files", []):
        for key in ("file", "source", "address", "bytes", "sha256"):
            if key not in file:
                raise ValueError(f"the entry {file.get('file', '(no name)')} has no {key!r}")
        if not all(re.fullmatch(r"[\w-][\w.-]*", part) for part in file["file"].split("/")):
            raise ValueError(f"{file['file']!r} is not a name inside the folder")
        if file["source"] not in sources:
            raise ValueError(f"{file['file']}: the source {file['source']!r} is not in the list")
        if file["file"] in seen:
            raise ValueError(f"{file['file']} stands in the list twice")
        seen.add(file["file"])
        if not re.fullmatch(r"[1-9]\d{0,11}", file["bytes"]) or not re.fullmatch(r"[0-9a-f]{64}", file["sha256"]):
            raise ValueError(f"{file['file']}: 'bytes' is a number above 0, and 'sha256' has 64 signs from 0 to 9 and a to f")
        file["bytes"] = int(file["bytes"])
        for address in (file["address"], file.get("second_address")):
            if address and not re.fullmatch(r"esa-gssc:(/[\w.-]+)+", address):
                check_address(address)
    return sources, lists.get("files", [])


def sha256_of(path):
    digest = hashlib.sha256()
    with open(path, "rb") as file:
        while piece := file.read(PIECE):
            digest.update(piece)
    return digest.hexdigest()


def request(address, opener=None, form=None):
    """Opens one web address."""
    data = urllib.parse.urlencode(form).encode() if form is not None else None
    return (opener or urllib.request.build_opener(SameRules)).open(address, data, timeout=SILENCE_S)


def open_gssc(path):
    """Opens a file of ESA's GNSS Science Support Centre, a Global Data Center of the IGS.

    It offers its files through a web client, for the user `anonymous` with an empty password
    (https://gssc.esa.int/activities/ftp-and-web-access-to-gnss-repository/).
    """
    folder, _, name = path.rpartition("/")
    opener = urllib.request.build_opener(SameRules, urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
    opener.addheaders += [("Referer", GSSC + "main.html")]
    said = b""
    for page, form in (("login", None), ("loginok", {"username": "anonymous", "password": ""}), ("chdir", {"dir": folder})):
        with request(f"{GSSC}{page}.html", opener, form) as answer:
            said = answer.read(PAGE)
    if b"does not exist" in said:
        raise Wrong("the server says that there is no such folder")
    if b"successful" not in said:
        raise NoAnswer("the server did not open the folder")
    return request(GSSC + "?download&filename=" + urllib.parse.quote(name), opener)


def open_address(address):
    if address.startswith("esa-gssc:"):
        return open_gssc(address.removeprefix("esa-gssc:"))
    return request(address)


def content(answer, packed, size):
    """Gives the unpacked content in pieces, and stops as soon as it is longer than the list says."""
    end = time.monotonic() + LONGEST_S
    unpack = zlib.decompressobj(wbits=31) if packed else None
    got, begin = 0, b""
    while True:
        with talking():
            piece = answer.read1(PIECE)  # what is there now, so that the clock is looked at while little arrives
        if not piece:
            break
        if time.monotonic() > end:
            raise NoAnswer(f"not finished after {LONGEST_S} s")
        if packed:
            if begin is not None:  # until the first two bytes are there
                begin += piece
                if not begin.startswith(b"\x1f\x8b"[: len(begin)]):
                    raise NoAnswer("the server sent something that is not a packed file")
                if len(begin) < 2:
                    continue
                piece, begin = begin, None
            if unpack.eof:
                raise Wrong("there is more behind the end of the packed file")
            try:
                # One byte more than allowed is enough to see that it is too long.
                piece = unpack.decompress(piece, size + 1 - got)
            except zlib.error as error:
                raise Wrong(f"it cannot be unpacked ({error})") from None
        got += len(piece)
        if got > size:
            raise Wrong(f"it is longer than the {size} bytes of the list")
        yield piece
    if getattr(answer, "length", None):  # what the server promised and did not send
        raise NoAnswer("the connection was cut")
    if packed and unpack.unused_data:
        raise Wrong("there is more behind the end of the packed file")
    if got < size:
        raise Wrong(f"it has {got} bytes, the list says {size}")


def fetch_once(address, file, target):
    """Fetches from one address. Afterwards `target` is there and right, or it is as it was before."""
    with talking(), at_most(LONGEST_S):
        answer = open_address(address)
    # A new name for each try, and a file that must not exist yet: two runs never share it, and no link is followed.
    part = target.with_name(f"{target.name}.{secrets.token_hex(8)}.part")
    with answer:
        try:
            digest = hashlib.sha256()
            with open(part, "xb") as out:
                for piece in content(answer, address.endswith(".gz"), file["bytes"]):
                    digest.update(piece)
                    out.write(piece)
            if digest.hexdigest() != file["sha256"]:
                raise Wrong(f"its SHA-256 is {digest.hexdigest()}, the list says {file['sha256']}")
            part.replace(target)
        finally:
            part.unlink(missing_ok=True)


def fetch(file, target, end):
    """Makes one file right. Returns PASSED, FAILED or NOT_RUN. A wrong copy stays only until the right one is there."""
    name = file["file"]
    there = target.exists() or target.is_symlink()
    if there:
        if target.exists() and sha256_of(target) == file["sha256"]:
            print(f"there     {name}")
            return PASSED
        print(f"changed   {name}: the copy here is not the file of the list. It is fetched again")
    target.parent.mkdir(parents=True, exist_ok=True)
    for left in target.parent.glob("*.part"):
        if left.name.startswith(target.name + ".") and time.time() - left.lstat().st_mtime > LEFT_OVER_S:
            left.unlink(missing_ok=True)
    result = try_addresses(file, target, end)
    if there and result != PASSED:
        target.unlink(missing_ok=True)
        print(f"removed   {name}: the wrong copy")
    return result


def try_addresses(file, target, end):
    name, result = file["file"], NOT_RUN
    for key in ("address", "second_address"):
        address = file.get(key)
        for wait in (*WAITS_S, None) if address else ():
            if time.monotonic() > end:
                print(f"no time   {name}: all files together took more than {TOGETHER_S} s. Run it again to go on")
                return result
            try:
                fetch_once(address, file, target)
                print(f"fetched   {name}")
                return PASSED
            except Wrong as error:
                print(f"WRONG     {name}: {error}\n          {address}\n          The maker may have made this file again. Nothing was kept. A person decides whether the list changes")
                result = FAILED
                break
            except NoAnswer as error:
                print(f"no answer {name}: {error}\n          {address}")
                if wait is not None:
                    time.sleep(max(wait, error.wait))
    return result


def mistake(what):
    print(f"MISTAKE   {what}")
    return MISTAKE


def main(arguments=None):
    parser = argparse.ArgumentParser(description="Fetches and checks the files of manifest.yaml.")
    parser.add_argument("names", nargs="*", help="only files whose name begins so")
    parser.add_argument("--into", type=Path, default=HERE / "fetched", help="the folder for the files")
    parser.add_argument("--manifest", type=Path, default=HERE / "manifest.yaml")
    call = parser.parse_args(arguments)
    try:
        sources, files = read_list(call.manifest.read_text(encoding="utf-8"))
        files = [file for file in files if not call.names or file["file"].startswith(tuple(call.names))]
        if not files:
            raise ValueError("no file of the list has such a name")
        end = time.monotonic() + TOGETHER_S
        results = [fetch(file, call.into / file["file"], end) for file in files]
    except (ValueError, Mistake) as error:
        return mistake(error)
    except OSError as error:  # not from a server: `talking` keeps those
        return mistake(f"this PC could not read or keep a file: {error}")
    for name in sorted({file["source"] for file in files}):
        print(f"cite      {name}: {sources[name]['cite']}")
    counts = f"{results.count(PASSED)} of {len(files)} files are there and right"
    if FAILED in results:
        print(f"FAILED    {counts}, {results.count(FAILED)} are wrong")
        return FAILED
    if NOT_RUN in results:
        print(f"NOT RUN   {counts}, for the others no server answered")
        return NOT_RUN
    print(f"PASSED    {counts}")
    return PASSED


if __name__ == "__main__":
    sys.exit(main())
