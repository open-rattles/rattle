# ptx-host

Zero-dependency Rust PTX emitter and cross-platform CUDA Driver API host runner for Open Rattle issues `#22` and `#297` (CUDA-compatible PTX, not a CUDA clone).

GPU compute is the **most research-heavy row** of the roadmap. This example sits at assurance level **A1**: the PTX emitter, NVIDIA's PTX-to-SASS compiler, the CUDA driver, GPU firmware, and GPU hardware are all trusted, and every foreign function signature in `src/cuda_driver.rs` is documented as an A1 axiom.

## Layout

- `Cargo.toml` — standalone `std`-only crate (`edition = "2021"`, zero external dependencies, empty `[workspace]` table so Cargo never merges into parent workspaces).
- `src/ptx.rs` — safe, zero-`unsafe` PTX emitter targeting portable `PTX 8.0` / `sm_70` (default, Volta through Blackwell via driver JIT) and native `PTX 9.0` / `sm_120`. Emits six kernels with explicit `cvta.to.global.u64`, `.param .u64` pointers before scalar params, overflow-safe 64-bit byte offsets (`mul.wide.u32` / `shl.b64`), explicit IEEE-754 `rn` ops, and exact single-allocation `String::with_capacity` buffers:
  - `vector_add` (`add.rn.f32`), `vector_scale` (`mul.rn.f32`), `vector_axpy` (`fma.rn.f32`)
  - `vector_add_v4` (128-bit coalesced `ld.global.v4.f32` / `st.global.v4.f32` for `count / 4` vectors plus branch-free scalar tail for `count % 4`)
  - `reduce_sum_f32` (grid-stride `u64` loop over fixed 256-thread blocks / 8 warps, `shfl.sync.bfly.b32` with mask `0xffffffff`, 32-byte `.shared` scratch, uniform `bar.sync 0`)
  - `matmul_tiled_f32` (16×16 `.shared` tiled `C = A * B`, two 1024-byte tiles, zero-filled OOB loads for uniform `bar.sync 0`, 16× unrolled `fma.rn.f32`)
- `src/launch.rs` — safe, zero-`unsafe` launch geometry and buffer bounds checks: `Dim3`, `MatmulDims`, `DEFAULT_BLOCK_SIZE = 256`, `REDUCE_BLOCK_SIZE = 256`, `MATMUL_TILE_SIZE = 16`, `VEC4_ALIGN = 16`, `overflow_safe_blocks` (no `u32` overflow even at `u32::MAX`), `vec4_thread_count`, `DeviceSliceSpec`, `LaunchConfig::{for_elementwise, for_elementwise_vec4, for_reduce_256, for_matmul_2d}`, and `validate_{launch, launch_unary, launch_vec4, vec4_alignment, reduce_256, matmul}`.
- `src/cuda_driver.rs` — the only module containing `unsafe`. Runtime loader for `nvcuda.dll` (Windows) and `libcuda.so.1` (Linux, linking `dl` for glibc < 2.34 compatibility) with no link-time dependency on the CUDA toolkit. Gracefully returns `CudaError::DriverUnavailable` when no driver or GPU is present. Resolves stream (`cuStreamCreate`, `cuStreamSynchronize`, `cuStreamDestroy_v2`), event (`cuEventCreate`, `cuEventRecord`, `cuEventSynchronize`, `cuEventElapsedTime_v2` with fallback to `cuEventElapsedTime`, `cuEventDestroy_v2`), pinned-memory (`cuMemHostAlloc`, `cuMemFreeHost`), and async copy (`cuMemcpyHtoDAsync_v2`, `cuMemcpyDtoHAsync_v2`) symbols verified against CUDA 13.3 `cuda.h` (line 175 remaps `cuEventElapsedTime` to `cuEventElapsedTime_v2`). Provides single-threaded (`Rc`-based, `!Send`/`!Sync`) RAII wrappers: `CudaContext`, reusable `DeviceBuffer<T>`, `CudaStream`, `CudaEvent`, zero-initialized `PinnedBuffer<T>` (skips `cuMemHostAlloc(0)`), `CudaModule`, and `CudaFunction` (retains all legacy sync/async helpers and adds `launch_vector_add_on_stream`, `launch_vector_add_v4_on_stream`, `launch_reduce_sum_f32_on_stream`, and `launch_matmul_tiled_f32_on_stream` with `Rc::ptr_eq` context checks on every resource and null-handle checks).
- `src/tests.rs` — pure host unit tests (no GPU required, including exact single-allocation capacity, parameter ordering, brace balance, PTX instruction presence, overflow, alignment, and matmul/reduce validation tests) plus an `#[ignore]` hardware smoke test.
- `src/main.rs` — CLI binary supporting `--emit-ptx` (all 6 kernels), `--run-tests` (default; add `--require-gpu` to fail instead of skipping when no GPU is present), and `--bench` (GPU-side `CudaEvent` timing for scalar vs vectorized bandwidth, reduction bandwidth, tiled matmul GFLOPS/TFLOPS, and pinned PCIe H2D/D2H bandwidth).

## Usage

```sh
# Run pure unit tests (works on any host without a GPU)
cargo test

# Emit PTX to stdout
cargo run -- --emit-ptx vector_axpy --arch sm_70
cargo run -- --emit-ptx vector_add_v4 --arch sm_120
cargo run -- --emit-ptx reduce_sum_f32 --arch sm_70
cargo run -- --emit-ptx matmul_tiled_f32 --arch sm_120

# Run hardware verification (exits 0 with SKIP if no GPU/driver is found)
cargo run -- --run-tests

# Require a local NVIDIA GPU (fails if unavailable)
cargo run -- --run-tests --require-gpu

# Run release hardware tests and latency/bandwidth benchmarks
cargo run --release -- --run-tests --bench --require-gpu

# Run the ignored hardware smoke unit test directly
cargo test -- --ignored
```

## Verification run (Windows, CUDA 13.3, RTX 5070)

All commands were executed inside `rattle/examples/ptx-host/` with `rustc 1.97.1`, `cargo 1.97.1`, `ptxas` 13.3 (`V13.3.33`), and an `NVIDIA GeForce RTX 5070` (`compute_cap 12.0`, driver `616.64`):

- `cargo fmt --check` — exit `0`
- `cargo clippy --all-targets -- -D warnings` — exit `0` (zero warnings)
- `cargo test` — `11 passed; 0 failed; 1 ignored` (`0.00s`)
- `cargo test -- --ignored` — `1 passed; 0 failed; 11 filtered out` (`0.57s`)
- `ptxas` offline validation (all 6 kernels: 0 bytes stack frame, 0 bytes spill stores, 0 bytes spill loads):
  - CUDA 13.3 `ptxas` no longer supports `--gpu-name sm_70` (minimum offline GPU target is `sm_75`).
  - `.target sm_70` (PTX 8.0) compiled with exit `0` under both `ptxas --gpu-name sm_75` and `ptxas --gpu-name sm_120`:
    - `vector_add`: 12 regs (`sm_75`), 12 regs (`sm_120`), 0 barriers
    - `vector_add_v4`: 18 regs (`sm_75`), 22 regs (`sm_120`), 0 barriers
    - `vector_scale`: 10 regs (`sm_75`), 10 regs (`sm_120`), 0 barriers
    - `vector_axpy`: 12 regs (`sm_75`), 12 regs (`sm_120`), 0 barriers
    - `reduce_sum_f32`: 11 regs (`sm_75`), 14 regs (`sm_120`), 1 barrier, 32 bytes smem
    - `matmul_tiled_f32`: 35 regs (`sm_75`), 36 regs (`sm_120`), 1 barrier, 2048 bytes smem
  - `.target sm_120` (PTX 9.0) compiled with exit `0` under `ptxas --gpu-name sm_120` with identical register, barrier, and shared-memory usage as above.
- `cargo run --release -- --run-tests --bench --require-gpu` (all GPU timings measured with `CudaEvent::elapsed_ms`):
  ```text
  GPU: NVIDIA GeForce RTX 5070 (sm_120)
  PASS target=sm_70 ptx=8.0 kernels=6 counts=bit-exact sentinel_tail=37 pinned_rt=0.779 ms reuse=100x axpy(n=10000) avg=22.1 us/launch
  BENCH target=sm_70 ptx=8.0 | add(16M,50x)=574.7 GB/s (0.350 ms) | add_v4(16M,50x)=567.2 GB/s (0.355 ms) | reduce(16M,50x)=590.8 GB/s (0.114 ms) | matmul(1024^3,20x)=2645.3 GFLOPS (2.65 TFLOPS, 0.812 ms) | pcie_h2d(64MiB,20x)=24.3 GB/s | pcie_d2h(64MiB,20x)=25.5 GB/s
  PASS target=sm_120 ptx=9.0 kernels=6 counts=bit-exact sentinel_tail=37 pinned_rt=0.017 ms reuse=100x axpy(n=10000) avg=17.4 us/launch
  BENCH target=sm_120 ptx=9.0 | add(16M,50x)=563.7 GB/s (0.357 ms) | add_v4(16M,50x)=545.3 GB/s (0.369 ms) | reduce(16M,50x)=536.1 GB/s (0.125 ms) | matmul(1024^3,20x)=2626.8 GFLOPS (2.63 TFLOPS, 0.818 ms) | pcie_h2d(64MiB,20x)=25.3 GB/s | pcie_d2h(64MiB,20x)=26.4 GB/s
  ```
  Hardware verification covers:
  - `vector_add`, `vector_scale`, `vector_axpy` (`counts = [0, 1, 3, 256, 300, 10_000]`): negative values, `-0.0`/`+0.0`, positive and negative subnormals (`0x0000_0001`, `0x8000_0001`), fractional `f32` values, exact bit-for-bit equality against Rust IEEE-754 operations (`+`, `*`, `f32::mul_add`), and a 37-element `0xDEAD_BEEF` sentinel tail untouched past `count`.
  - `vector_add_v4` on `CudaStream` (`counts = [0, 1, 2, 3, 4, 5, 7, 255, 256, 257, 300, 10_003]`): bit-exact match including non-multiples of 4 and untouched 37-element sentinel tail.
  - `reduce_sum_f32` on `CudaStream` (`counts = [0, 1, 3, 31, 32, 33, 256, 1_000, 10_000]`): bit-exact integer sums and fractional `f32` comparison (`n = 10_000`, `rel_tol = 1e-4`).
  - `matmul_tiled_f32` on `CudaStream` (`1x1x1`, `17x19x23`, `128x128x128`): bit-exact integer outputs with untouched 37-element sentinel tail, plus fractional `17x19x23` check (`rel_tol = 1e-4`).
  - `PinnedBuffer` async H2D → `vector_add_v4` → D2H round-trip (`n = 10_003`) on `CudaStream` timed with `CudaEvent`, bit-exact output, plus zero-length `DeviceBuffer`/`PinnedBuffer` checks and 100 reused-buffer `vector_axpy` launches with no reallocations inside the loop.
  - Benchmarks measure `16M * 3 * 4 = 192 MiB` traffic/launch for `vector_add` / `vector_add_v4`, `16M * 4 = 64 MiB` read/launch for `reduce_sum_f32` (`max_blocks = 1024`), `2 * 1024^3` FLOPs/launch for `matmul_tiled_f32` (`1024x1024x1024`), and `64 MiB`/transfer for `PinnedBuffer` async H2D/D2H PCIe DMA.

## What could not be verified

- **Linux (`libcuda.so.1`) compilation and runtime path** — only Windows (`nvcuda.dll`) was compiled and executed on this host.
- **Non-Blackwell GPU hardware** — `sm_70` PTX was JIT-loaded and verified on an RTX 5070 (`sm_120`), not on physical Volta/Turing/Ampere/Ada/Hopper GPUs.
- **Offline `ptxas --gpu-name sm_70` assembly** — CUDA 13.3 `ptxas` dropped `sm_70` as an offline target; `sm_70` PTX was checked offline with `--gpu-name sm_75` and `--gpu-name sm_120` instead, plus runtime JIT via `cuModuleLoadData`.
- **GPU CI execution** — hosted CI runners do not have NVIDIA GPUs, so CI can only run the pure unit tests and `--run-tests` skip path.
