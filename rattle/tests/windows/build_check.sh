#!/bin/bash
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0

# Builds `std` for Linux, with the compiler under test, and runs build.sh: it links each program of src/ for Windows with
# the program `link_windows` (the last argument), reads each file back and checks the refusals. Running the files needs
# Windows: see run.cmd.
set -euo pipefail

rattle=$(realpath -s "$RATTLE")
here=$(realpath -s "$(dirname "$0")")
library=$here/../../library
link_windows=$(realpath -s "${@: -1}")
work=$1
mkdir -p "$work"
cd "$work"

crates=(core global os access heap alloc std)
list=$(IFS=,; echo "${crates[*]}")
declare -A below=([core]="" [global]="core" [os]="core" [access]="core os" [heap]="core access os" [alloc]="core global" \
    [std]="core access alloc global heap os")

mkdir -p std
for crate in "${crates[@]}"; do
    options=()
    for dependency in ${below[$crate]}; do
        options+=(--interface "$work/std/$dependency.interface" --codegen-interface "$work/std/$dependency.codegen-interface")
    done
    for step in interface codegen-interface; do
        "$rattle" "$step" --library-crates "$list" --crate-name "$crate" --output "std/$crate.$step" "${options[@]}" "$library/$crate/src/lib.rt"
    done
    "$rattle" object --library-crates "$list" --crate-name "$crate" --output "std/$crate.object" --baseline "${options[@]}" "$library/$crate/src/lib.rt"
done

bash "$here/build.sh" "$rattle" std win "$link_windows"
