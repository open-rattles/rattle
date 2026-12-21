#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""fuzz.py GOOD.dll PROGRAM.object LIBDIR LINKER OUTDIR RUNS: changes one to four bytes of the DLL's headers and export tables (with a fixed
seed, so a run is the same each time) and links PROGRAM.object against each copy. The answer has to be a link (exit 0, a file) or a refusal
(exit 1, a first line that starts with `error:`, and no file). Any other exit code, a hang, or a refusal that says nothing is a failure."""
import glob, os, random, struct, subprocess, sys

good = open(sys.argv[1], 'rb').read()
program, lib, linker, out, runs = sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5], int(sys.argv[6])
os.makedirs(out, exist_ok=True)
pe = struct.unpack_from('<I', good, 0x3c)[0]
osize, = struct.unpack_from('<H', good, pe + 20)
secs = pe + 24 + osize
data_ptr, = struct.unpack_from('<I', good, secs + 40 + 20)
data_size, = struct.unpack_from('<I', good, secs + 40 + 8)
regions = list(range(0, secs + 80)) + list(range(data_ptr, data_ptr + data_size))
rng = random.Random(291)
libs = ','.join('core os access heap global alloc std'.split())
objects = sorted(glob.glob(os.path.join(lib, '*.object')))
interesting = [0, 1, 0x7f, 0x80, 0xff]
linked = refused = 0
for run in range(runs):
    d = bytearray(good)
    for _ in range(rng.randint(1, 4)):
        at = rng.choice(regions)
        d[at] = rng.choice(interesting) if rng.random() < 0.5 else rng.randrange(256)
    path = os.path.join(out, 'mutant.dll')
    open(path, 'wb').write(d)
    exe = os.path.join(out, 'mutant.exe')
    if os.path.exists(exe):
        os.remove(exe)
    try:
        result = subprocess.run([linker, 'link', '--unproved', '--target', 'x86_64-windows', '--library-crates', libs, '--crate-name', 'app',
                                 '--output', exe, '--image', path, program] + objects, capture_output=True, timeout=300)
    except subprocess.TimeoutExpired:
        open(os.path.join(out, f'hang-{run}.dll'), 'wb').write(d)
        sys.exit(f'FAIL: fuzz run {run} did not end')
    first = result.stderr.decode(errors='replace').split('\n')[0]
    ok = (result.returncode == 0 and os.path.exists(exe)) or (result.returncode == 1 and first.startswith('error:') and not os.path.exists(exe))
    if not ok:
        open(os.path.join(out, f'bad-{run}.dll'), 'wb').write(d)
        sys.exit(f'FAIL: fuzz run {run}: exit {result.returncode}, stderr starts "{first[:200]}" (the DLL is kept as bad-{run}.dll)')
    linked += result.returncode == 0
    refused += result.returncode == 1
print(f'OK   {runs} changed DLLs: {linked} linked, {refused} refused, none crashed')
