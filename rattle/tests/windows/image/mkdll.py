#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""mkdll.py OUT.dll [--check RUSTC]: makes `image_test.dll` for x86-64 Windows on any system, with the standard library only.

The DLL has a `.text` section with the code of CODE below and an `.edata` section with the export directory. Each function is
exported under its own name, sorted by bytes as the loader needs. One more name is added: `image_forward`, a forwarder to
`KERNEL32.GetCurrentProcessId`. There is no entry point (a DLL may have none) and no relocations: the code holds no address, and
the file is linked for a base address of its own (flag `RELOCS_STRIPPED`), so the loader needs none.

CODE is what `rustc -O` makes of `dll/image_test.rs` for an ELF object (the pinned toolchain has no Windows library, and these leaf
functions need none), written out so that the test needs no compiler. `--check RUSTC` compiles that file and requires the same
bytes, so that the table and the source cannot drift apart.

The file's name inside the export directory is the file's own name. `mkdll.py --help` prints this text."""
import os, struct, subprocess, sys, tempfile

BASE = 0x1_8000_0000
ALIGN, FILE_ALIGN = 0x1000, 0x200
FORWARDS = [("image_forward", "KERNEL32.GetCurrentProcessId")]

# The code of each function, in Microsoft's x64 convention (arguments in rcx, rdx, r8, r9, then the stack above 32 bytes of shadow space).
CODE = {
    # mov eax, 42; ret
    "GetLastError": "b82a000000c3",
    # lea eax, [rcx + rdx]; ret
    "image_add": "8d0411c3",
    # test cl, 1; sete al; ret
    "image_is_even": "f6c1010f94c0c3",
    # mov eax, ecx; ret (the result is the byte al)
    "image_low": "89c8c3",
    # mov eax, 7; ret
    "image_spare": "b807000000c3",
    # a + 10 b + 100 c + 1000 d + 10000 [rsp+0x28] + 100000 [rsp+0x30] + 1000000 [rsp+0x38]
    "image_sum7": "488d0492488d0441496bc8644801c14969d1e80300004801ca48694c2428102700004c69442430a0860100486944243840420f004801d14c01c04801c8c3",
    # the caller's place for the result is in rcx; the function returns it in rax: start + 1 (if length > 0) and length - 1 (or 0)
    "image_tail": "4983f8014883daff4531c94983e8014d0f43c84889c84889114c894908c3",
}


def elf_functions(path):
    """{name: code bytes} of each global function of an ELF64 object, and a check that there are no relocations."""
    d = open(path, 'rb').read()
    assert d[:4] == b'\x7fELF' and d[4] == 2 and d[5] == 1, 'not a 64-bit little-endian ELF object'
    shoff, = struct.unpack_from('<Q', d, 0x28)
    shentsize, shnum, shstrndx = struct.unpack_from('<HHH', d, 0x3A)
    secs = []
    for i in range(shnum):
        name, kind, flags, addr, off, size, link, info, align, entsize = struct.unpack_from('<IIQQQQIIQQ', d, shoff + shentsize * i)
        secs.append(dict(name=name, kind=kind, off=off, size=size, link=link, info=info, entsize=entsize))
    names = secs[shstrndx]

    def string(table, at):
        start = table['off'] + at
        return d[start:d.index(b'\0', start)].decode()

    for s in secs:
        s['text'] = string(names, s['name'])
    for s in secs:
        if s['kind'] in (4, 9):  # SHT_RELA, SHT_REL
            if s['size'] and secs[s['info']]['text'].startswith('.text'):
                raise SystemExit(f"{path}: {s['text']} has relocations, so its code is not the same on every system")
    symtab = next(s for s in secs if s['kind'] == 2)
    strtab = secs[symtab['link']]
    found = {}
    for i in range(symtab['size'] // 24):
        name, info, other, shndx, value, size = struct.unpack_from('<IBBHQQ', d, symtab['off'] + 24 * i)
        if info >> 4 == 1 and info & 15 == 2 and shndx and shndx < len(secs):  # GLOBAL FUNC
            sec = secs[shndx]
            start = sec['off'] + value
            found[string(strtab, name)] = d[start:start + size]
    return found


def pe(functions, forwards, dll_name):
    text, offsets = b'', {}
    for name in sorted(functions):
        while len(text) % 16:
            text += b'\xcc'
        offsets[name] = len(text)
        text += functions[name]
    text_rva, data_rva = ALIGN, ALIGN
    text_raw = (len(text) + FILE_ALIGN - 1) // FILE_ALIGN * FILE_ALIGN
    data_rva = text_rva + (len(text) + ALIGN - 1) // ALIGN * ALIGN
    exports = sorted([(n, ('code', offsets[n])) for n in functions] + [(n, ('forward', t)) for n, t in forwards])
    count = len(exports)
    head = 40
    at_functions = head
    at_names = at_functions + 4 * count
    at_ordinals = at_names + 4 * count
    at_strings = at_ordinals + 2 * count
    strings, where = b'', {}
    def put(text_):
        nonlocal strings
        at = len(strings)
        strings += text_.encode() + b'\0'
        return at
    dll_at = put(dll_name)
    name_at = {n: put(n) for n, _ in exports}
    forward_at = {n: put(t) for n, (k, t) in exports if k == 'forward'}
    size = at_strings + len(strings)
    s = lambda at: data_rva + at_strings + at
    directory = struct.pack('<IIHHIIIIIII', 0, 0, 0, 0, s(dll_at), 1, count, count,
                            data_rva + at_functions, data_rva + at_names, data_rva + at_ordinals)
    funcs = b''.join(struct.pack('<I', text_rva + a[1]) if a[0] == 'code' else struct.pack('<I', s(forward_at[n])) for n, a in exports)
    nm = b''.join(struct.pack('<I', s(name_at[n])) for n, _ in exports)
    ords = b''.join(struct.pack('<H', i) for i in range(count))
    data = directory + funcs + nm + ords + strings
    assert len(data) == size
    data_raw = (len(data) + FILE_ALIGN - 1) // FILE_ALIGN * FILE_ALIGN
    headers = 0x200
    image_size = data_rva + (len(data) + ALIGN - 1) // ALIGN * ALIGN
    dos = bytearray(0x40); dos[:2] = b'MZ'; struct.pack_into('<I', dos, 0x3C, 0x40)
    coff = struct.pack('<HHIIIHH', 0x8664, 2, 0, 0, 0, 240, 0x2000 | 0x0002 | 0x0020 | 0x0001)
    opt = struct.pack('<HBBIIIIIQIIHHHHHHIIIIHHQQQQII', 0x20b, 14, 0, text_raw, data_raw, 0, 0, text_rva, BASE, ALIGN, FILE_ALIGN,
                      6, 0, 0, 0, 6, 0, 0, image_size, headers, 0, 3, 0x100, 0x100000, 0x1000, 0x100000, 0x1000, 0, 16)
    dirs = [(0, 0)] * 16
    dirs[0] = (data_rva, len(data))
    opt += b''.join(struct.pack('<II', *x) for x in dirs)
    sec = lambda n, vs, rva, raw, ptr, fl: struct.pack('<8sIIIIIIHHI', n, vs, rva, raw, ptr, 0, 0, 0, 0, fl)
    table = sec(b'.text', len(text), text_rva, text_raw, headers, 0x60000020) + sec(b'.edata', len(data), data_rva, data_raw, headers + text_raw, 0x40000040)
    out = bytes(dos) + b'PE\0\0' + coff + opt + table
    assert len(out) <= headers
    out += b'\0' * (headers - len(out))
    out += text + b'\0' * (text_raw - len(text)) + data + b'\0' * (data_raw - len(data))
    return out


def main():
    if len(sys.argv) < 2 or sys.argv[1] == '--help':
        print(__doc__); sys.exit(0 if len(sys.argv) >= 2 else 2)
    out = sys.argv[1]
    if len(sys.argv) > 2:
        if sys.argv[2] != '--check' or len(sys.argv) != 4:
            raise SystemExit('usage: mkdll.py OUT.dll [--check RUSTC]')
        source = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'dll', 'image_test.rs')
        with tempfile.TemporaryDirectory() as tmp:
            obj = os.path.join(tmp, 'image.o')
            subprocess.run([sys.argv[3], '--edition=2024', '--crate-type=lib', '--crate-name=image_test', '--emit=obj', '-C', 'opt-level=2',
                            '-C', 'panic=abort', '-C', 'codegen-units=1', '-C', 'relocation-model=static', '-C', 'debuginfo=0',
                            '-C', 'force-unwind-tables=no', '-o', obj, source], check=True)
            made = elf_functions(obj)
        if {n: b.hex() for n, b in made.items()} != CODE:
            raise SystemExit('the code of dll/image_test.rs is not the table CODE of mkdll.py: ' + ', '.join(
                n for n in sorted(set(made) | set(CODE)) if made.get(n, b'').hex() != CODE.get(n)))
        print('the table CODE is what rustc makes of dll/image_test.rs')
    functions = {name: bytes.fromhex(code) for name, code in CODE.items()}
    open(out, 'wb').write(pe(functions, FORWARDS, os.path.basename(out)))
    print(f"{out}: {len(functions)} functions and {len(FORWARDS)} forwarder")


main()
