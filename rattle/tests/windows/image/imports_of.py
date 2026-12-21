#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""imports_of.py [--dlls] EXE: prints the import table of a PE file, one `dll!function` line for each slot, in the order of the table
(each DLL's functions in the order of its lookup table). It reads the file with `struct` only, on its own, so that it does not
share a mistake with the linker's writer. With `--dlls` it prints one line for each import descriptor instead: the name of its DLL."""
import struct, sys

only_dlls = sys.argv[1] == '--dlls'
d = open(sys.argv[-1], 'rb').read()
pe = struct.unpack_from('<I', d, 0x3c)[0]
count, = struct.unpack_from('<H', d, pe + 6)
osize, = struct.unpack_from('<H', d, pe + 20)
opt = pe + 24
rva, size = struct.unpack_from('<II', d, opt + 112 + 8)
secs = [struct.unpack_from('<IIII', d, opt + osize + 40 * i + 8) for i in range(count)]

def at(r):
    for vs, va, raw, ptr in secs:
        if va <= r < va + max(vs, raw):
            return ptr + r - va
    raise SystemExit(f'RVA {r:#x} is in no section')

def cstr(r):
    o = at(r)
    return d[o:d.index(b'\0', o)].decode()

o = at(rva)
while True:
    lookup, _, _, name, address = struct.unpack_from('<IIIII', d, o)
    if lookup == 0 and name == 0 and address == 0:
        break
    dll = cstr(name)
    if only_dlls:
        print(dll)
        o += 20
        continue
    t = at(lookup)
    while True:
        entry, = struct.unpack_from('<Q', d, t)
        if entry == 0:
            break
        assert entry >> 63 == 0, 'import by ordinal'
        print(f'{dll}!{cstr((entry & 0x7fffffff) + 2)}')
        t += 8
    o += 20
