// Copyright 2026 Open Rattle contributors
// SPDX-License-Identifier: Apache-2.0

//! Pure, zero-dependency PTX emitter for elementwise, vectorized, reduction,
//! and tiled matrix-multiply `f32` kernels.
//!
//! All emitted kernels follow the CUDA Driver API `.param` ABI (64-bit device
//! pointers first to avoid internal padding), use explicit `cvta.to.global.u64`
//! state-space conversions, compute overflow-safe 64-bit byte offsets with
//! `mul.wide.u32` or `shl.b64`, and use explicit IEEE-754 round-to-nearest-even
//! (`rn`) ops.
//!
//! This module contains no `unsafe` code.

use std::ffi::{CString, NulError};
use std::fmt::{self, Write as _};

/// PTX ISA version directive (`.version major.minor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PtxVersion {
    pub major: u32,
    pub minor: u32,
}

impl fmt::Display for PtxVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// PTX 8.0, broadly supported across Volta through Blackwell via driver JIT.
pub const PTX_8_0: PtxVersion = PtxVersion { major: 8, minor: 0 };

/// PTX 9.0, supporting native Blackwell (`sm_120`) code generation.
pub const PTX_9_0: PtxVersion = PtxVersion { major: 9, minor: 0 };

/// PTX emission target combining PTX ISA version and virtual SM architecture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PtxTarget {
    pub version: PtxVersion,
    pub arch: &'static str,
}

/// Portable default target: PTX 8.0 / `sm_70` (Volta → Blackwell via driver JIT).
pub const TARGET_SM_70: PtxTarget = PtxTarget {
    version: PTX_8_0,
    arch: "sm_70",
};

/// Native Blackwell target: PTX 9.0 / `sm_120`.
pub const TARGET_SM_120: PtxTarget = PtxTarget {
    version: PTX_9_0,
    arch: "sm_120",
};

impl Default for PtxTarget {
    fn default() -> Self {
        TARGET_SM_70
    }
}

impl PtxTarget {
    /// Looks up a supported PTX target by architecture name.
    pub fn from_arch(arch: &str) -> Option<Self> {
        match arch {
            "sm_70" => Some(TARGET_SM_70),
            "sm_120" => Some(TARGET_SM_120),
            _ => None,
        }
    }
}

/// PTX `f32` kernels supported by this example.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KernelKind {
    VectorAdd,
    VectorAddV4,
    VectorScale,
    VectorAxpy,
    ReduceSumF32,
    MatmulTiledF32,
}

impl KernelKind {
    /// Canonical `.entry` symbol name used in PTX and `cuModuleGetFunction`.
    pub const fn name(self) -> &'static str {
        match self {
            Self::VectorAdd => "vector_add",
            Self::VectorAddV4 => "vector_add_v4",
            Self::VectorScale => "vector_scale",
            Self::VectorAxpy => "vector_axpy",
            Self::ReduceSumF32 => "reduce_sum_f32",
            Self::MatmulTiledF32 => "matmul_tiled_f32",
        }
    }

    /// Parses a kernel name from CLI text.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "vector_add" => Some(Self::VectorAdd),
            "vector_add_v4" => Some(Self::VectorAddV4),
            "vector_scale" => Some(Self::VectorScale),
            "vector_axpy" => Some(Self::VectorAxpy),
            "reduce_sum_f32" => Some(Self::ReduceSumF32),
            "matmul_tiled_f32" => Some(Self::MatmulTiledF32),
            _ => None,
        }
    }

    /// Emits PTX source text for this kernel targeting `target`.
    pub fn emit(self, target: PtxTarget) -> String {
        match self {
            Self::VectorAdd => emit_vector_add(target),
            Self::VectorAddV4 => emit_vector_add_v4(target),
            Self::VectorScale => emit_vector_scale(target),
            Self::VectorAxpy => emit_vector_axpy(target),
            Self::ReduceSumF32 => emit_reduce_sum_f32(target),
            Self::MatmulTiledF32 => emit_matmul_tiled_f32(target),
        }
    }
}

fn write_header(buf: &mut String, target: PtxTarget) {
    let _ = writeln!(buf, ".version {}", target.version);
    let _ = writeln!(buf, ".target {}", target.arch);
    let _ = writeln!(buf, ".address_size 64");
    buf.push('\n');
}

fn write_index_and_guard(buf: &mut String) {
    buf.push_str(
        "\tmov.u32 %r0, %ctaid.x;\n\
         \tmov.u32 %r1, %ntid.x;\n\
         \tmov.u32 %r2, %tid.x;\n\
         \tmad.lo.u32 %r3, %r0, %r1, %r2;\n\
         \tld.param.u32 %r4, [param_count];\n\
         \tsetp.ge.u32 %p0, %r3, %r4;\n\
         \t@%p0 bra done;\n\n\
         \tmul.wide.u32 %rd0, %r3, 4;\n\n",
    );
}

/// Emits PTX for `out[i] = a[i] + b[i]` (`f32`, IEEE-754 round-to-nearest-even).
///
/// Parameter ABI order: `(a: *const f32, b: *const f32, out: *mut f32, count: u32)`.
pub fn emit_vector_add(target: PtxTarget) -> String {
    let mut buf = String::with_capacity(896);
    write_header(&mut buf, target);
    buf.push_str(
        ".visible .entry vector_add(\n\
         \t.param .u64 param_a,\n\
         \t.param .u64 param_b,\n\
         \t.param .u64 param_out,\n\
         \t.param .u32 param_count\n\
         )\n\
         {\n\
         \t.reg .pred %p<1>;\n\
         \t.reg .u32 %r<5>;\n\
         \t.reg .f32 %f<3>;\n\
         \t.reg .u64 %rd<10>;\n\n",
    );
    write_index_and_guard(&mut buf);
    buf.push_str(
        "\tld.param.u64 %rd1, [param_a];\n\
         \tcvta.to.global.u64 %rd2, %rd1;\n\
         \tadd.u64 %rd3, %rd2, %rd0;\n\
         \tld.global.f32 %f0, [%rd3];\n\n\
         \tld.param.u64 %rd4, [param_b];\n\
         \tcvta.to.global.u64 %rd5, %rd4;\n\
         \tadd.u64 %rd6, %rd5, %rd0;\n\
         \tld.global.f32 %f1, [%rd6];\n\n\
         \tadd.rn.f32 %f2, %f0, %f1;\n\n\
         \tld.param.u64 %rd7, [param_out];\n\
         \tcvta.to.global.u64 %rd8, %rd7;\n\
         \tadd.u64 %rd9, %rd8, %rd0;\n\
         \tst.global.f32 [%rd9], %f2;\n\n\
         done:\n\
         \tret;\n\
         }\n",
    );
    buf
}

/// Emits PTX for `out[i] = alpha * a[i]` (`f32`, IEEE-754 round-to-nearest-even).
///
/// Parameter ABI order: `(a: *const f32, out: *mut f32, alpha: f32, count: u32)`.
pub fn emit_vector_scale(target: PtxTarget) -> String {
    let mut buf = String::with_capacity(832);
    write_header(&mut buf, target);
    buf.push_str(
        ".visible .entry vector_scale(\n\
         \t.param .u64 param_a,\n\
         \t.param .u64 param_out,\n\
         \t.param .f32 param_alpha,\n\
         \t.param .u32 param_count\n\
         )\n\
         {\n\
         \t.reg .pred %p<1>;\n\
         \t.reg .u32 %r<5>;\n\
         \t.reg .f32 %f<3>;\n\
         \t.reg .u64 %rd<7>;\n\n",
    );
    write_index_and_guard(&mut buf);
    buf.push_str(
        "\tld.param.u64 %rd1, [param_a];\n\
         \tcvta.to.global.u64 %rd2, %rd1;\n\
         \tadd.u64 %rd3, %rd2, %rd0;\n\
         \tld.global.f32 %f0, [%rd3];\n\n\
         \tld.param.f32 %f1, [param_alpha];\n\
         \tmul.rn.f32 %f2, %f1, %f0;\n\n\
         \tld.param.u64 %rd4, [param_out];\n\
         \tcvta.to.global.u64 %rd5, %rd4;\n\
         \tadd.u64 %rd6, %rd5, %rd0;\n\
         \tst.global.f32 [%rd6], %f2;\n\n\
         done:\n\
         \tret;\n\
         }\n",
    );
    buf
}

/// Emits PTX for `out[i] = fma(alpha, a[i], b[i])` (`f32`, single-rounding IEEE-754).
///
/// Uses `fma.rn.f32`, matching Rust's `f32::mul_add(alpha, a[i], b[i])` bit-for-bit
/// for normal, signed-zero, and subnormal inputs (no `ftz`).
///
/// Parameter ABI order:
/// `(a: *const f32, b: *const f32, out: *mut f32, alpha: f32, count: u32)`.
pub fn emit_vector_axpy(target: PtxTarget) -> String {
    let mut buf = String::with_capacity(960);
    write_header(&mut buf, target);
    buf.push_str(
        ".visible .entry vector_axpy(\n\
         \t.param .u64 param_a,\n\
         \t.param .u64 param_b,\n\
         \t.param .u64 param_out,\n\
         \t.param .f32 param_alpha,\n\
         \t.param .u32 param_count\n\
         )\n\
         {\n\
         \t.reg .pred %p<1>;\n\
         \t.reg .u32 %r<5>;\n\
         \t.reg .f32 %f<4>;\n\
         \t.reg .u64 %rd<10>;\n\n",
    );
    write_index_and_guard(&mut buf);
    buf.push_str(
        "\tld.param.u64 %rd1, [param_a];\n\
         \tcvta.to.global.u64 %rd2, %rd1;\n\
         \tadd.u64 %rd3, %rd2, %rd0;\n\
         \tld.global.f32 %f0, [%rd3];\n\n\
         \tld.param.u64 %rd4, [param_b];\n\
         \tcvta.to.global.u64 %rd5, %rd4;\n\
         \tadd.u64 %rd6, %rd5, %rd0;\n\
         \tld.global.f32 %f1, [%rd6];\n\n\
         \tld.param.f32 %f2, [param_alpha];\n\
         \tfma.rn.f32 %f3, %f2, %f0, %f1;\n\n\
         \tld.param.u64 %rd7, [param_out];\n\
         \tcvta.to.global.u64 %rd8, %rd7;\n\
         \tadd.u64 %rd9, %rd8, %rd0;\n\
         \tst.global.f32 [%rd9], %f3;\n\n\
         done:\n\
         \tret;\n\
         }\n",
    );
    buf
}

/// Emits vectorized 128-bit PTX for `out[i] = a[i] + b[i]` (`f32`, IEEE-754 `rn`).
///
/// Uses `ld.global.v4.f32` and `st.global.v4.f32` for the bulk `count / 4`
/// 4-element vectors and scalar `ld.global.f32` / `st.global.f32` for the
/// remaining `0..3` tail elements. Requires 16-byte aligned base pointers.
///
/// Parameter ABI order: `(a: *const f32, b: *const f32, out: *mut f32, count: u32)`.
pub fn emit_vector_add_v4(target: PtxTarget) -> String {
    let mut buf = String::with_capacity(1664);
    write_header(&mut buf, target);
    buf.push_str(
        ".visible .entry vector_add_v4(\n\
         \t.param .u64 param_a,\n\
         \t.param .u64 param_b,\n\
         \t.param .u64 param_out,\n\
         \t.param .u32 param_count\n\
         )\n\
         {\n\
         \t.reg .pred %p<2>;\n\
         \t.reg .u32 %r<8>;\n\
         \t.reg .f32 %f<12>;\n\
         \t.reg .u64 %rd<10>;\n\n\
         \tmov.u32 %r0, %ctaid.x;\n\
         \tmov.u32 %r1, %ntid.x;\n\
         \tmov.u32 %r2, %tid.x;\n\
         \tmad.lo.u32 %r3, %r0, %r1, %r2;\n\
         \tld.param.u32 %r4, [param_count];\n\
         \tshr.u32 %r5, %r4, 2;\n\
         \tand.b32 %r7, %r4, 3;\n\
         \tadd.u32 %r6, %r5, %r7;\n\
         \tsetp.ge.u32 %p0, %r3, %r6;\n\
         \t@%p0 bra done;\n\n\
         \tld.param.u64 %rd1, [param_a];\n\
         \tcvta.to.global.u64 %rd2, %rd1;\n\
         \tld.param.u64 %rd4, [param_b];\n\
         \tcvta.to.global.u64 %rd5, %rd4;\n\
         \tld.param.u64 %rd7, [param_out];\n\
         \tcvta.to.global.u64 %rd8, %rd7;\n\n\
         \tsetp.ge.u32 %p1, %r3, %r5;\n\
         \t@%p1 bra tail;\n\n\
         \tmul.wide.u32 %rd0, %r3, 16;\n\
         \tadd.u64 %rd3, %rd2, %rd0;\n\
         \tld.global.v4.f32 {%f0, %f1, %f2, %f3}, [%rd3];\n\n\
         \tadd.u64 %rd6, %rd5, %rd0;\n\
         \tld.global.v4.f32 {%f4, %f5, %f6, %f7}, [%rd6];\n\n\
         \tadd.rn.f32 %f8, %f0, %f4;\n\
         \tadd.rn.f32 %f9, %f1, %f5;\n\
         \tadd.rn.f32 %f10, %f2, %f6;\n\
         \tadd.rn.f32 %f11, %f3, %f7;\n\n\
         \tadd.u64 %rd9, %rd8, %rd0;\n\
         \tst.global.v4.f32 [%rd9], {%f8, %f9, %f10, %f11};\n\
         \tbra done;\n\n\
         tail:\n\
         \tsub.u32 %r6, %r3, %r5;\n\
         \tshl.b32 %r5, %r5, 2;\n\
         \tadd.u32 %r6, %r5, %r6;\n\
         \tmul.wide.u32 %rd0, %r6, 4;\n\n\
         \tadd.u64 %rd3, %rd2, %rd0;\n\
         \tld.global.f32 %f0, [%rd3];\n\
         \tadd.u64 %rd6, %rd5, %rd0;\n\
         \tld.global.f32 %f1, [%rd6];\n\
         \tadd.rn.f32 %f2, %f0, %f1;\n\
         \tadd.u64 %rd9, %rd8, %rd0;\n\
         \tst.global.f32 [%rd9], %f2;\n\n\
         done:\n\
         \tret;\n\
         }\n",
    );
    buf
}

/// Emits PTX for a grid-stride block reduction writing one partial sum per block.
///
/// Requires a fixed block size of 256 threads (8 warps). All 32 lanes of every
/// warp reach every `shfl.sync.bfly.b32` with membermask `0xffffffff`, and all
/// 256 threads reach `bar.sync 0`. Out-of-bounds lanes contribute `0.0f32`.
///
/// Parameter ABI order:
/// `(input: *const f32, partial_out: *mut f32, count: u32)`.
pub fn emit_reduce_sum_f32(target: PtxTarget) -> String {
    let mut buf = String::with_capacity(2560);
    write_header(&mut buf, target);
    buf.push_str(
        ".visible .entry reduce_sum_f32(\n\
         \t.param .u64 param_input,\n\
         \t.param .u64 param_partial_out,\n\
         \t.param .u32 param_count\n\
         )\n\
         {\n\
         \t.shared .align 4 .b8 smem[32];\n\
         \t.reg .pred %p<5>;\n\
         \t.reg .u32 %r<12>;\n\
         \t.reg .f32 %f<2>;\n\
         \t.reg .u64 %rd<10>;\n\n\
         \tmov.u32 %r0, %tid.x;\n\
         \tmov.u32 %r1, %ctaid.x;\n\
         \tmov.u32 %r2, %ntid.x;\n\
         \tmov.u32 %r3, %nctaid.x;\n\
         \tld.param.u32 %r4, [param_count];\n\
         \tcvt.u64.u32 %rd4, %r4;\n\
         \tcvt.u64.u32 %rd5, %r0;\n\
         \tmad.wide.u32 %rd0, %r1, %r2, %rd5;\n\
         \tmul.wide.u32 %rd1, %r3, %r2;\n\n\
         \tld.param.u64 %rd7, [param_input];\n\
         \tcvta.to.global.u64 %rd2, %rd7;\n\
         \tmov.f32 %f0, 0f00000000;\n\n\
         loop:\n\
         \tsetp.ge.u64 %p0, %rd0, %rd4;\n\
         \t@%p0 bra reduce_warp;\n\
         \tshl.b64 %rd3, %rd0, 2;\n\
         \tadd.u64 %rd6, %rd2, %rd3;\n\
         \tld.global.f32 %f1, [%rd6];\n\
         \tadd.rn.f32 %f0, %f0, %f1;\n\
         \tadd.u64 %rd0, %rd0, %rd1;\n\
         \tbra loop;\n\n\
         reduce_warp:\n",
    );
    for offset in [16u32, 8, 4, 2, 1] {
        let _ = write!(
            buf,
            "\tmov.b32 %r6, %f0;\n\
             \tshfl.sync.bfly.b32 %r7, %r6, {offset}, 0x1f, 0xffffffff;\n\
             \tmov.b32 %f1, %r7;\n\
             \tadd.rn.f32 %f0, %f0, %f1;\n"
        );
    }
    buf.push_str(
        "\n\tand.b32 %r8, %r0, 31;\n\
         \tshr.u32 %r9, %r0, 5;\n\
         \tsetp.ne.u32 %p1, %r8, 0;\n\
         \t@%p1 bra after_smem_store;\n\
         \tshl.b32 %r10, %r9, 2;\n\
         \tmov.u32 %r11, smem;\n\
         \tadd.u32 %r11, %r11, %r10;\n\
         \tst.shared.f32 [%r11], %f0;\n\
         after_smem_store:\n\
         \tbar.sync 0;\n\n\
         \tsetp.ge.u32 %p2, %r9, 1;\n\
         \t@%p2 bra done;\n\n\
         \tmov.f32 %f0, 0f00000000;\n\
         \tsetp.ge.u32 %p3, %r8, 8;\n\
         \t@%p3 bra reduce_final;\n\
         \tshl.b32 %r10, %r8, 2;\n\
         \tmov.u32 %r11, smem;\n\
         \tadd.u32 %r11, %r11, %r10;\n\
         \tld.shared.f32 %f0, [%r11];\n\n\
         reduce_final:\n",
    );
    for offset in [4u32, 2, 1] {
        let _ = write!(
            buf,
            "\tmov.b32 %r6, %f0;\n\
             \tshfl.sync.bfly.b32 %r7, %r6, {offset}, 0x1f, 0xffffffff;\n\
             \tmov.b32 %f1, %r7;\n\
             \tadd.rn.f32 %f0, %f0, %f1;\n"
        );
    }
    buf.push_str(
        "\n\tsetp.ne.u32 %p4, %r8, 0;\n\
         \t@%p4 bra done;\n\
         \tld.param.u64 %rd8, [param_partial_out];\n\
         \tcvta.to.global.u64 %rd9, %rd8;\n\
         \tmul.wide.u32 %rd3, %r1, 4;\n\
         \tadd.u64 %rd9, %rd9, %rd3;\n\
         \tst.global.f32 [%rd9], %f0;\n\n\
         done:\n\
         \tret;\n\
         }\n",
    );
    buf
}

/// Emits PTX for a 16x16 shared-memory tiled `f32` matrix multiply
/// `C (m x n) = A (m x k) * B (k x n)`.
///
/// Requires block size `(16, 16, 1)` (256 threads). Out-of-bounds tile loads
/// zero-fill shared memory so every thread executes both `bar.sync 0` barriers
/// uniformly for arbitrary matrix dimensions `(m, n, k)`.
///
/// Parameter ABI order:
/// `(a: *const f32, b: *const f32, c: *mut f32, m: u32, n: u32, k: u32)`.
pub fn emit_matmul_tiled_f32(target: PtxTarget) -> String {
    let mut buf = String::with_capacity(4096);
    write_header(&mut buf, target);
    buf.push_str(
        ".visible .entry matmul_tiled_f32(\n\
         \t.param .u64 param_a,\n\
         \t.param .u64 param_b,\n\
         \t.param .u64 param_c,\n\
         \t.param .u32 param_m,\n\
         \t.param .u32 param_n,\n\
         \t.param .u32 param_k\n\
         )\n\
         {\n\
         \t.shared .align 4 .b8 smem_a[1024];\n\
         \t.shared .align 4 .b8 smem_b[1024];\n\
         \t.reg .pred %p<4>;\n\
         \t.reg .u32 %r<19>;\n\
         \t.reg .f32 %f<3>;\n\
         \t.reg .u64 %rd<10>;\n\n\
         \tmov.u32 %r0, %tid.x;\n\
         \tmov.u32 %r1, %tid.y;\n\
         \tmov.u32 %r2, %ctaid.x;\n\
         \tmov.u32 %r3, %ctaid.y;\n\
         \tshl.b32 %r4, %r3, 4;\n\
         \tadd.u32 %r4, %r4, %r1;\n\
         \tshl.b32 %r5, %r2, 4;\n\
         \tadd.u32 %r5, %r5, %r0;\n\
         \tld.param.u32 %r6, [param_m];\n\
         \tld.param.u32 %r7, [param_n];\n\
         \tld.param.u32 %r8, [param_k];\n\n\
         \tshr.u32 %r9, %r8, 4;\n\
         \tand.b32 %r10, %r8, 15;\n\
         \tsetp.ne.u32 %p0, %r10, 0;\n\
         \tselp.u32 %r10, 1, 0, %p0;\n\
         \tadd.u32 %r9, %r9, %r10;\n\n\
         \tshl.b32 %r11, %r1, 4;\n\
         \tadd.u32 %r11, %r11, %r0;\n\
         \tshl.b32 %r11, %r11, 2;\n\
         \tshl.b32 %r12, %r1, 6;\n\
         \tmov.u32 %r13, smem_a;\n\
         \tadd.u32 %r12, %r13, %r12;\n\
         \tshl.b32 %r13, %r0, 2;\n\
         \tmov.u32 %r14, smem_b;\n\
         \tadd.u32 %r13, %r14, %r13;\n\n\
         \tld.param.u64 %rd0, [param_a];\n\
         \tcvta.to.global.u64 %rd1, %rd0;\n\
         \tld.param.u64 %rd0, [param_b];\n\
         \tcvta.to.global.u64 %rd2, %rd0;\n\
         \tld.param.u64 %rd0, [param_c];\n\
         \tcvta.to.global.u64 %rd3, %rd0;\n\n\
         \tmov.f32 %f0, 0f00000000;\n\
         \tmov.u32 %r14, 0;\n\n\
         tile_loop:\n\
         \tsetp.ge.u32 %p0, %r14, %r9;\n\
         \t@%p0 bra store;\n\n\
         \tshl.b32 %r15, %r14, 4;\n\n\
         \tadd.u32 %r16, %r15, %r0;\n\
         \tsetp.lt.u32 %p1, %r4, %r6;\n\
         \tsetp.lt.and.u32 %p1, %r16, %r8, %p1;\n\
         \tmov.f32 %f1, 0f00000000;\n\
         \t@!%p1 bra store_a;\n\
         \tmul.wide.u32 %rd4, %r4, %r8;\n\
         \tcvt.u64.u32 %rd5, %r16;\n\
         \tadd.u64 %rd4, %rd4, %rd5;\n\
         \tshl.b64 %rd4, %rd4, 2;\n\
         \tadd.u64 %rd6, %rd1, %rd4;\n\
         \tld.global.f32 %f1, [%rd6];\n\
         store_a:\n\
         \tmov.u32 %r18, smem_a;\n\
         \tadd.u32 %r18, %r18, %r11;\n\
         \tst.shared.f32 [%r18], %f1;\n\n\
         \tadd.u32 %r17, %r15, %r1;\n\
         \tsetp.lt.u32 %p2, %r17, %r8;\n\
         \tsetp.lt.and.u32 %p2, %r5, %r7, %p2;\n\
         \tmov.f32 %f2, 0f00000000;\n\
         \t@!%p2 bra store_b;\n\
         \tmul.wide.u32 %rd4, %r17, %r7;\n\
         \tcvt.u64.u32 %rd5, %r5;\n\
         \tadd.u64 %rd4, %rd4, %rd5;\n\
         \tshl.b64 %rd4, %rd4, 2;\n\
         \tadd.u64 %rd6, %rd2, %rd4;\n\
         \tld.global.f32 %f2, [%rd6];\n\
         store_b:\n\
         \tmov.u32 %r18, smem_b;\n\
         \tadd.u32 %r18, %r18, %r11;\n\
         \tst.shared.f32 [%r18], %f2;\n\n\
         \tbar.sync 0;\n\n",
    );
    for j in 0..16u32 {
        let a_off = j * 4;
        let b_off = j * 64;
        if j == 0 {
            buf.push_str(
                "\tld.shared.f32 %f1, [%r12];\n\
                 \tld.shared.f32 %f2, [%r13];\n\
                 \tfma.rn.f32 %f0, %f1, %f2, %f0;\n",
            );
        } else {
            let _ = write!(
                buf,
                "\tld.shared.f32 %f1, [%r12+{a_off}];\n\
                 \tld.shared.f32 %f2, [%r13+{b_off}];\n\
                 \tfma.rn.f32 %f0, %f1, %f2, %f0;\n"
            );
        }
    }
    buf.push_str(
        "\n\tbar.sync 0;\n\
         \tadd.u32 %r14, %r14, 1;\n\
         \tbra tile_loop;\n\n\
         store:\n\
         \tsetp.lt.u32 %p3, %r4, %r6;\n\
         \tsetp.lt.and.u32 %p3, %r5, %r7, %p3;\n\
         \t@!%p3 bra done;\n\
         \tmul.wide.u32 %rd4, %r4, %r7;\n\
         \tcvt.u64.u32 %rd5, %r5;\n\
         \tadd.u64 %rd4, %rd4, %rd5;\n\
         \tshl.b64 %rd4, %rd4, 2;\n\
         \tadd.u64 %rd6, %rd3, %rd4;\n\
         \tst.global.f32 [%rd6], %f0;\n\n\
         done:\n\
         \tret;\n\
         }\n",
    );
    buf
}

/// Converts PTX source text into a null-terminated `CString` for `cuModuleLoadData`.
pub fn to_c_string(ptx: &str) -> Result<CString, NulError> {
    CString::new(ptx)
}
