"""Donne au lanceur de CEF (bootstrap.exe) l'icône et le nom de Ferrox.

Remplacement sur place, à taille égale : ni la structure de l'exécutable ni son manifeste ne changent.
Usage : windows-exe.py bootstrap.exe ferrox.ico ferrox.exe
"""
import struct
import sys

source, icon, out = sys.argv[1:]
exe = bytearray(open(source, "rb").read())
ico = open(icon, "rb").read()

pe = struct.unpack_from("<I", exe, 0x3C)[0]
count, optional = struct.unpack_from("<H12xH", exe, pe + 6)
sections = [struct.unpack_from("<8x4I", exe, pe + 24 + optional + 40 * i) for i in range(count)]
resources = struct.unpack_from("<I", exe, pe + 24 + 112 + 16)[0]


def offset(rva):
    size, start, raw_size, raw = next(s for s in sections if s[1] <= rva < s[1] + max(s[0], s[2]))
    return raw + rva - start


def entries(at):
    base = offset(resources) + at
    named, ids = struct.unpack_from("<12xHH", exe, base)
    return [struct.unpack_from("<II", exe, base + 16 + 8 * i) for i in range(named + ids)]


def leaves(kind):
    """Emplacement et taille de chaque ressource d'un type."""
    names = next(child for name, child in entries(0) if name == kind) & 0x7FFFFFFF
    for _, languages in entries(names):
        for _, data in entries(languages & 0x7FFFFFFF):
            rva, size = struct.unpack_from("<II", exe, offset(resources) + data)
            yield offset(rva), size


ICON, VERSION = 3, 16
images = []
for i in range(struct.unpack_from("<4xH", ico)[0]):
    size, start = struct.unpack_from("<8xII", ico, 6 + 16 * i)
    images.append(ico[start : start + size])
replaced = 0
for at, size in leaves(ICON):
    for image in images:
        # Même en-tête (dimensions, profondeur) et même taille : interchangeables.
        if len(image) == size and image[:16] == exe[at : at + 16]:
            exe[at : at + size] = image
            replaced += 1
assert replaced >= 3, f"{replaced} icône(s) remplacée(s) : le lanceur de CEF a changé"

at, size = next(leaves(VERSION))
for old, new in (("CEF Bootstrap Application", "Ferrox"), ("bootstrap.exe", "ferrox.exe")):
    old, new = old.encode("utf-16-le"), new.encode("utf-16-le")
    block = bytes(exe[at : at + size])
    assert old in block, "informations de version introuvables"
    exe[at : at + size] = block.replace(old, new.ljust(len(old), b"\0"))
open(out, "wb").write(exe)
