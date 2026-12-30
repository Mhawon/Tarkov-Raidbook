#!/usr/bin/env python3
"""Refuse un .exe Windows qui planterait au lancement.

Un binutils antérieur à 2.44 recale par erreur les décalages des variables de fil (TLS). Windows
charge le programme à une adresse au hasard et fausse alors ces décalages. wine ne le montre pas.
Un programme 64 bits sain n'a que des recalages de 64 bits.
"""
import struct
import sys

HIGHLOW, DIR64 = 3, 10


def relocations(data):
    def read(form, at):
        return struct.unpack_from(form, data, at)

    pe = read("<I", 60)[0]
    options = pe + 24
    if data[pe : pe + 4] != b"PE\0\0" or read("<H", options)[0] != 0x20B:
        sys.exit("pas un programme Windows 64 bits")
    table = options + read("<H", pe + 20)[0]
    start, size = read("<II", options + 112 + 5 * 8)
    for i in range(read("<H", pe + 6)[0]):
        _, address, length, offset = read("<IIII", table + 40 * i + 8)
        if address <= start < address + length:
            at = start - address + offset
            break
    else:
        sys.exit("aucune table de recalage")
    counts, end = {}, at + size
    while at + 8 <= end:
        block = read("<I", at + 4)[0]
        if block < 8:
            break
        for (entry,) in struct.iter_unpack("<H", data[at + 8 : at + block]):
            counts[entry >> 12] = counts.get(entry >> 12, 0) + 1
        at += block
    return counts


with open(sys.argv[1], "rb") as file:
    found = relocations(file.read())
if found.get(HIGHLOW) or not found.get(DIR64):
    sys.exit(f"{sys.argv[1]} planterait sous Windows : recalages {found} (voir rust-toolchain.toml)")
print(f"{sys.argv[1]} : recalages corrects")
