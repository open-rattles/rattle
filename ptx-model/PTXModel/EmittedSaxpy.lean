-- Copyright 2026 Open Rattle contributors
-- SPDX-License-Identifier: Apache-2.0
module

public import PTXModel.Emitted
meta import PTXModel.Emitted

@[expose] public section

namespace PTXModel.Emitted.Saxpy

/-- The body of `saxpy` in `emitted/saxpy.ptx`. -/
def code : List Instr :=
  [ .ldParamF32 0 0, .ldParam64 0 1, .mov64 14 0, .ldParam64 1 2, .mov64 15 1, .ldParam32 0 3,
    .movSpecial 1 .ctaid, .movSpecial 2 .ntid, .mulLo32 3 1 2, .movSpecial 4 .tid, .add32 5 3 4, .setpLt32 0 5 0,
    .braUnless 0 14, .bra 15, .bra 38, .cvtU64U32 2 5, .mov64 3 14, .mulLo64Imm 4 2 4, .add64 5 3 4, .ldF32 1 5,
    .setpLt32 1 5 0, .braUnless 1 23, .bra 24, .bra 38, .cvtU64U32 6 5, .mov64 7 15, .mulLo64Imm 8 6 4,
    .add64 9 7 8, .ldF32 2 9, .mulF32 3 0 1, .addF32 4 3 2, .setpLt32 2 5 0, .braUnless 2 38, .cvtU64U32 10 5,
    .mov64 11 15, .mulLo64Imm 12 10 4, .add64 13 11 12, .stF32 13 4, .ret ]

-- The theorems below are about the file: the build fails if `code` is not what it says.
#guard read (include_str "../emitted/saxpy.ptx") "saxpy" = some code
#guard valuesSize (include_str "../emitted/saxpy.ptx") "saxpy" = some 0
#guard parameterTypes (include_str "../emitted/saxpy.ptx") "saxpy" = ["f32", "u64", "u64", "u32"]

end PTXModel.Emitted.Saxpy
