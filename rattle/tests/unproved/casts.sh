#!/bin/bash
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0

# Checks that an unproved build keeps the low bits of a number that doesn't fit an `as`, as Rust does: `rattle build
# --unproved` at each level and in a kept session, and the steps when `--lossy-casts` names the crate. A step that
# makes or checks a proof refuses that option. `build` takes it for a crate of the build, and keeps the low bits in
# every crate anyway. It runs the programs, so it needs a sandbox.
set -euo pipefail

rattle=$(realpath -s "$RATTLE")
core=$(realpath -s "$(dirname "$0")/../../library/core/core")
mkdir -p "$1"
cd "$1"

# `main` gives the number of the first cast whose value isn't Rust's, and 0 if there is none. Both sides of each
# comparison are hidden, so that the compiler can't compare fewer bits than the program has. The constant is
# computed while compiling.
cat > app.rt << 'END'
use core::hint::black_box;

const CUT: u8 = number(389) as u8;

const fn number(value: u64) -> u64 {
    value
}

fn main() -> u8 {
    if black_box(389u64) as u8 != black_box(133u8) {
        return 1;
    }
    if black_box(-1i64) as u32 != black_box(0xFFFF_FFFFu32) {
        return 2;
    }
    if black_box(0xFFFF_FF80u32) as i8 != black_box(-128i8) {
        return 3;
    }
    if black_box(0x1_0000_0007usize) as u32 != black_box(7u32) {
        return 4;
    }
    if black_box('\u{141}') as u8 != black_box(0x41u8) {
        return 5;
    }
    if black_box(-2i32) as u16 as u64 != black_box(0xFFFEu64) {
        return 6;
    }
    if CUT != black_box(133u8) {
        return 7;
    }
    0
}
END

# runs PROGRAM: it gives 0.
runs() {
    "./$1" && status=0 || status=$?
    [[ $status == 0 ]] || { echo "$1: cast $status doesn't give Rust's value"; exit 1; }
}

for level in "" --baseline -O3; do
    "$rattle" build --unproved $level --crate-name app --output "built$level" "core=$core.rti" app=app.rt,core
    runs "built$level"
done
# A session that is kept for the next build makes its crates' sessions in its own way.
echo | "$rattle" build --unproved --incremental --crate-name app --output kept "core=$core.rti" app=app.rt,core \
    > /dev/null
runs kept
"$rattle" build --unproved --lossy-casts app --crate-name app --output named "core=$core.rti" app=app.rt,core
runs named

below=(--crate-name app --interface "$core.rti" --codegen-interface "$core.rtc")
"$rattle" object --baseline --lossy-casts app "${below[@]}" --output app.rto app.rt
"$rattle" link --unproved --crate-name app --output steps--baseline "$core.rto" app.rto
runs steps--baseline
"$rattle" bodies --lossy-casts app "${below[@]}" --output app.rtb app.rt
"$rattle" object --crate-name app --output app.rts app.rtb "$core.rtg"
"$rattle" link --unproved --crate-name app --output steps "$core.rts" app.rts
runs steps
"$rattle" object -O3 --crate-name app --output app.o3.rts app.rtb "$core.rtb"
"$rattle" link --unproved --crate-name app --output steps-O3 "$core.rts" app.o3.rts
runs steps-O3

# refuses MESSAGE STEP OPTION...: the step fails with that message.
refuses() {
    if "$rattle" "${@:2}" 2> errors; then
        echo "rattle ${*:2} doesn't fail"
        exit 1
    fi
    grep -q -- "$1" errors || { echo "rattle $2 fails with another message:"; cat errors; exit 1; }
}
refuses "isn't a crate of this build" build --unproved --lossy-casts ap --crate-name app --output x \
    "core=$core.rti" app=app.rt,core
for step in logic contracts theorem typing verdict; do
    refuses "takes no \`--lossy-casts\`" $step --lossy-casts app "${below[@]}" --output x app.rt
done
