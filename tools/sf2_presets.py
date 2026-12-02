#!/usr/bin/env python3
"""List the presets of SoundFont 2 files (reads only the RIFF pdta/phdr chunk).

Usage: sf2_presets.py FILE.sf2 [...]
Prints one tab-separated line per preset: file, bank, program, name.
"""
import struct
import sys


def read_presets(path):
    """Return a list of (bank, program, name) for the given .sf2 file."""
    presets = []
    with open(path, "rb") as f:
        riff, _size, form = struct.unpack("<4sI4s", f.read(12))
        if riff != b"RIFF" or form != b"sfbk":
            raise ValueError(f"{path}: not a SoundFont 2 file")
        while True:
            hdr = f.read(8)
            if len(hdr) < 8:
                break
            cid, csize = struct.unpack("<4sI", hdr)
            if cid == b"LIST":
                list_type = f.read(4)
                if list_type != b"pdta":
                    # Skip INFO / sdta (sample data can be hundreds of MB).
                    f.seek(csize - 4 + (csize & 1), 1)
                    continue
                end = f.tell() + csize - 4
                while f.tell() < end:
                    sid, ssize = struct.unpack("<4sI", f.read(8))
                    if sid == b"phdr":
                        data = f.read(ssize)
                        for i in range(0, ssize - 38 + 1, 38):
                            name, program, bank = struct.unpack_from("<20sHH", data, i)
                            name = name.split(b"\0", 1)[0].decode("latin-1").strip()
                            presets.append((bank, program, name))
                        return presets[:-1]  # last record is the terminal "EOP"
                    f.seek(ssize + (ssize & 1), 1)
            else:
                f.seek(csize + (csize & 1), 1)
    return presets


if __name__ == "__main__":
    for p in sys.argv[1:]:
        for bank, program, name in sorted(read_presets(p)):
            print(f"{p}\t{bank}\t{program}\t{name}")
