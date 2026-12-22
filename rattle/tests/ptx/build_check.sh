#!/bin/bash
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0

# Compiles the kernels of kernels/lib.rt and device/lib.rt to PTX with `emit_ptx` (the last argument), and checks that
# the compiler or `emit_ptx` refuses the crates of refused/. CI has no GPU, so it doesn't run them: see run.py and
# run_stack.sh, which do.
set -euo pipefail

rattle=$(realpath -s "$RATTLE")
here=$(realpath -s "$(dirname "$0")")
library=$here/../../library
emit_ptx=$(realpath -s "${@: -1}")
work=$1
mkdir -p "$work"
cd "$work"

options=(--library-crates core)
"$rattle" interface "${options[@]}" --crate-name core --output core.interface "$library/core/src/lib.rt"
"$rattle" codegen-interface "${options[@]}" --crate-name core --output core.codegen-interface "$library/core/src/lib.rt"
"$rattle" bodies "${options[@]}" --crate-name core --output core.bodies "$library/core/src/lib.rt"
options+=(--interface core.interface --codegen-interface core.codegen-interface)

"$rattle" interface "${options[@]}" --crate-name operations --output operations.interface "$here/operations/lib.rt"
"$rattle" codegen-interface "${options[@]}" --crate-name operations --output operations.codegen-interface \
    "$here/operations/lib.rt"
"$rattle" bodies "${options[@]}" --crate-name operations --output operations.bodies "$here/operations/lib.rt"
"$rattle" bodies "${options[@]}" --interface operations.interface --codegen-interface operations.codegen-interface \
    --crate-name kernels --lossy-casts kernels --output kernels.bodies "$here/kernels/lib.rt"

"$emit_ptx" --crate-name kernels --output kernels.ptx kernels.bodies operations.bodies core.bodies
"$emit_ptx" --crate-name kernels --output again.ptx kernels.bodies operations.bodies core.bodies
cmp kernels.ptx again.ptx

for kernel in vector_add parameters copies lossy_casts of_u8 of_i8 of_u16 of_i16 of_u32 of_i32 of_u64 of_i64 of_f32 \
    of_f64 of_control of_calls of_arrays fields block_sums atomics_u32 atomics_i32 atomics_u64 atomics_i64 \
    atomics_f32 atomics_f64 exchanges_u32 exchanges_i32 exchanges_u64 exchanges_i64 stops; do
    grep -q "^\.visible \.entry $kernel(" kernels.ptx || { echo "no kernel $kernel"; exit 1; }
done
grep -q "add\.rn\.f32" kernels.ptx
grep -q "bar\.sync 0;" kernels.ptx
grep -q "^\.extern \.shared \.align 16 \.b8 rattle_shared\[\];" kernels.ptx

"$rattle" interface "${options[@]}" --crate-name gpu --output gpu.interface "$library/gpu/src/lib.rt"
"$rattle" codegen-interface "${options[@]}" --crate-name gpu --output gpu.codegen-interface "$library/gpu/src/lib.rt"
"$rattle" bodies "${options[@]}" --crate-name gpu --output gpu.bodies "$library/gpu/src/lib.rt"
with_gpu=("${options[@]}" --interface gpu.interface --codegen-interface gpu.codegen-interface)
"$rattle" bodies "${with_gpu[@]}" --crate-name device --output device.bodies "$here/device/lib.rt"
"$emit_ptx" --crate-name device --output device.ptx device.bodies gpu.bodies core.bodies
for kernel in vector_add saxpy; do
    grep -q "^\.visible \.entry $kernel(" device.ptx || { echo "no kernel $kernel"; exit 1; }
done
# The pointers of saxpy's slices are held in registers. In the thread's memory, a loop would reload them at each turn.
if grep -q "\.local" device.ptx; then
    echo "device.ptx: a struct is in the thread's memory"
    exit 1
fi

# The compiler itself refuses this one, before `emit_ptx`.
if "$rattle" bodies "${with_gpu[@]}" --crate-name host_pointer --output host_pointer.bodies \
    "$here/refused/host_pointer.rt" 2>host_pointer.err; then
    echo "host_pointer: a host's pointer became a DevicePtr"
    exit 1
fi
grep -q "has no visible field" host_pointer.err || { echo "host_pointer:"; cat host_pointer.err; exit 1; }

refused() {
    local name=$1 reason=$2
    "$rattle" bodies "${with_gpu[@]}" --crate-name "$name" --output "$name.bodies" "$here/refused/$name.rt"
    if "$emit_ptx" --crate-name "$name" --output "$name.ptx" "$name.bodies" gpu.bodies core.bodies 2>"$name.err"; then
        echo "$name: emit_ptx accepted it"
        exit 1
    fi
    grep -q "$reason" "$name.err" || { echo "$name:"; cat "$name.err"; exit 1; }
    [[ ! -e $name.ptx ]]
}

refused result "returns a value"
refused recursion "calls itself"
refused foreign "has no body for a GPU"
refused wide "128-bit"
refused nothing "has no kernel"
refused builtin "with types other than its own"
refused win64 "extern \"win64\""
refused twice "two kernels have this name"
refused dynamic 'a function pointer or a `dyn`'
refused indirect 'a function pointer or a `dyn`'
refused host_static "uses a static"
refused thread_local "uses a static"
