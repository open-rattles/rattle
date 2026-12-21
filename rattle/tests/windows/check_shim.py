#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""check_shim.py EXE: a program that starts threads keeps `rbx`, `rbp`, `rdi`, `rsi`, `r12` to `r15` and `xmm6` to
`xmm15` for Windows in its thread start shim.

Microsoft's convention has a thread's start routine keep these registers (and Rattle's code changes them), but no test
can see a lost one: Windows does not use them after the routine returns, and the shim is not a symbol that a program
can call (it is inside `spawn`, and Rattle has neither inline assembly nor, among the functions that a program may
import, one that makes memory executable). So this reads the bytes. The shim stores the ten vector registers one after the other, as `vmovups [rsp + n], xmmN`
(VEX, 32-bit offset), and loads them back the same way, and the eight others as `mov [rsp + 192 + 8 * n], register`
and its load. All must be in the file, once each, in a frame of 264 bytes that it takes and gives back."""
import sys


def moves(opcode):
    out = b""
    for index in range(6, 16):
        prefix = 0xF8 if index < 8 else 0x78
        operand = 0x80 | ((index & 7) << 3) | 0x04
        out += bytes([0xC5, prefix, opcode, operand, 0x24]) + (32 + 16 * (index - 6)).to_bytes(4, "little")
    return out


def general(opcode, register, index):
    """`mov [rsp + 192 + 8 * index], register` (opcode 0x89) or the load of it (0x8B), as the assembler writes it."""
    rex = 0x48 | (4 if register >= 8 else 0)
    return bytes([rex, opcode, 0x80 | ((register & 7) << 3) | 4, 0x24]) + (192 + 8 * index).to_bytes(4, "little")


# The registers that Microsoft's convention has a callee keep, as numbers: rbx, rbp, rdi, rsi, r12 to r15.
KEPT = [("rbx", 3), ("rbp", 5), ("rdi", 7), ("rsi", 6), ("r12", 12), ("r13", 13), ("r14", 14), ("r15", 15)]
FRAME = (264).to_bytes(4, "little")

data = open(sys.argv[1], "rb").read()
for name, opcode in (("store", 0x11), ("load", 0x10)):
    found = data.count(moves(opcode))
    if found != 1:
        print(f"FAIL {sys.argv[1]}: the thread shim has {found} runs of ten {name}s of xmm6 to xmm15 (expected 1)")
        sys.exit(1)
for index, (name, register) in enumerate(KEPT):
    for what, opcode in (("stores", 0x89), ("loads", 0x8B)):
        found = data.count(general(opcode, register, index))
        if found != 1:
            print(f"FAIL {sys.argv[1]}: the thread shim {what} {name} {found} times (expected 1)")
            sys.exit(1)
for what, prefix in (("takes", b"\x48\x81\xec"), ("gives back", b"\x48\x81\xc4")):
    if data.count(prefix + FRAME) != 1:
        print(f"FAIL {sys.argv[1]}: the thread shim does not have one frame of 264 bytes that it {what}")
        sys.exit(1)
print(f"OK   {sys.argv[1]}: the thread shim stores and loads xmm6 to xmm15, rbx, rbp, rdi, rsi and r12 to r15")
