// Copyright 2026 Open Rattle contributors
// SPDX-License-Identifier: Apache-2.0

//! The host of the end-to-end test: loads the PTX that `emit_ptx` wrote for `device/lib.rt` with `stack/gpu`, runs
//! its kernels on the first GPU, and compares each number with the CPU's. The copies go on a stream from pinned
//! memory, and two events time the largest launch. Past the end of each array are numbers that nothing may change.

use gpu::{Error, Gpu, Module};
use gpu_core::{Arg, Dim3, Launch};

/// The numbers past the end of each array.
const TAIL: usize = 64;
const UNTOUCHED: f32 = -12345.5;
const THREADS: u32 = 256;

/// The number at `index` of the array `which`: now and then one that rounds or compares oddly.
fn number(which: u32, index: usize) -> f32 {
    let mixed = (index as u32).wrapping_mul(2_654_435_761).wrapping_add(which.wrapping_mul(40_503));
    match mixed % 97 {
        0 => f32::NAN,
        1 => f32::INFINITY,
        2 => f32::NEG_INFINITY,
        3 => -0.0,
        4 => f32::MIN_POSITIVE / 8.0,
        5 => f32::MAX,
        _ => (mixed >> 8) as f32 / 1000.0 - 8000.0,
    }
}

/// The same bits, or both not a number.
fn same(a: f32, b: f32) -> bool {
    a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
}

/// Runs `kernel` over `n` numbers, its arguments in the order `first`, the two arrays it reads or writes, `n`, and
/// gives what the array at `result` holds after, with the milliseconds it took.
fn run(
    gpu: &Gpu,
    module: &Module<'_>,
    kernel: &str,
    n: usize,
    first: Option<f32>,
    arrays: &[Vec<f32>],
    result: usize,
) -> Result<(Vec<f32>, f32), Error> {
    let mut sources = Vec::new();
    let mut buffers = Vec::new();
    for array in arrays {
        let mut pinned = gpu.pinned::<f32>(array.len())?;
        pinned.copy_from_slice(array);
        sources.push(pinned);
        buffers.push(gpu.buffer::<f32>(array.len())?);
    }
    let mut back = gpu.pinned::<f32>(arrays[result].len())?;
    let mut arguments: Vec<Arg> = first.map(Arg::F32).into_iter().collect();
    arguments.extend(buffers.iter().map(|buffer| buffer.arg()));
    arguments.push(Arg::U32(n as u32));
    let grid = Dim3::line((n.max(1) as u32).div_ceil(THREADS));
    let launch = Launch { grid, block: Dim3::line(THREADS), shared_bytes: 0 };

    let stream = gpu.stream()?;
    let (start, end) = (gpu.event()?, gpu.event()?);
    stream.scope(|scope| {
        for (buffer, source) in buffers.iter().zip(&sources) {
            scope.write(buffer, source)?;
        }
        stream.record(&start)?;
        // SAFETY: the kernel touches the first `n` numbers of each array, and each has `n` and `TAIL` more. The
        // buffers live past the scope.
        unsafe { scope.launch(module, kernel, &launch, &arguments)? };
        stream.record(&end)?;
        scope.read(&buffers[result], &mut back)
    })?;
    let milliseconds = end.since(&start)?;
    Ok((back.to_vec(), milliseconds))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("usage: host KERNELS.ptx")?;
    let ptx = std::fs::read_to_string(path)?;
    let gpu = Gpu::new(0)?;
    println!("{}", gpu.name()?);
    let module = gpu.load(&ptx)?;

    let mut compared = 0u64;
    let mut wrong = 0u64;
    for n in [0, 1, 7, 255, 256, 257, 1000, 100_003, 1 << 20] {
        let input = |which| (0..n + TAIL).map(|i| number(which, i)).collect::<Vec<f32>>();
        let (a, b) = (input(1), input(2));
        let untouched = vec![UNTOUCHED; n + TAIL];

        let (sums, add_time) = run(&gpu, &module, "vector_add", n, None, &[a.clone(), b.clone(), untouched], 2)?;
        let mut old = b.clone();
        old[n..].fill(UNTOUCHED);
        let factor = 1.5f32;
        let (scaled, saxpy_time) = run(&gpu, &module, "saxpy", n, Some(factor), &[a.clone(), old.clone()], 1)?;

        for i in 0..n + TAIL {
            let add = if i < n { a[i] + b[i] } else { UNTOUCHED };
            let saxpy = if i < n { factor * a[i] + old[i] } else { UNTOUCHED };
            for (name, got, expected) in [("vector_add", sums[i], add), ("saxpy", scaled[i], saxpy)] {
                compared += 1;
                if !same(got, expected) {
                    wrong += 1;
                    if wrong <= 5 {
                        println!("{name}, n = {n}, at {i}: {got:?} on the GPU, {expected:?} on the CPU");
                    }
                }
            }
        }
        println!("n = {n}: vector_add {add_time:.3} ms, saxpy {saxpy_time:.3} ms");
    }
    println!("{compared} numbers compared, {wrong} differences");
    if wrong != 0 {
        return Err("the GPU and the CPU differ".into());
    }
    Ok(())
}
