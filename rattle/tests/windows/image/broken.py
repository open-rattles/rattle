#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""broken.py GOOD.dll OUTDIR: writes broken copies of a DLL that mkdll.py made, each as CASE.dll with the text that the link's
message has to contain in CASE.expect. The cases: the file cut at each structure, a count or an address of 0xFFFFFFFF, an address outside
the file, a name without a zero at its end, names out of order, a name that is not printable, a file that is an ELF, a 32-bit PE, a program
and a DLL with no exports. Each is made from the good file by changing the bytes of one field (or by cutting it), and nothing else."""
import os, struct, sys

good = open(sys.argv[1], 'rb').read()
out = sys.argv[2]
os.makedirs(out, exist_ok=True)

pe = struct.unpack_from('<I', good, 0x3c)[0]
coff, opt = pe + 4, pe + 24
count, = struct.unpack_from('<H', good, coff + 2)
osize, = struct.unpack_from('<H', good, coff + 16)
secs = pe + 24 + osize
_, text_va, _, text_ptr = struct.unpack_from('<IIII', good, secs + 8)
_, data_va, _, data_ptr = struct.unpack_from('<IIII', good, secs + 40 + 8)
data_size, = struct.unpack_from('<I', good, secs + 40 + 8)
data_end = data_ptr + data_size
functions, names = struct.unpack_from('<II', good, data_ptr + 20)
at_functions, at_names, at_ordinals = (data_ptr + (v - data_va) for v in struct.unpack_from('<III', good, data_ptr + 28))
GENERIC = "isn't a valid DLL"
cases = {}

def put(name, data, expect):
    cases[name] = (bytes(data), expect)

def patch(name, offset, width, value, expect):
    d = bytearray(good)
    d[offset:offset + width] = value.to_bytes(width, 'little')
    put(name, d, expect)

# The file cut: at the start of each structure and next to it, and then at every 7th byte of the headers and tables.
points = {0, 1, 2, 0x3b, 0x3c, 0x3d, 0x3f, 0x40, pe, pe + 3, pe + 4, pe + 23, pe + 24, opt + 2, opt + 107, opt + 108, opt + 111, opt + 112,
          opt + 119, opt + 239, secs, secs + 39, secs + 40, secs + 79, secs + 80, 0x1ff, 0x200, text_ptr + 1, data_ptr - 1, data_ptr, data_ptr + 1,
          data_ptr + 19, data_ptr + 20, data_ptr + 39, data_ptr + 40, at_functions - data_ptr + data_ptr + 1, at_names - 1, at_names, at_names + 1,
          at_ordinals - 1, at_ordinals, at_ordinals + 1, data_end - 1}
points |= set(range(0, 0x100, 7)) | set(range(data_ptr, data_end, 7))
for cut in sorted(p for p in points if p < data_end):
    put(f'cut-{cut:05x}', good[:cut], "is not a PE file" if cut < 2 else GENERIC)

patch('lfanew-ffffffff', 0x3c, 4, 0xFFFFFFFF, GENERIC)
patch('lfanew-fffffffc', 0x3c, 4, 0xFFFFFFFC, GENERIC)
patch('lfanew-garbage', 0x3c, 4, 0x100, "is not a PE file")
patch('machine-i386', coff, 2, 0x14c, "another machine than x86-64")
patch('machine-arm64', coff, 2, 0xAA64, "another machine than x86-64")
patch('pe32', opt, 2, 0x10b, "32-bit PE file")
patch('magic-rom', opt, 2, 0x107, GENERIC)
patch('not-a-dll', coff + 18, 2, 0x0022, "PE file but not a DLL")
patch('not-executable', coff + 18, 2, 0x2000, "PE file but not a DLL")
patch('sections-ffff', coff + 2, 2, 0xFFFF, "more than 96 sections")
patch('sections-97', coff + 2, 2, 97, "more than 96 sections")
patch('sections-0', coff + 2, 2, 0, GENERIC)
patch('optional-0', coff + 16, 2, 0, "too short for its data directories")
patch('optional-ffff', coff + 16, 2, 0xFFFF, GENERIC)
patch('directories-ffffffff', opt + 108, 4, 0xFFFFFFFF, "more than 16 data directories")
patch('directories-17', opt + 108, 4, 17, "more than 16 data directories")
patch('directories-0', opt + 108, 4, 0, "exports nothing")
patch('no-export-directory', opt + 112, 8, 0, "exports nothing")
patch('export-directory-outside', opt + 112, 4, 0xFFFFFFFF, GENERIC)
patch('export-directory-unmapped', opt + 112, 4, 0x20000, GENERIC)
patch('export-directory-small', opt + 116, 4, 39, "smaller than its header")
patch('section-pointer-ffffffff', secs + 20, 4, 0xFFFFFFFF, GENERIC)
patch('section-size-ffffffff', secs + 16, 4, 0xFFFFFFFF, GENERIC)
patch('section-virtual-ffffffff', secs + 8, 4, 0xFFFFFFFF, GENERIC)
patch('data-pointer-ffffffff', secs + 40 + 20, 4, 0xFFFFFFFF, GENERIC)
patch('data-size-big', secs + 40 + 16, 4, 0x7FFFFFFF, GENERIC)
patch('text-not-code', secs + 36, 4, 0x40000040, "not in a section that holds code")
patch('functions-ffffffff', data_ptr + 20, 4, 0xFFFFFFFF, "more than 65535 export addresses")
patch('functions-10000', data_ptr + 20, 4, 0x10000, "more than 65535 export addresses")
patch('functions-ffff', data_ptr + 20, 4, 0xFFFF, GENERIC)
patch('functions-0', data_ptr + 20, 4, 0, "ordinal is not one of the export addresses")
patch('names-ffffffff', data_ptr + 24, 4, 0xFFFFFFFF, "more than 262144 exported names")
patch('names-40000', data_ptr + 24, 4, 0x40000, GENERIC)
patch('names-40001', data_ptr + 24, 4, 0x40001, "more than 262144 exported names")
patch('names-1000', data_ptr + 24, 4, 1000, GENERIC)
patch('functions-table-ffffffff', data_ptr + 28, 4, 0xFFFFFFFF, "table of export addresses")
patch('functions-table-0', data_ptr + 28, 4, 0, "table of export addresses")
patch('names-table-ffffffff', data_ptr + 32, 4, 0xFFFFFFFF, "table of export names")
patch('names-table-0', data_ptr + 32, 4, 0, "table of export names")
patch('ordinals-table-ffffffff', data_ptr + 36, 4, 0xFFFFFFFF, "table of name ordinals")
patch('ordinals-table-0', data_ptr + 36, 4, 0, "table of name ordinals")
patch('ordinals-table-at-end', data_ptr + 36, 4, data_va + data_size - 2, "table of name ordinals")
patch('name-address-ffffffff', at_names, 4, 0xFFFFFFFF, "an export name lies outside")
patch('name-address-0', at_names + 4, 4, 0, "an export name lies outside")
patch('name-address-in-text', at_names + 8, 4, text_va, GENERIC)
first, second = struct.unpack_from('<II', good, at_names)
d = bytearray(good); struct.pack_into('<II', d, at_names, second, first)
put('names-swapped', d, "not in strictly ascending order")
d = bytearray(good); struct.pack_into('<I', d, at_names + 4, first)
put('name-twice', d, "not in strictly ascending order")
patch('ordinal-ffff', at_ordinals, 2, 0xFFFF, "ordinal is not one of the export addresses")
patch('ordinal-count', at_ordinals + 2, 2, names, "ordinal is not one of the export addresses")
patch('function-address-7fffffff', at_functions, 4, 0x7FFFFFFF, "not in a section that holds code")
patch('function-address-in-headers', at_functions, 4, 0x80, "not in a section that holds code")
patch('function-address-in-directory', at_functions, 4, data_va, GENERIC)
# A name with a byte that is not printable ASCII, an empty name, and a name that has no zero before the end of its section.
name_at = data_ptr + (first - data_va)
for label, byte in (('control', 1), ('del', 0x7f), ('high', 0x80), ('tab', 9)):
    d = bytearray(good); d[name_at] = byte
    put(f'name-{label}', d, GENERIC)
d = bytearray(good); d[name_at] = 0
put('name-empty', d, GENERIC)
d = bytearray(good); d[data_end - 1] = ord('A')
put('last-string-unended', d, GENERIC)
d = bytearray(good); struct.pack_into('<I', d, at_names, data_va + data_size - 3)
d[data_end - 1] = ord('A')
put('name-unended', d, GENERIC)
d = bytearray(good)
# The forwarder: its string without a dot.
dot = good.index(b'KERNEL32.GetCurrentProcessId', data_ptr) + len('KERNEL32')
d = bytearray(good); d[dot] = ord('X')
put('forwarder-no-dot', d, "a forwarder has no dot")
# Not a DLL at all.
put('elf', b'\x7fELF\x02\x01\x01' + b'\0' * 100, "is an ELF file")
put('empty', b'', "is not a PE file")
put('text', b'this is not a DLL\n' * 20, "is not a PE file")
put('mz-only', b'MZ', GENERIC)
put('zeros', b'\0' * 4096, "is not a PE file")
put('good-header-only', good[:0x200], GENERIC)

for name, (data, expect) in cases.items():
    open(os.path.join(out, name + '.dll'), 'wb').write(data)
    open(os.path.join(out, name + '.expect'), 'w').write(expect)
print(f"{len(cases)} broken DLLs in {out}")
