#!/usr/bin/env python3
"""Declares the camera foreground service in the built app.

The distribution SDK stops at API 23 and does not know
android:foregroundServiceType, so the manifest carries android:numStars in its
place. This swaps the name and the resource number in the compiled manifest.
"""
import struct
import sys
import zipfile

OLD, NEW = (b"numStars", 0x01010144), (b"foregroundServiceType", 0x01010599)


def swap(data):
    """Rewrites the string pool and the resource map of a compiled manifest."""
    kind, head, _ = struct.unpack_from("<HHI", data, 0)
    pool_type, pool_head, pool_size, count, styles, flags, start, _ = struct.unpack_from("<HHIIIIII", data, head)
    if kind != 3 or pool_type != 1 or styles:
        raise SystemExit("unexpected manifest format")
    wide = not flags & 0x100
    offsets = struct.unpack_from(f"<{count}I", data, head + pool_head)
    strings = []
    for o in offsets:
        at = head + start + o
        if wide:
            n = struct.unpack_from("<H", data, at)[0]
            strings.append(data[at + 2:at + 2 + 2 * n].decode("utf-16-le"))
        else:
            n = data[at + 1]
            strings.append(data[at + 2:at + 2 + n].decode())
    index = strings.index(OLD[0].decode())
    strings[index] = NEW[0].decode()
    body, table = b"", []
    for s in strings:
        table.append(len(body))
        body += struct.pack("<H", len(s.encode("utf-16-le")) // 2) + s.encode("utf-16-le") + b"\0\0"
    body += b"\0" * (-len(body) % 4)
    new_start = 28 + 4 * count
    pool = struct.pack("<HHIIIIII", 1, 28, new_start + len(body), count, 0, 0, new_start, 0) + struct.pack(f"<{count}I", *table) + body
    rest = bytearray(data[head + pool_size:])
    map_type, map_head, map_size = struct.unpack_from("<HHI", rest, 0)
    ids = struct.unpack_from(f"<{(map_size - map_head) // 4}I", rest, map_head)
    if map_type != 0x180 or ids[index] != OLD[1]:
        raise SystemExit("the attribute to swap was not found")
    struct.pack_into("<I", rest, map_head + 4 * index, NEW[1])
    out = pool + bytes(rest)
    return struct.pack("<HHI", 3, 8, 8 + len(out)) + out


def main(apk):
    with zipfile.ZipFile(apk) as z:
        entries = [(i, z.read(i)) for i in z.infolist()]
    with zipfile.ZipFile(apk, "w") as z:
        for info, data in entries:
            z.writestr(info, swap(data) if info.filename == "AndroidManifest.xml" else data)


if __name__ == "__main__":
    main(sys.argv[1])
