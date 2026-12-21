// Copyright 2026 Open Rattle contributors
// SPDX-License-Identifier: Apache-2.0

//! CLI entrypoint for emitting PTX or running GPU verification on the local CUDA driver.

use std::env;
use std::process::ExitCode;
use std::time::Instant;

use ptx_host::cuda_driver::{
    CudaContext, CudaError, CudaEvent, CudaStream, DeviceBuffer, PinnedBuffer,
};
use ptx_host::launch::{LaunchConfig, MatmulDims, DEFAULT_BLOCK_SIZE};
use ptx_host::ptx::{KernelKind, PtxTarget, TARGET_SM_120, TARGET_SM_70};

const SENTINEL_BITS: u32 = 0xDEAD_BEEF;
const GUARD_TAIL: usize = 37;
const TEST_COUNTS: &[u32] = &[0, 1, 3, 256, 300, 10_000];
const VEC4_TEST_COUNTS: &[u32] = &[0, 1, 2, 3, 4, 5, 7, 255, 256, 257, 300, 10_003];
const REDUCE_TEST_COUNTS: &[u32] = &[0, 1, 3, 31, 32, 33, 256, 1_000, 10_000];
const REDUCE_MAX_BLOCKS: u32 = 1024;
const MATMUL_TEST_DIMS: &[(u32, u32, u32)] = &[(1, 1, 1), (17, 19, 23), (128, 128, 128)];
const REUSE_ITERS: usize = 100;
const BENCH_WARMUP: usize = 10;
const BENCH_BW_COUNT: u32 = 16 * 1024 * 1024;
const BENCH_BW_ITERS: usize = 50;
const BENCH_PCIE_ITERS: usize = 20;
const BENCH_MATMUL_DIM: u32 = 1024;
const BENCH_MATMUL_ITERS: usize = 20;
const ALPHA: f32 = -1.375;

enum Mode {
    Help,
    EmitPtx {
        kernel: KernelKind,
        target: PtxTarget,
    },
    RunTests {
        require_gpu: bool,
        bench: bool,
    },
}

fn usage() -> &'static str {
    "Usage:\n  ptx-host [--run-tests] [--bench] [--require-gpu]\n  ptx-host --emit-ptx [vector_add|vector_add_v4|vector_scale|vector_axpy|reduce_sum_f32|matmul_tiled_f32] [--arch sm_70|sm_120]\n  ptx-host --help"
}

fn parse_args() -> Result<Mode, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        return Ok(Mode::RunTests {
            require_gpu: false,
            bench: false,
        });
    }

    let mut emit_ptx = false;
    let mut run_tests = false;
    let mut require_gpu = false;
    let mut bench = false;
    let mut kernel = KernelKind::VectorAdd;
    let mut target = TARGET_SM_70;
    let mut i = 0;

    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => return Ok(Mode::Help),
            "--run-tests" => {
                run_tests = true;
                i += 1;
            }
            "--bench" => {
                bench = true;
                i += 1;
            }
            "--require-gpu" => {
                require_gpu = true;
                i += 1;
            }
            "--emit-ptx" => {
                emit_ptx = true;
                if let Some(next) = args.get(i + 1) {
                    if !next.starts_with('-') {
                        kernel = KernelKind::parse(next)
                            .ok_or_else(|| format!("unknown kernel `{next}`"))?;
                        i += 2;
                        continue;
                    }
                }
                i += 1;
            }
            "--arch" => {
                let arch = args
                    .get(i + 1)
                    .ok_or_else(|| "missing value after --arch".to_owned())?;
                target =
                    PtxTarget::from_arch(arch).ok_or_else(|| format!("unknown arch `{arch}`"))?;
                i += 2;
            }
            other => return Err(format!("unknown argument `{other}`")),
        }
    }

    if emit_ptx && (run_tests || bench) {
        return Err("cannot combine --emit-ptx with --run-tests or --bench".to_owned());
    }
    if emit_ptx {
        Ok(Mode::EmitPtx { kernel, target })
    } else {
        Ok(Mode::RunTests { require_gpu, bench })
    }
}

fn make_inputs(len: usize) -> (Vec<f32>, Vec<f32>) {
    let special_a = [
        -0.0_f32,
        0.0_f32,
        -1.5_f32,
        3.25_f32,
        f32::from_bits(0x0000_0001), // smallest positive subnormal
        f32::from_bits(0x8000_0001), // smallest negative subnormal
        0.1_f32,
        -1024.0625_f32,
    ];
    let special_b = [
        -0.0_f32,
        -0.0_f32,
        1.5_f32,
        -0.75_f32,
        2.0_f32,
        -2.0_f32,
        -0.2_f32,
        512.03125_f32,
    ];

    let mut a = Vec::with_capacity(len);
    let mut b = Vec::with_capacity(len);
    for i in 0..len {
        if i < special_a.len() {
            a.push(special_a[i]);
            b.push(special_b[i]);
        } else {
            let signed = ((i as i32) % 251) - 125;
            let frac = ((i % 16) as f32) / 16.0;
            a.push((signed as f32) * 0.25 + frac);
            b.push((((i * 7) % 197) as i32 - 98) as f32 * 0.125 - frac * 0.5);
        }
    }
    (a, b)
}

fn assert_bit_exact(
    label: &str,
    count: usize,
    actual: &[f32],
    expected: &[f32],
) -> Result<(), String> {
    if actual.len() != expected.len() {
        return Err(format!(
            "{label}: length mismatch {} != {}",
            actual.len(),
            expected.len()
        ));
    }
    for i in 0..actual.len() {
        let ab = actual[i].to_bits();
        let eb = expected[i].to_bits();
        if ab != eb {
            let region = if i < count { "active" } else { "sentinel" };
            return Err(format!(
                "{label} ({region} index {i}, count={count}): got {} (0x{ab:08x}), expected {} (0x{eb:08x})",
                actual[i], expected[i]
            ));
        }
    }
    Ok(())
}

fn assert_close(label: &str, actual: f32, expected: f64, rel_tol: f64) -> Result<(), String> {
    let diff = (f64::from(actual) - expected).abs();
    let limit = rel_tol * expected.abs().max(1.0);
    if !actual.is_finite() || diff > limit {
        return Err(format!(
            "{label}: got {actual}, expected {expected} (diff={diff:.3e}, limit={limit:.3e})"
        ));
    }
    Ok(())
}

fn cpu_matmul_ref(a: &[f32], b: &[f32], m: usize, n: usize, k: usize) -> Vec<f64> {
    let mut c = vec![0.0_f64; m * n];
    for r in 0..m {
        for col in 0..n {
            let mut acc = 0.0_f64;
            for p in 0..k {
                acc += f64::from(a[r * k + p]) * f64::from(b[p * n + col]);
            }
            c[r * n + col] = acc;
        }
    }
    c
}

fn verify_target(ctx: &CudaContext, target: PtxTarget) -> Result<(), String> {
    let stream = CudaStream::new(ctx).map_err(|e| format!("create stream: {e}"))?;
    let ev_start = CudaEvent::new(ctx).map_err(|e| format!("create start event: {e}"))?;
    let ev_end = CudaEvent::new(ctx).map_err(|e| format!("create end event: {e}"))?;

    let mod_add = ctx
        .load_ptx(&KernelKind::VectorAdd.emit(target))
        .map_err(|e| format!("load vector_add ({}): {e}", target.arch))?;
    let mod_add_v4 = ctx
        .load_ptx(&KernelKind::VectorAddV4.emit(target))
        .map_err(|e| format!("load vector_add_v4 ({}): {e}", target.arch))?;
    let mod_scale = ctx
        .load_ptx(&KernelKind::VectorScale.emit(target))
        .map_err(|e| format!("load vector_scale ({}): {e}", target.arch))?;
    let mod_axpy = ctx
        .load_ptx(&KernelKind::VectorAxpy.emit(target))
        .map_err(|e| format!("load vector_axpy ({}): {e}", target.arch))?;
    let mod_reduce = ctx
        .load_ptx(&KernelKind::ReduceSumF32.emit(target))
        .map_err(|e| format!("load reduce_sum_f32 ({}): {e}", target.arch))?;
    let mod_matmul = ctx
        .load_ptx(&KernelKind::MatmulTiledF32.emit(target))
        .map_err(|e| format!("load matmul_tiled_f32 ({}): {e}", target.arch))?;

    let fn_add = mod_add
        .function(KernelKind::VectorAdd.name())
        .map_err(|e| format!("lookup vector_add: {e}"))?;
    let fn_add_v4 = mod_add_v4
        .function(KernelKind::VectorAddV4.name())
        .map_err(|e| format!("lookup vector_add_v4: {e}"))?;
    let fn_scale = mod_scale
        .function(KernelKind::VectorScale.name())
        .map_err(|e| format!("lookup vector_scale: {e}"))?;
    let fn_axpy = mod_axpy
        .function(KernelKind::VectorAxpy.name())
        .map_err(|e| format!("lookup vector_axpy: {e}"))?;
    let fn_reduce = mod_reduce
        .function(KernelKind::ReduceSumF32.name())
        .map_err(|e| format!("lookup reduce_sum_f32: {e}"))?;
    let fn_matmul = mod_matmul
        .function(KernelKind::MatmulTiledF32.name())
        .map_err(|e| format!("lookup matmul_tiled_f32: {e}"))?;

    let max_elem = *TEST_COUNTS
        .iter()
        .chain(VEC4_TEST_COUNTS.iter())
        .chain(REDUCE_TEST_COUNTS.iter())
        .max()
        .unwrap_or(&0) as usize;
    let max_alloc = max_elem + GUARD_TAIL;
    let (a_full, b_full) = make_inputs(max_alloc);
    let sentinel = f32::from_bits(SENTINEL_BITS);

    // Reusable device allocations across every count and kernel launch.
    let mut d_a = DeviceBuffer::from_slice(ctx, &a_full).map_err(|e| format!("upload a: {e}"))?;
    let mut d_b = DeviceBuffer::from_slice(ctx, &b_full).map_err(|e| format!("upload b: {e}"))?;
    let mut d_out =
        DeviceBuffer::<f32>::alloc(ctx, max_alloc).map_err(|e| format!("alloc out: {e}"))?;
    let mut host_out = vec![sentinel; max_alloc];
    let mut expected = vec![sentinel; max_alloc];
    let sentinel_vec = vec![sentinel; max_alloc];

    for &count in TEST_COUNTS {
        let n = count as usize;
        let len = n + GUARD_TAIL;

        // 1. vector_add
        d_out
            .copy_from_slice(&sentinel_vec)
            .map_err(|e| format!("seed sentinel: {e}"))?;
        fn_add
            .launch_vector_add(&d_a, &d_b, &mut d_out, count, DEFAULT_BLOCK_SIZE)
            .map_err(|e| format!("vector_add ({}, count={count}): {e}", target.arch))?;
        d_out
            .copy_to_slice(&mut host_out)
            .map_err(|e| format!("download vector_add: {e}"))?;
        expected.fill(sentinel);
        for i in 0..n {
            expected[i] = a_full[i] + b_full[i];
        }
        assert_bit_exact(
            &format!("{} vector_add", target.arch),
            n,
            &host_out[..len],
            &expected[..len],
        )?;

        // 2. vector_scale
        d_out
            .copy_from_slice(&sentinel_vec)
            .map_err(|e| format!("seed sentinel: {e}"))?;
        fn_scale
            .launch_vector_scale(&d_a, &mut d_out, ALPHA, count, DEFAULT_BLOCK_SIZE)
            .map_err(|e| format!("vector_scale ({}, count={count}): {e}", target.arch))?;
        d_out
            .copy_to_slice(&mut host_out)
            .map_err(|e| format!("download vector_scale: {e}"))?;
        expected.fill(sentinel);
        for i in 0..n {
            expected[i] = ALPHA * a_full[i];
        }
        assert_bit_exact(
            &format!("{} vector_scale", target.arch),
            n,
            &host_out[..len],
            &expected[..len],
        )?;

        // 3. vector_axpy (single-rounding FMA)
        d_out
            .copy_from_slice(&sentinel_vec)
            .map_err(|e| format!("seed sentinel: {e}"))?;
        fn_axpy
            .launch_vector_axpy(&d_a, &d_b, &mut d_out, ALPHA, count, DEFAULT_BLOCK_SIZE)
            .map_err(|e| format!("vector_axpy ({}, count={count}): {e}", target.arch))?;
        d_out
            .copy_to_slice(&mut host_out)
            .map_err(|e| format!("download vector_axpy: {e}"))?;
        expected.fill(sentinel);
        for i in 0..n {
            expected[i] = ALPHA.mul_add(a_full[i], b_full[i]);
        }
        assert_bit_exact(
            &format!("{} vector_axpy", target.arch),
            n,
            &host_out[..len],
            &expected[..len],
        )?;
    }

    // 4. vector_add_v4 on stream (including non-multiples of 4 + sentinel tail)
    for &count in VEC4_TEST_COUNTS {
        let n = count as usize;
        let len = n + GUARD_TAIL;
        d_out
            .copy_from_slice(&sentinel_vec)
            .map_err(|e| format!("seed sentinel v4: {e}"))?;
        let cfg = LaunchConfig::for_elementwise_vec4(count, DEFAULT_BLOCK_SIZE)
            .map_err(|e| format!("cfg v4: {e}"))?;
        fn_add_v4
            .launch_vector_add_v4_on_stream(&d_a, &d_b, &mut d_out, cfg, &stream)
            .map_err(|e| format!("vector_add_v4 ({}, count={count}): {e}", target.arch))?;
        stream.sync().map_err(|e| format!("sync v4: {e}"))?;
        d_out
            .copy_to_slice(&mut host_out)
            .map_err(|e| format!("download vector_add_v4: {e}"))?;
        expected.fill(sentinel);
        for i in 0..n {
            expected[i] = a_full[i] + b_full[i];
        }
        assert_bit_exact(
            &format!("{} vector_add_v4", target.arch),
            n,
            &host_out[..len],
            &expected[..len],
        )?;
    }

    // 5. reduce_sum_f32 (exact integer sums + fractional tolerance check)
    let int_inputs: Vec<f32> = (0..max_alloc)
        .map(|i| (((i * 3) % 17) as i32 - 8) as f32)
        .collect();
    let d_int =
        DeviceBuffer::from_slice(ctx, &int_inputs).map_err(|e| format!("upload int: {e}"))?;
    let mut d_partial = DeviceBuffer::<f32>::alloc(ctx, REDUCE_MAX_BLOCKS as usize)
        .map_err(|e| format!("alloc partial: {e}"))?;
    let mut host_partial = vec![0.0_f32; REDUCE_MAX_BLOCKS as usize];

    for &count in REDUCE_TEST_COUNTS {
        let cfg = LaunchConfig::for_reduce_256(count, REDUCE_MAX_BLOCKS)
            .map_err(|e| format!("cfg reduce: {e}"))?;
        fn_reduce
            .launch_reduce_sum_f32_on_stream(&d_int, &mut d_partial, cfg, &stream)
            .map_err(|e| format!("reduce_sum_f32 ({}, count={count}): {e}", target.arch))?;
        stream.sync().map_err(|e| format!("sync reduce: {e}"))?;
        if cfg.is_noop() {
            continue;
        }
        d_partial
            .copy_to_slice(&mut host_partial)
            .map_err(|e| format!("download partial: {e}"))?;
        let blocks = cfg.grid.x as usize;
        let gpu_sum: f32 = host_partial[..blocks].iter().copied().sum();
        let cpu_sum: i64 = int_inputs[..count as usize].iter().map(|&v| v as i64).sum();
        let exp_f32 = cpu_sum as f32;
        if gpu_sum.to_bits() != exp_f32.to_bits() {
            return Err(format!(
                "{} reduce_sum_f32 (count={count}): got {gpu_sum} (0x{:08x}), expected {exp_f32} (0x{:08x})",
                target.arch,
                gpu_sum.to_bits(),
                exp_f32.to_bits()
            ));
        }
    }
    let frac_count = 10_000u32;
    let frac_cfg = LaunchConfig::for_reduce_256(frac_count, REDUCE_MAX_BLOCKS)
        .map_err(|e| format!("cfg frac reduce: {e}"))?;
    fn_reduce
        .launch_reduce_sum_f32_on_stream(&d_a, &mut d_partial, frac_cfg, &stream)
        .map_err(|e| format!("reduce_sum_f32 frac ({}): {e}", target.arch))?;
    stream
        .sync()
        .map_err(|e| format!("sync frac reduce: {e}"))?;
    d_partial
        .copy_to_slice(&mut host_partial)
        .map_err(|e| format!("download frac partial: {e}"))?;
    let frac_gpu: f64 = host_partial[..frac_cfg.grid.x as usize]
        .iter()
        .map(|&v| f64::from(v))
        .sum();
    let frac_cpu: f64 = a_full[..frac_count as usize]
        .iter()
        .map(|&v| f64::from(v))
        .sum();
    assert_close(
        &format!("{} reduce_sum_f32 frac", target.arch),
        frac_gpu as f32,
        frac_cpu,
        1e-4,
    )?;

    // 6. matmul_tiled_f32 (exact integer tiles + odd dims + sentinel tail + fractional)
    for &(m, n, k) in MATMUL_TEST_DIMS {
        let (mu, nu, ku) = (m as usize, n as usize, k as usize);
        let a_mat: Vec<f32> = (0..mu * ku)
            .map(|i| (((i * 7 + 3) % 11) as i32 - 5) as f32)
            .collect();
        let b_mat: Vec<f32> = (0..ku * nu)
            .map(|i| (((i * 5 + 1) % 9) as i32 - 4) as f32)
            .collect();
        let c_len = mu * nu + GUARD_TAIL;
        let d_ma = DeviceBuffer::from_slice(ctx, &a_mat).map_err(|e| format!("upload ma: {e}"))?;
        let d_mb = DeviceBuffer::from_slice(ctx, &b_mat).map_err(|e| format!("upload mb: {e}"))?;
        let mut d_mc = DeviceBuffer::from_slice(ctx, &vec![sentinel; c_len])
            .map_err(|e| format!("mc: {e}"))?;
        fn_matmul
            .launch_matmul_tiled_f32_on_stream(
                &d_ma,
                &d_mb,
                &mut d_mc,
                MatmulDims::new(m, n, k),
                &stream,
            )
            .map_err(|e| format!("matmul ({}, {m}x{n}x{k}): {e}", target.arch))?;
        stream.sync().map_err(|e| format!("sync matmul: {e}"))?;
        let mut c_host = vec![0.0_f32; c_len];
        d_mc.copy_to_slice(&mut c_host)
            .map_err(|e| format!("download mc: {e}"))?;
        let c_ref = cpu_matmul_ref(&a_mat, &b_mat, mu, nu, ku);
        let mut c_exp = vec![sentinel; c_len];
        for i in 0..mu * nu {
            c_exp[i] = c_ref[i] as f32;
        }
        assert_bit_exact(
            &format!("{} matmul_tiled_f32 {m}x{n}x{k}", target.arch),
            mu * nu,
            &c_host,
            &c_exp,
        )?;
    }
    // Fractional 17x19x23 matmul check
    {
        let (m, n, k) = (17u32, 19u32, 23u32);
        let (mu, nu, ku) = (m as usize, n as usize, k as usize);
        let a_mat: Vec<f32> = (0..mu * ku)
            .map(|i| ((i % 29) as f32 - 14.0) * 0.1)
            .collect();
        let b_mat: Vec<f32> = (0..ku * nu)
            .map(|i| ((i % 31) as f32 - 15.0) * 0.05)
            .collect();
        let d_ma = DeviceBuffer::from_slice(ctx, &a_mat).map_err(|e| format!("upload fma: {e}"))?;
        let d_mb = DeviceBuffer::from_slice(ctx, &b_mat).map_err(|e| format!("upload fmb: {e}"))?;
        let mut d_mc =
            DeviceBuffer::<f32>::alloc(ctx, mu * nu).map_err(|e| format!("alloc fmc: {e}"))?;
        fn_matmul
            .launch_matmul_tiled_f32_on_stream(
                &d_ma,
                &d_mb,
                &mut d_mc,
                MatmulDims::new(m, n, k),
                &stream,
            )
            .map_err(|e| format!("matmul frac ({}): {e}", target.arch))?;
        stream
            .sync()
            .map_err(|e| format!("sync frac matmul: {e}"))?;
        let mut c_host = vec![0.0_f32; mu * nu];
        d_mc.copy_to_slice(&mut c_host)
            .map_err(|e| format!("download fmc: {e}"))?;
        let c_ref = cpu_matmul_ref(&a_mat, &b_mat, mu, nu, ku);
        for (i, &actual) in c_host.iter().enumerate() {
            assert_close(
                &format!("{} matmul frac idx={i}", target.arch),
                actual,
                c_ref[i],
                1e-4,
            )?;
        }
    }

    // 7. PinnedBuffer async H2D -> vector_add_v4 -> D2H round-trip with CudaEvent timing
    let rt_count = 10_003u32;
    let rt_len = rt_count as usize;
    let mut h_in_a = PinnedBuffer::<f32>::alloc(ctx, rt_len).map_err(|e| format!("pin a: {e}"))?;
    let mut h_in_b = PinnedBuffer::<f32>::alloc(ctx, rt_len).map_err(|e| format!("pin b: {e}"))?;
    let mut h_out = PinnedBuffer::<f32>::alloc(ctx, rt_len).map_err(|e| format!("pin out: {e}"))?;
    h_in_a.as_mut_slice().copy_from_slice(&a_full[..rt_len]);
    h_in_b.as_mut_slice().copy_from_slice(&b_full[..rt_len]);
    let mut d_rt_a = DeviceBuffer::<f32>::alloc(ctx, rt_len).map_err(|e| format!("rt a: {e}"))?;
    let mut d_rt_b = DeviceBuffer::<f32>::alloc(ctx, rt_len).map_err(|e| format!("rt b: {e}"))?;
    let mut d_rt_out =
        DeviceBuffer::<f32>::alloc(ctx, rt_len).map_err(|e| format!("rt out: {e}"))?;
    let rt_cfg = LaunchConfig::for_elementwise_vec4(rt_count, DEFAULT_BLOCK_SIZE)
        .map_err(|e| format!("rt cfg: {e}"))?;

    ev_start
        .record(&stream)
        .map_err(|e| format!("ev start: {e}"))?;
    h_in_a
        .copy_to_device_async(&mut d_rt_a, &stream)
        .map_err(|e| format!("async h2d a: {e}"))?;
    h_in_b
        .copy_to_device_async(&mut d_rt_b, &stream)
        .map_err(|e| format!("async h2d b: {e}"))?;
    fn_add_v4
        .launch_vector_add_v4_on_stream(&d_rt_a, &d_rt_b, &mut d_rt_out, rt_cfg, &stream)
        .map_err(|e| format!("rt v4: {e}"))?;
    h_out
        .copy_from_device_async(&d_rt_out, &stream)
        .map_err(|e| format!("async d2h out: {e}"))?;
    ev_end.record(&stream).map_err(|e| format!("ev end: {e}"))?;
    ev_end.sync().map_err(|e| format!("ev sync: {e}"))?;
    let rt_ms = CudaEvent::elapsed_ms(&ev_start, &ev_end).map_err(|e| format!("elapsed: {e}"))?;
    if !rt_ms.is_finite() || rt_ms < 0.0 {
        return Err(format!("invalid CudaEvent elapsed_ms: {rt_ms}"));
    }
    let rt_exp: Vec<f32> = (0..rt_len).map(|i| a_full[i] + b_full[i]).collect();
    assert_bit_exact(
        &format!("{} pinned_async_v4_roundtrip", target.arch),
        rt_len,
        h_out.as_slice(),
        &rt_exp,
    )?;

    // Verify zero-length DeviceBuffer and PinnedBuffer edge cases.
    let d_empty_a = DeviceBuffer::<f32>::alloc(ctx, 0).map_err(|e| format!("empty a: {e}"))?;
    let d_empty_b = DeviceBuffer::<f32>::alloc(ctx, 0).map_err(|e| format!("empty b: {e}"))?;
    let mut d_empty_out =
        DeviceBuffer::<f32>::alloc(ctx, 0).map_err(|e| format!("empty out: {e}"))?;
    let p_empty = PinnedBuffer::<f32>::alloc(ctx, 0).map_err(|e| format!("empty pin: {e}"))?;
    p_empty
        .copy_to_device_async(&mut d_empty_out, &stream)
        .map_err(|e| format!("empty async h2d: {e}"))?;
    fn_add
        .launch_vector_add(
            &d_empty_a,
            &d_empty_b,
            &mut d_empty_out,
            0,
            DEFAULT_BLOCK_SIZE,
        )
        .map_err(|e| format!("empty vector_add: {e}"))?;
    let empty_v4 = LaunchConfig::for_elementwise_vec4(0, DEFAULT_BLOCK_SIZE)
        .map_err(|e| format!("empty v4 cfg: {e}"))?;
    fn_add_v4
        .launch_vector_add_v4_on_stream(&d_empty_a, &d_empty_b, &mut d_empty_out, empty_v4, &stream)
        .map_err(|e| format!("empty vector_add_v4: {e}"))?;

    // Reuse existing buffers across REUSE_ITERS launches (zero reallocations inside loop).
    d_a.copy_from_slice(&a_full)
        .map_err(|e| format!("reupload a: {e}"))?;
    d_b.copy_from_slice(&b_full)
        .map_err(|e| format!("reupload b: {e}"))?;
    let bench_count = 10_000u32;
    let start = Instant::now();
    for _ in 0..REUSE_ITERS {
        fn_axpy
            .launch_vector_axpy(
                &d_a,
                &d_b,
                &mut d_out,
                ALPHA,
                bench_count,
                DEFAULT_BLOCK_SIZE,
            )
            .map_err(|e| format!("reuse loop axpy: {e}"))?;
    }
    let elapsed = start.elapsed();
    let per_iter_us = elapsed.as_secs_f64() * 1_000_000.0 / (REUSE_ITERS as f64);

    println!(
        "PASS target={} ptx={} kernels=6 counts=bit-exact sentinel_tail={} pinned_rt={:.3} ms reuse={}x axpy(n={}) avg={:.1} us/launch",
        target.arch, target.version, GUARD_TAIL, rt_ms, REUSE_ITERS, bench_count, per_iter_us
    );
    Ok(())
}

fn bench_target(ctx: &CudaContext, target: PtxTarget) -> Result<(), String> {
    let stream = CudaStream::new(ctx).map_err(|e| format!("create bench stream: {e}"))?;
    let ev_start = CudaEvent::new(ctx).map_err(|e| format!("create bench start: {e}"))?;
    let ev_end = CudaEvent::new(ctx).map_err(|e| format!("create bench end: {e}"))?;

    let mod_add = ctx
        .load_ptx(&KernelKind::VectorAdd.emit(target))
        .map_err(|e| format!("load vector_add ({}): {e}", target.arch))?;
    let mod_add_v4 = ctx
        .load_ptx(&KernelKind::VectorAddV4.emit(target))
        .map_err(|e| format!("load vector_add_v4 ({}): {e}", target.arch))?;
    let mod_reduce = ctx
        .load_ptx(&KernelKind::ReduceSumF32.emit(target))
        .map_err(|e| format!("load reduce_sum_f32 ({}): {e}", target.arch))?;
    let mod_matmul = ctx
        .load_ptx(&KernelKind::MatmulTiledF32.emit(target))
        .map_err(|e| format!("load matmul_tiled_f32 ({}): {e}", target.arch))?;

    let fn_add = mod_add
        .function(KernelKind::VectorAdd.name())
        .map_err(|e| format!("lookup vector_add: {e}"))?;
    let fn_add_v4 = mod_add_v4
        .function(KernelKind::VectorAddV4.name())
        .map_err(|e| format!("lookup vector_add_v4: {e}"))?;
    let fn_reduce = mod_reduce
        .function(KernelKind::ReduceSumF32.name())
        .map_err(|e| format!("lookup reduce_sum_f32: {e}"))?;
    let fn_matmul = mod_matmul
        .function(KernelKind::MatmulTiledF32.name())
        .map_err(|e| format!("lookup matmul_tiled_f32: {e}"))?;

    let n = BENCH_BW_COUNT as usize;
    let mut h_pin = PinnedBuffer::<f32>::alloc(ctx, n).map_err(|e| format!("alloc pin: {e}"))?;
    h_pin.as_mut_slice().fill(1.25_f32);
    let mut d_a = DeviceBuffer::<f32>::alloc(ctx, n).map_err(|e| format!("alloc a: {e}"))?;
    let d_b =
        DeviceBuffer::from_slice(ctx, h_pin.as_slice()).map_err(|e| format!("alloc b: {e}"))?;
    let mut d_out = DeviceBuffer::<f32>::alloc(ctx, n).map_err(|e| format!("alloc out: {e}"))?;
    let mut d_partial = DeviceBuffer::<f32>::alloc(ctx, REDUCE_MAX_BLOCKS as usize)
        .map_err(|e| format!("alloc partial: {e}"))?;
    h_pin
        .copy_to_device_async(&mut d_a, &stream)
        .map_err(|e| format!("seed d_a: {e}"))?;
    stream.sync().map_err(|e| format!("seed sync: {e}"))?;

    let cfg_add = LaunchConfig::for_elementwise(BENCH_BW_COUNT, DEFAULT_BLOCK_SIZE)
        .map_err(|e| format!("cfg add: {e}"))?;
    let cfg_v4 = LaunchConfig::for_elementwise_vec4(BENCH_BW_COUNT, DEFAULT_BLOCK_SIZE)
        .map_err(|e| format!("cfg v4: {e}"))?;
    let cfg_reduce = LaunchConfig::for_reduce_256(BENCH_BW_COUNT, REDUCE_MAX_BLOCKS)
        .map_err(|e| format!("cfg reduce: {e}"))?;

    // 1. vector_add scalar (16M f32, 192 MiB traffic/launch)
    let add_bytes = (n as f64) * 3.0 * (std::mem::size_of::<f32>() as f64);
    for _ in 0..BENCH_WARMUP {
        fn_add
            .launch_vector_add_on_stream(&d_a, &d_b, &mut d_out, cfg_add, &stream)
            .map_err(|e| format!("warmup add: {e}"))?;
    }
    ev_start
        .record(&stream)
        .map_err(|e| format!("add start: {e}"))?;
    for _ in 0..BENCH_BW_ITERS {
        fn_add
            .launch_vector_add_on_stream(&d_a, &d_b, &mut d_out, cfg_add, &stream)
            .map_err(|e| format!("bench add: {e}"))?;
    }
    ev_end
        .record(&stream)
        .map_err(|e| format!("add end: {e}"))?;
    ev_end.sync().map_err(|e| format!("add sync: {e}"))?;
    let add_ms = CudaEvent::elapsed_ms(&ev_start, &ev_end).map_err(|e| format!("add ms: {e}"))?;
    let add_gbps = add_bytes * (BENCH_BW_ITERS as f64) / (f64::from(add_ms) * 1e-3) / 1e9;

    // 2. vector_add_v4 (16M f32, 192 MiB traffic/launch)
    for _ in 0..BENCH_WARMUP {
        fn_add_v4
            .launch_vector_add_v4_on_stream(&d_a, &d_b, &mut d_out, cfg_v4, &stream)
            .map_err(|e| format!("warmup v4: {e}"))?;
    }
    ev_start
        .record(&stream)
        .map_err(|e| format!("v4 start: {e}"))?;
    for _ in 0..BENCH_BW_ITERS {
        fn_add_v4
            .launch_vector_add_v4_on_stream(&d_a, &d_b, &mut d_out, cfg_v4, &stream)
            .map_err(|e| format!("bench v4: {e}"))?;
    }
    ev_end.record(&stream).map_err(|e| format!("v4 end: {e}"))?;
    ev_end.sync().map_err(|e| format!("v4 sync: {e}"))?;
    let v4_ms = CudaEvent::elapsed_ms(&ev_start, &ev_end).map_err(|e| format!("v4 ms: {e}"))?;
    let v4_gbps = add_bytes * (BENCH_BW_ITERS as f64) / (f64::from(v4_ms) * 1e-3) / 1e9;

    // 3. reduce_sum_f32 (16M f32, 64 MiB read/launch)
    let single_buf_bytes = (n as f64) * (std::mem::size_of::<f32>() as f64);
    for _ in 0..BENCH_WARMUP {
        fn_reduce
            .launch_reduce_sum_f32_on_stream(&d_a, &mut d_partial, cfg_reduce, &stream)
            .map_err(|e| format!("warmup reduce: {e}"))?;
    }
    ev_start
        .record(&stream)
        .map_err(|e| format!("reduce start: {e}"))?;
    for _ in 0..BENCH_BW_ITERS {
        fn_reduce
            .launch_reduce_sum_f32_on_stream(&d_a, &mut d_partial, cfg_reduce, &stream)
            .map_err(|e| format!("bench reduce: {e}"))?;
    }
    ev_end
        .record(&stream)
        .map_err(|e| format!("reduce end: {e}"))?;
    ev_end.sync().map_err(|e| format!("reduce sync: {e}"))?;
    let reduce_ms =
        CudaEvent::elapsed_ms(&ev_start, &ev_end).map_err(|e| format!("reduce ms: {e}"))?;
    let reduce_gbps =
        single_buf_bytes * (BENCH_BW_ITERS as f64) / (f64::from(reduce_ms) * 1e-3) / 1e9;

    // 4. matmul_tiled_f32 (1024x1024x1024, 2 * 1024^3 FLOPs/launch)
    let mm_dim = BENCH_MATMUL_DIM;
    let mm_elems = (mm_dim as usize) * (mm_dim as usize);
    let mm_dims = MatmulDims::new(mm_dim, mm_dim, mm_dim);
    let mm_init = vec![0.5_f32; mm_elems];
    let d_ma = DeviceBuffer::from_slice(ctx, &mm_init).map_err(|e| format!("alloc ma: {e}"))?;
    let d_mb = DeviceBuffer::from_slice(ctx, &mm_init).map_err(|e| format!("alloc mb: {e}"))?;
    let mut d_mc =
        DeviceBuffer::<f32>::alloc(ctx, mm_elems).map_err(|e| format!("alloc mc: {e}"))?;
    for _ in 0..5 {
        fn_matmul
            .launch_matmul_tiled_f32_on_stream(&d_ma, &d_mb, &mut d_mc, mm_dims, &stream)
            .map_err(|e| format!("warmup matmul: {e}"))?;
    }
    ev_start
        .record(&stream)
        .map_err(|e| format!("matmul start: {e}"))?;
    for _ in 0..BENCH_MATMUL_ITERS {
        fn_matmul
            .launch_matmul_tiled_f32_on_stream(&d_ma, &d_mb, &mut d_mc, mm_dims, &stream)
            .map_err(|e| format!("bench matmul: {e}"))?;
    }
    ev_end
        .record(&stream)
        .map_err(|e| format!("matmul end: {e}"))?;
    ev_end.sync().map_err(|e| format!("matmul sync: {e}"))?;
    let mm_ms = CudaEvent::elapsed_ms(&ev_start, &ev_end).map_err(|e| format!("matmul ms: {e}"))?;
    let mm_flops = 2.0 * (mm_dim as f64).powi(3) * (BENCH_MATMUL_ITERS as f64);
    let mm_gflops = mm_flops / (f64::from(mm_ms) * 1e-3) / 1e9;

    // 5. PinnedBuffer async H2D & D2H PCIe bandwidth (16M f32, 64 MiB/transfer)
    for _ in 0..5 {
        h_pin
            .copy_to_device_async(&mut d_a, &stream)
            .map_err(|e| format!("warmup h2d: {e}"))?;
    }
    ev_start
        .record(&stream)
        .map_err(|e| format!("h2d start: {e}"))?;
    for _ in 0..BENCH_PCIE_ITERS {
        h_pin
            .copy_to_device_async(&mut d_a, &stream)
            .map_err(|e| format!("bench h2d: {e}"))?;
    }
    ev_end
        .record(&stream)
        .map_err(|e| format!("h2d end: {e}"))?;
    ev_end.sync().map_err(|e| format!("h2d sync: {e}"))?;
    let h2d_ms = CudaEvent::elapsed_ms(&ev_start, &ev_end).map_err(|e| format!("h2d ms: {e}"))?;
    let h2d_gbps = single_buf_bytes * (BENCH_PCIE_ITERS as f64) / (f64::from(h2d_ms) * 1e-3) / 1e9;

    for _ in 0..5 {
        h_pin
            .copy_from_device_async(&d_a, &stream)
            .map_err(|e| format!("warmup d2h: {e}"))?;
    }
    ev_start
        .record(&stream)
        .map_err(|e| format!("d2h start: {e}"))?;
    for _ in 0..BENCH_PCIE_ITERS {
        h_pin
            .copy_from_device_async(&d_a, &stream)
            .map_err(|e| format!("bench d2h: {e}"))?;
    }
    ev_end
        .record(&stream)
        .map_err(|e| format!("d2h end: {e}"))?;
    ev_end.sync().map_err(|e| format!("d2h sync: {e}"))?;
    let d2h_ms = CudaEvent::elapsed_ms(&ev_start, &ev_end).map_err(|e| format!("d2h ms: {e}"))?;
    let d2h_gbps = single_buf_bytes * (BENCH_PCIE_ITERS as f64) / (f64::from(d2h_ms) * 1e-3) / 1e9;

    println!(
        "BENCH target={} ptx={} | add(16M,{}x)={:.1} GB/s ({:.3} ms) | add_v4(16M,{}x)={:.1} GB/s ({:.3} ms) | reduce(16M,{}x)={:.1} GB/s ({:.3} ms) | matmul(1024^3,{}x)={:.1} GFLOPS ({:.2} TFLOPS, {:.3} ms) | pcie_h2d(64MiB,{}x)={:.1} GB/s | pcie_d2h(64MiB,{}x)={:.1} GB/s",
        target.arch,
        target.version,
        BENCH_BW_ITERS,
        add_gbps,
        add_ms / (BENCH_BW_ITERS as f32),
        BENCH_BW_ITERS,
        v4_gbps,
        v4_ms / (BENCH_BW_ITERS as f32),
        BENCH_BW_ITERS,
        reduce_gbps,
        reduce_ms / (BENCH_BW_ITERS as f32),
        BENCH_MATMUL_ITERS,
        mm_gflops,
        mm_gflops / 1000.0,
        mm_ms / (BENCH_MATMUL_ITERS as f32),
        BENCH_PCIE_ITERS,
        h2d_gbps,
        BENCH_PCIE_ITERS,
        d2h_gbps
    );
    Ok(())
}

fn run_tests(require_gpu: bool, bench: bool) -> ExitCode {
    let ctx = match CudaContext::new(0) {
        Ok(ctx) => ctx,
        Err(CudaError::DriverUnavailable(reason)) => {
            if require_gpu {
                eprintln!("FAIL: CUDA GPU required, but driver unavailable: {reason}");
                return ExitCode::FAILURE;
            }
            println!("SKIP: CUDA driver unavailable ({reason})");
            return ExitCode::SUCCESS;
        }
        Err(err) => {
            if require_gpu {
                eprintln!("FAIL: failed to initialize CUDA device 0: {err}");
                return ExitCode::FAILURE;
            }
            println!("SKIP: could not initialize CUDA device 0 ({err})");
            return ExitCode::SUCCESS;
        }
    };

    let (major, minor) = ctx.compute_capability();
    println!("GPU: {} (sm_{}{})", ctx.device_name(), major, minor);

    let mut targets = vec![TARGET_SM_70];
    if major >= 12 {
        targets.push(TARGET_SM_120);
    }

    for target in targets {
        if let Err(err) = verify_target(&ctx, target) {
            eprintln!("FAIL: {err}");
            return ExitCode::FAILURE;
        }
        if bench {
            if let Err(err) = bench_target(&ctx, target) {
                eprintln!("FAIL: {err}");
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    match parse_args() {
        Ok(Mode::Help) => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        Ok(Mode::EmitPtx { kernel, target }) => {
            print!("{}", kernel.emit(target));
            ExitCode::SUCCESS
        }
        Ok(Mode::RunTests { require_gpu, bench }) => run_tests(require_gpu, bench),
        Err(err) => {
            eprintln!("error: {err}\n{}", usage());
            ExitCode::FAILURE
        }
    }
}
