#!/usr/bin/env python3
"""What real u-blox receivers report, read from the fetched recordings. Standard library only.

    python3 tools/data/fetch.py
    python3 tools/data/measured.py [folder that fetch.py filled]

Prints, for every recording: the reported accuracy against the DOP and the signal, how it grows without a fix, the
signal by elevation, the flags of a known time, and the texts of MON-VER. Then how many recordings agree. A value that
few recordings show belongs in no definition. The last table is NAV-CLOCK, from these and two more recordings.

"4 of 7" means nothing when some recordings are missing. So every recording of manifest.yaml must be there and right;
else nothing is counted. Ends with 0 printed, 1 a recording is not that of the list, 3 a recording is missing.
"""
import collections
import re
import statistics
import struct
import sys
from pathlib import Path

import fetch

BANDS = (0, 15, 30, 45, 60, 75, 91)


def frames(data):
    """(class, id, payload) of every UBX message with a right checksum."""
    at = 0
    while (at := data.find(b"\xb5\x62", at)) >= 0 and at + 8 <= len(data):
        size = data[at + 4] | data[at + 5] << 8
        end = at + 6 + size
        if end + 2 <= len(data):
            a = b = 0
            for byte in data[at + 2:end]:
                a = (a + byte) & 255
                b = (b + a) & 255
            if (a, b) == (data[end], data[end + 1]):
                yield data[at + 2], data[at + 3], data[at + 6:end]
                at = end + 2
                continue
        at += 2


def named(data):
    """Chip, firmware and protocol as the head of a recording names them. No serial numbers, no places."""
    head = b"\n".join(line for line in data[:20000].split(b"\n") if line.startswith(b"#")).decode("ascii", "replace")
    return list(dict.fromkeys(x.strip() for x in re.findall(r"Chipset: *[^\n{]{1,60}|FWVER=[^,\"\n]{1,20}|PROTVER=[^,\"\n]{1,10}|MOD=[^,\"\n]{1,20}", head)))


def read(data):
    """Epochs {time of week: {pvt, dop, sats}} in the order of the recording, the texts of MON-VER, other set-up answers."""
    epochs, version, blocks = {}, [], {}
    for group, kind, body in frames(data):
        if group == 1 and len(body) >= 18 and kind in (0x07, 0x04, 0x35):
            epoch = epochs.setdefault(struct.unpack_from("<I", body)[0], {})
            if kind == 0x07 and len(body) >= 84:
                epoch["pvt"] = dict(valid=body[11], time_ns=struct.unpack_from("<I", body, 12)[0], fix=body[20], flags=body[21],
                                    flags2=body[22], h=struct.unpack_from("<I", body, 40)[0] / 1000, v=struct.unpack_from("<I", body, 44)[0] / 1000,
                                    s=struct.unpack_from("<I", body, 68)[0] / 1000)
            elif kind == 0x04:
                epoch["dop"] = dict(zip("gptvhne", (x / 100 for x in struct.unpack_from("<7H", body, 4))))
            elif kind == 0x35 and len(body) >= 8 + 12 * body[5]:
                sats = [struct.unpack_from("<BBBbhhI", body, 8 + 12 * i) for i in range(body[5])]
                epoch["sats"] = [(el, cno, bool(flags & 8)) for system, _, cno, el, _, _, flags in sats if system != 1]  # 1: SBAS
        elif (group, kind) == (0x0A, 0x04) and len(body) >= 40 and not version:
            cut = [body[:30], body[30:40]] + [body[i:i + 30] for i in range(40, len(body), 30)]
            version = [part.split(b"\0")[0].decode("ascii", "replace").strip() for part in cut]
        elif group == 0x06 and body:
            blocks.setdefault(kind, body)
    return epochs, version, blocks


def accuracy(epochs):
    """Medians over the 3D epochs with satellites and DOP: signal of the used ones, accuracy over DOP, time accuracy."""
    rows, aided = [], 0
    for epoch in epochs.values():
        pvt, dop, used = epoch.get("pvt"), epoch.get("dop"), [cno for _, cno, use in epoch.get("sats", []) if use]
        if pvt and dop and used and pvt["fix"] == 3 and 0 < dop["h"] <= 50 and dop["v"] > 0 and dop["p"] > 0:
            rows.append((statistics.mean(used), pvt["h"] / dop["h"], pvt["v"] / dop["v"], pvt["s"] / dop["p"], pvt["time_ns"]))
            aided += bool(pvt["flags"] & 0xC0)  # position from the carrier phase, with a base station
    return (len(rows), aided, *map(statistics.median, zip(*rows))) if rows else None


def growth(epochs):
    """Each stretch of at least 5 epochs without a fix: seconds, growth of the speed accuracy in m/s2, largest values."""
    out, run = [], []
    for tow, epoch in [*epochs.items(), (None, {"pvt": {"fix": 3}})]:
        pvt = epoch.get("pvt")
        if pvt and pvt["fix"] == 0:
            run.append((tow / 1000, pvt))
        elif pvt:
            if len(run) >= 5 and run[-1][0] > run[0][0]:
                seconds = run[-1][0] - run[0][0]
                out.append((seconds, (run[-1][1]["s"] - run[0][1]["s"]) / seconds, *(max(p[k] for _, p in run) for k in "shv")))
            run = []
    return out


def signal(epochs):
    """Mean signal and count for every band of elevation, over satellites that have a signal."""
    seen = collections.defaultdict(list)
    for epoch in epochs.values():
        for el, cno, _ in epoch.get("sats", []):
            if cno > 0 and 0 <= el <= 90:
                seen[next(i for i, top in enumerate(BANDS[1:]) if el < top)].append(cno)
    return [(statistics.mean(seen[i]), len(seen[i])) if seen[i] else None for i in range(len(BANDS) - 1)]


def clock(data):
    """NAV-CLOCK with a 2D or 3D fix and without one: {True or False: [(tAcc ns, fAcc ps/s, byte of the message)]}."""
    fixes, seen, at = {}, [], 0
    for group, kind, body in frames(data):
        place = {0x07: 20, 0x06: 10, 0x03: 4}.get(kind)  # where PVT, SOL and STATUS say which fix it is
        if group == 1 and place and len(body) > place:
            fixes[struct.unpack_from("<I", body)[0]] = body[place] in (2, 3, 4)
        elif (group, kind) == (1, 0x22) and len(body) == 20:
            at = data.find(b"\xb5\x62\x01\x22\x14\x00" + body, at)
            seen.append((struct.unpack_from("<I", body)[0], *struct.unpack_from("<II", body, 12), at))
            at += 1
    out = {}
    for tow, *row in seen:
        if tow in fixes:
            out.setdefault(fixes[tow], []).append(tuple(row))
    return out


def agree(values, width=0.15):
    """The largest group of values that lie within `width` of its own median: (how many, median)."""
    best = (0, None)
    for centre in values:
        group = [v for v in values if abs(v - centre) <= width * abs(centre)]
        if len(group) > best[0]:
            best = (len(group), statistics.median(group))
    return best


def recordings(folder, files):
    """{name: content} of every recording in the list, or the number to end with."""
    data, code = {}, fetch.PASSED
    for file in files:
        if file["source"] == "gpsd":
            path = folder / file["file"]
            if not path.is_file():
                print(f"missing: {path}", file=sys.stderr)
                code = code or fetch.NOT_RUN
            elif fetch.sha256_of(path) != file["sha256"]:
                print(f"not the file of the list: {path}", file=sys.stderr)
                code = fetch.FAILED
            else:
                data[file["file"]] = path.read_bytes()
    return code or data


def main(folder, files=None):
    every_one = recordings(folder, files or fetch.read_list((fetch.HERE / "manifest.yaml").read_text(encoding="utf-8"))[1])
    if isinstance(every_one, int):
        print("Nothing was counted. First run: python3 tools/data/fetch.py", file=sys.stderr)
        return every_one
    data = {Path(name).stem: content for name, content in sorted(every_one.items()) if name.startswith("recordings/")}
    all_of = {name: read(content) for name, content in data.items()}
    all_heads = {name: named(content) for name, content in data.items()}
    print("== reported accuracy, 3D fixes: epochs, of them by carrier phase, signal dB-Hz, h/HDOP m, v/VDOP m, speed/PDOP m/s, time ns")
    plain = []
    for name, (epochs, _, _) in all_of.items():
        if row := accuracy(epochs):
            print(f"{name:28}{row[0]:4}{row[1]:4}  {row[2]:5.1f} {row[3]:7.2f} {row[4]:7.2f} {row[5]:6.2f} {row[6]:7.0f}")
            if not row[1]:
                plain.append(row)
    for low, high in ((0, 20), (20, 28), (28, 35), (35, 60)):
        rows = [r for r in plain if low <= r[2] < high]
        if rows:
            text = ", ".join(f"{label} {n} of {len(rows)} at {mid:.2f}" for label, k in (("h", 3), ("v", 4), ("speed", 5)) for n, mid in [agree([r[k] for r in rows])])
            print(f"   without carrier phase, {low} to {high} dB-Hz, within 15 %: {text}")
    every = [row[6] for epochs, _, _ in all_of.values() if (row := accuracy(epochs))]
    n, mid = agree(every) if every else (0, float("nan"))
    print(f"   time accuracy, all recordings, within 15 %: {n} of {len(every)} at {mid:.0f} ns")
    print("== no fix: seconds, growth of the speed accuracy m/s2, largest speed m/s, h m, v m")
    for name, (epochs, _, _) in all_of.items():
        for row in growth(epochs):
            print(f"{name:28}" + " ".join(f"{x:9.2f}" for x in row))
        flat = {round(e["pvt"]["v"], 1) for e in epochs.values() if e.get("pvt", {}).get("fix") == 2}
        if flat:
            print(f"{name:28}2D fixes: height accuracy {min(flat)} to {max(flat)} m; largest speed accuracy in the recording "
                  f"{max(e['pvt']['s'] for e in epochs.values() if 'pvt' in e):.1f} m/s")
    print("== signal by elevation, dB-Hz (readings), bands", BANDS)
    bands = [[] for _ in BANDS[1:]]
    for name, (epochs, _, _) in all_of.items():
        row = signal(epochs)
        if any(row):
            print(f"{name:28}" + " ".join(f"{x[0]:5.1f}({x[1]})".ljust(12) if x else "    -       " for x in row))
            for band, x in zip(bands, row):
                if x:
                    band.append(x[0])
    print(f"{'smallest to largest':28}" + " ".join(f"{min(b):.1f}-{max(b):.1f}".ljust(12) for b in bands if b))
    print("== flags valid and flags2 with a 3D fix, versions named in the head, the texts of MON-VER, set-up answers")
    for name, (epochs, version, blocks) in all_of.items():
        flags = collections.Counter((e["pvt"]["valid"], e["pvt"]["flags2"]) for e in epochs.values() if e.get("pvt", {}).get("fix", 0) >= 3)
        print(f"{name:28}" + ", ".join(f"{a:#04x}/{b:#04x} x{n}" for (a, b), n in flags.most_common()))
        head = all_heads[name]
        if head:
            print("    head: " + " | ".join(head))
        if version:
            print("    " + " | ".join(version))
        for kind, body in sorted(blocks.items()):
            print(f"    06 {kind:02x}, {len(body)} bytes: {body[:64].hex()}")
    print("== NAV-CLOCK, tAcc ns / fAcc ps/s: messages, smallest and largest of each, the first pair that comes most often, the middle one by tAcc")
    for name, content in sorted(every_one.items()):
        for fix, rows in sorted(clock(content).items(), reverse=True):
            (often, times), = collections.Counter(row[:2] for row in rows).most_common(1)
            at = next(row[2] for row in rows if row[:2] == often)
            middle = sorted(rows)[len(rows) // 2]
            print(f"{Path(name).stem:28}{'with a fix' if fix else 'without'}: {len(rows)}, tAcc {min(r[0] for r in rows)} to {max(r[0] for r in rows)}, fAcc {min(r[1] for r in rows)} to "
                  f"{max(r[1] for r in rows)}; {often[0]}/{often[1]} x{times} from byte {at}; {middle[0]}/{middle[1]} at byte {middle[2]}")
    return 0


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1]) if len(sys.argv) > 1 else fetch.HERE / "fetched"))
