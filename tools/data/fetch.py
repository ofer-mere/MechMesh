#!/usr/bin/env python3
"""Fetches the files of other people that our comparisons need, and checks each one.

    python3 tools/data/fetch.py                     all files of manifest.yaml
    python3 tools/data/fetch.py recordings/         only files whose name begins so
    python3 tools/data/fetch.py --into <folder>     another folder than tools/data/fetched

The list is `manifest.yaml` beside this file. What counts is the SHA-256 of the unpacked content. A file that is
already there and right is not fetched again. Only Python's standard library is needed.

Ends with one line and a number:
  PASSED  0   every file is there and right
  FAILED  1   a file is not what the list says, or its server says that it does not exist
  NOT RUN 3   nothing was wrong, but a server did not answer, so files are missing
  2 is a mistake in the list or in the call.
"""

import argparse
import hashlib
import http.client
import http.cookiejar
import re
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
LONGEST_S = 180  # for one file
WAITS_S = (2, 10)  # before the second and the third try
GSSC = "https://gssc.esa.int/webftp/"


class Wrong(Exception):
    """The content is not what the list says."""


class NoAnswer(Exception):
    """Nothing can be said about the content."""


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
    for file in lists.get("files", []):
        for key in ("file", "source", "address", "bytes", "sha256"):
            if key not in file:
                raise ValueError(f"the entry {file.get('file', '(no name)')} has no {key!r}")
        if not all(re.fullmatch(r"[\w-][\w.-]*", part) for part in file["file"].split("/")):
            raise ValueError(f"{file['file']!r} is not a name inside the folder")
        if file["source"] not in sources:
            raise ValueError(f"{file['file']}: the source {file['source']!r} is not in the list")
        file["bytes"] = int(file["bytes"])
    return sources, lists.get("files", [])


def sha256_of(path):
    with open(path, "rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def request(address, opener=None, form=None):
    """Opens one web address. Only https, and plain http to this PC itself, which the tests use."""
    parts = urllib.parse.urlsplit(address)
    if parts.scheme != "https" and not (parts.scheme == "http" and parts.hostname == "127.0.0.1"):
        raise ValueError(f"{address} is not an https address")
    data = urllib.parse.urlencode(form).encode() if form is not None else None
    return (opener or urllib.request.build_opener()).open(address, data, timeout=SILENCE_S)


def open_gssc(path):
    """Opens a file of ESA's GNSS Science Support Centre, a Global Data Center of the IGS.

    It offers its files through a web client, for the user `anonymous` with an empty password
    (https://gssc.esa.int/activities/ftp-and-web-access-to-gnss-repository/).
    """
    folder, _, name = path.rpartition("/")
    opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))
    opener.addheaders += [("Referer", GSSC + "main.html")]
    request(GSSC + "login.html", opener).read()
    request(GSSC + "loginok.html", opener, {"username": "anonymous", "password": ""}).read()
    answer = request(GSSC + "chdir.html", opener, {"dir": folder}).read(200)
    if b"successful" not in answer:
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
    got, first = 0, True
    while piece := answer.read(PIECE):
        if time.monotonic() > end:
            raise NoAnswer(f"not finished after {LONGEST_S} s")
        if packed:
            if first and not piece.startswith(b"\x1f\x8b"):
                raise NoAnswer("the server sent something that is not a packed file")
            if unpack.eof:
                raise Wrong("there is more behind the end of the packed file")
            try:
                # One byte more than allowed is enough to see that it is too long.
                piece = unpack.decompress(piece, size + 1 - got)
            except zlib.error as error:
                raise Wrong(f"it cannot be unpacked ({error})") from None
        first = False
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
    """Fetches from one address. Afterwards `target` is there and right, or there is no file at all."""
    part = target.with_name(target.name + ".part")
    try:
        digest = hashlib.sha256()
        with open_address(address) as answer, open(part, "wb") as out:
            for piece in content(answer, address.endswith(".gz"), file["bytes"]):
                digest.update(piece)
                out.write(piece)
        if digest.hexdigest() != file["sha256"]:
            raise Wrong(f"its SHA-256 is {digest.hexdigest()}, the list says {file['sha256']}")
        part.replace(target)
    except urllib.error.HTTPError as error:
        if error.code in (404, 410):
            raise Wrong("the server says that there is no such file") from None
        raise NoAnswer(f"the server answered {error.code}") from None
    except (OSError, http.client.HTTPException) as error:  # no connection, silence, a cut connection
        raise NoAnswer(f"the server did not answer ({error or type(error).__name__})") from None
    finally:
        part.unlink(missing_ok=True)


def fetch(file, target):
    """Tries each address of a file. Returns PASSED, FAILED or NOT_RUN and says what happened."""
    name = file["file"]
    if target.exists():
        if sha256_of(target) == file["sha256"]:
            print(f"there     {name}")
            return PASSED
        print(f"changed   {name}: the copy here is not the file of the list. It is removed and fetched again")
        target.unlink()
    target.parent.mkdir(parents=True, exist_ok=True)
    result = NOT_RUN
    for key in ("address", "second_address"):
        address = file.get(key)
        for wait in (*WAITS_S, None) if address else ():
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
                    time.sleep(wait)
    return result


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
        results = [fetch(file, call.into / file["file"]) for file in files]
    except ValueError as error:
        print(f"fetch: {error}", file=sys.stderr)
        return MISTAKE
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
