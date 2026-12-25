-- Copyright 2026 Open Rattle contributors
-- SPDX-License-Identifier: Apache-2.0
module

public import PTXModel.Emitted
meta import PTXModel.Emitted

@[expose] public section

namespace PTXModel.Emitted.VectorAdd

/-- The body of `vector_add` in `emitted/vector_add.ptx`. -/
def code : List Instr :=
  [ .ldParam64 0 0, .mov64 13 0, .ldParam64 1 1, .mov64 14 1, .ldParam64 2 2, .mov64 15 2, .ldParam32 0 3,
    .movSpecial 1 .ctaid, .movSpecial 2 .ntid, .mulLo32 3 1 2, .movSpecial 4 .tid, .add32 5 3 4, .setpLt32 0 5 0,
    .braUnless 0 28, .cvtU64U32 3 5, .mov64 4 13, .mulLo64Imm 5 3 4, .add64 6 4 5, .ldF32 0 6, .mov64 7 14,
    .mulLo64Imm 8 3 4, .add64 9 7 8, .ldF32 1 9, .addF32 2 0 1, .mov64 10 15, .mulLo64Imm 11 3 4, .add64 12 10 11,
    .stF32 12 2, .ret ]

-- The theorems below are about the file: the build fails if `code` is not what it says.
#guard read (include_str "../emitted/vector_add.ptx") "vector_add" = some code
#guard valuesSize (include_str "../emitted/vector_add.ptx") "vector_add" = some 0
#guard parameterTypes (include_str "../emitted/vector_add.ptx") "vector_add" = ["u64", "u64", "u64", "u32"]
