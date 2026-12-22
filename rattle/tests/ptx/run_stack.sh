#!/bin/bash
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0

# The end-to-end test: compiles the kernels of device/lib.rt to PTX with `emit_ptx` (the last argument), builds the
# host of host/main.rs on `stack/gpu` with rustc, and runs it on the first NVIDIA GPU, comparing with the CPU. CI has
# no GPU, so it doesn't run this.
#
#     RATTLE=path/to/rattle tests/ptx/run_stack.sh WORK path/to/emit_ptx
set -euo pipefail

rattle=$(realpath -s "$RATTLE")
here=$(realpath -s "$(dirname "$0")")
library=$here/../../library
stack=$here/../../../stack
emit_ptx=$(realpath -s "${@: -1}")
work=$1
mkdir -p "$work"
cd "$work"

options=(--library-crates core)
"$rattle" interface "${options[@]}" --crate-name core --output core.interface "$library/core/src/lib.rt"
"$rattle" codegen-interface "${options[@]}" --crate-name core --output core.codegen-interface "$library/core/src/lib.rt"
"$rattle" bodies "${options[@]}" --crate-name core --output core.bodies "$library/core/src/lib.rt"
options+=(--interface core.interface --codegen-interface core.codegen-interface)

"$rattle" interface "${options[@]}" --crate-name gpu --output gpu.interface "$library/gpu/src/lib.rt"
"$rattle" codegen-interface "${options[@]}" --crate-name gpu --output gpu.codegen-interface "$library/gpu/src/lib.rt"
"$rattle" bodies "${options[@]}" --crate-name gpu --output gpu.bodies "$library/gpu/src/lib.rt"
"$rattle" bodies "${options[@]}" --interface gpu.interface --codegen-interface gpu.codegen-interface \
    --crate-name device --output device.bodies "$here/device/lib.rt"
"$emit_ptx" --crate-name device --output device.ptx device.bodies gpu.bodies core.bodies

rust=(rustc --edition 2024 -D warnings -O --out-dir . -L .)
"${rust[@]}" --crate-type rlib --crate-name gpu_core "$stack/gpu-core/src/lib.rs"
"${rust[@]}" --crate-type rlib --crate-name gpu --extern gpu_core=libgpu_core.rlib "$stack/gpu/src/lib.rs"
"${rust[@]}" --crate-name host --extern gpu=libgpu.rlib --extern gpu_core=libgpu_core.rlib "$here/host/main.rs"
./host device.ptx
