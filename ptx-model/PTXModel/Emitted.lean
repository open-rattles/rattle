-- Copyright 2026 Open Rattle contributors
-- SPDX-License-Identifier: Apache-2.0
module

public import Init.Data.Float.Float32

/-!
The instructions that `emit_ptx` writes for an elementwise kernel, what each does to one thread, and a reader of the
text, so that a theorem can be about the file that was written.

What a thread does is an `Act`, which doesn't depend on global memory: a load says which address it wants and what the
thread becomes with the value. `Launch.lean` runs many threads against one memory.

The two kernels keep nothing in memory of their own, so every address is one in global memory.
-/

@[expose] public section

namespace PTXModel.Emitted

/-- The registers that say where a thread is in its launch. -/
inductive Special
  | ctaid | ntid | tid
deriving DecidableEq

/-- A register is written by its number in its class: `%rd4` is 4 of `.reg .u64 %rd`. -/
inductive Instr
  | ldParam64 (d param : Nat)
  | ldParam32 (d param : Nat)
  | ldParamF32 (d param : Nat)
  | mulF32 (d a b : Nat)
  | bra (target : Nat)
  | mov64 (d s : Nat)
  | add64 (d a b : Nat)
  | mulLo64Imm (d a : Nat) (imm : Nat)
  | cvtU64U32 (d s : Nat)
  | movSpecial (d : Nat) (s : Special)
  | mulLo32 (d a b : Nat)
  | add32 (d a b : Nat)
  | setpLt32 (p a b : Nat)
  | braUnless (p target : Nat)
  | ldF32 (d addr : Nat)
  | addF32 (d a b : Nat)
  | stF32 (addr src : Nat)
  | ret
deriving DecidableEq

/-- What a launch gives one thread. -/
structure Env where
  param64 : Nat → BitVec 64
  param32 : Nat → BitVec 32
  ctaid : BitVec 32
  ntid : BitVec 32
  tid : BitVec 32
  paramF32 : Nat → Float32 := fun _ => 0

def Env.special (env : Env) : Special → BitVec 32
  | .ctaid => env.ctaid
  | .ntid => env.ntid
  | .tid => env.tid

/-- One thread: its program counter and its registers. -/
structure Thread where
  pc : Nat
  done : Bool
  p : Nat → Bool
  r : Nat → BitVec 32
  rd : Nat → BitVec 64
  f : Nat → Float32

def Thread.start : Thread :=
  { pc := 0, done := false, p := fun _ => false, r := fun _ => 0, rd := fun _ => 0, f := fun _ => 0 }

def set {α : Type} (file : Nat → α) (d : Nat) (v : α) : Nat → α :=
  fun x => if x = d then v else file x

/-- What the next instruction of a thread does. -/
inductive Act
  | next (t : Thread)
  | load (addr : BitVec 64) (k : Float32 → Thread)
  | store (addr : BitVec 64) (v : Float32) (t : Thread)

/-- One instruction of a thread. -/
def exec (env : Env) (t : Thread) : Instr → Option Act
  | .ldParam64 d k => some (.next { t with pc := t.pc + 1, rd := set t.rd d (env.param64 k) })
  | .ldParam32 d k => some (.next { t with pc := t.pc + 1, r := set t.r d (env.param32 k) })
  | .mov64 d s => some (.next { t with pc := t.pc + 1, rd := set t.rd d (t.rd s) })
  | .add64 d a b => some (.next { t with pc := t.pc + 1, rd := set t.rd d (t.rd a + t.rd b) })
  | .mulLo64Imm d a imm => some (.next { t with pc := t.pc + 1, rd := set t.rd d (t.rd a * BitVec.ofNat 64 imm) })
  | .cvtU64U32 d s => some (.next { t with pc := t.pc + 1, rd := set t.rd d ((t.r s).setWidth 64) })
  | .movSpecial d s => some (.next { t with pc := t.pc + 1, r := set t.r d (env.special s) })
  | .mulLo32 d a b => some (.next { t with pc := t.pc + 1, r := set t.r d (t.r a * t.r b) })
  | .add32 d a b => some (.next { t with pc := t.pc + 1, r := set t.r d (t.r a + t.r b) })
  | .setpLt32 p a b => some (.next { t with pc := t.pc + 1, p := set t.p p ((t.r a).ult (t.r b)) })
  | .braUnless p target => some (.next { t with pc := if t.p p then t.pc + 1 else target })
  | .ldF32 d addr => some (.load (t.rd addr) fun v => { t with pc := t.pc + 1, f := set t.f d v })
  | .addF32 d a b => some (.next { t with pc := t.pc + 1, f := set t.f d (t.f a + t.f b) })
  | .stF32 addr src => some (.store (t.rd addr) (t.f src) { t with pc := t.pc + 1 })
  | .ret => some (.next { t with pc := t.pc + 1, done := true })
  | .ldParamF32 d k => some (.next { t with pc := t.pc + 1, f := set t.f d (env.paramF32 k) })
  | .mulF32 d a b => some (.next { t with pc := t.pc + 1, f := set t.f d (t.f a * t.f b) })
  | .bra target => some (.next { t with pc := target })

/-! ## Reading the text

This reads what `emit_ptx` writes for the instructions above and refuses the rest. -/

/-- The words of an instruction, without commas, brackets or the semicolon. -/
def words (line : String) : List String :=
  (line.toList.map fun c => if c == ',' || c == '[' || c == ']' || c == ';' then ' ' else c)
    |> String.ofList |>.splitOn " " |>.filter (· != "")

def register (cls word : String) : Option Nat :=
  if word.startsWith cls then (word.drop cls.length).toNat? else none

/-- The number at the end of a parameter's name, such as `vector_add_param_2`. -/
def parameter (word : String) : Option Nat :=
  match word.splitOn "_param_" with
  | [_, n] => n.toNat?
  | _ => none

def special : String → Option Special
  | "%ctaid.x" => some .ctaid
  | "%ntid.x" => some .ntid
  | "%tid.x" => some .tid
  | _ => none

def instruction (labels : List (String × Nat)) : List String → Option Instr
  | ["ld.param.u64", d, p] => do some (.ldParam64 (← register "%rd" d) (← parameter p))
  | ["ld.param.u32", d, p] => do some (.ldParam32 (← register "%r" d) (← parameter p))
  | ["mov.b64", d, s] => do some (.mov64 (← register "%rd" d) (← register "%rd" s))
  | ["add.u64", d, a, b] => do some (.add64 (← register "%rd" d) (← register "%rd" a) (← register "%rd" b))
  | ["mul.lo.u64", d, a, imm] => do some (.mulLo64Imm (← register "%rd" d) (← register "%rd" a) (← imm.toNat?))
  | ["cvt.u64.u32", d, s] => do some (.cvtU64U32 (← register "%rd" d) (← register "%r" s))
  | ["mov.u32", d, s] => do some (.movSpecial (← register "%r" d) (← special s))
  | ["mul.lo.u32", d, a, b] => do some (.mulLo32 (← register "%r" d) (← register "%r" a) (← register "%r" b))
  | ["add.u32", d, a, b] => do some (.add32 (← register "%r" d) (← register "%r" a) (← register "%r" b))
  | ["setp.lt.u32", p, a, b] => do some (.setpLt32 (← register "%p" p) (← register "%r" a) (← register "%r" b))
  | [guard, "bra", l] =>
    if guard.startsWith "@!" then do some (.braUnless (← register "%p" (guard.drop 2).toString) (← labels.lookup l))
    else none
  | ["bra", l] => do some (.bra (← labels.lookup l))
  | ["ld.param.f32", d, p] => do some (.ldParamF32 (← register "%f" d) (← parameter p))
  | ["mul.rn.f32", d, a, b] => do some (.mulF32 (← register "%f" d) (← register "%f" a) (← register "%f" b))
  | ["ld.f32", d, a] => do some (.ldF32 (← register "%f" d) (← register "%rd" a))
  | ["add.rn.f32", d, a, b] => do some (.addF32 (← register "%f" d) (← register "%f" a) (← register "%f" b))
  | ["st.f32", a, s] => do some (.stF32 (← register "%rd" a) (← register "%f" s))
  | ["ret"] => some .ret
  | _ => none

/-- The lines of a kernel's body after its declarations: each is a label or an instruction. -/
def bodyLines (text entry : String) : List String :=
  let lines := (text.splitOn "\n").map fun l => l.trimAscii.toString
  let fromEntry := lines.dropWhile (· != s!".visible .entry {entry}(")
  let body := (fromEntry.dropWhile (· != "{")).drop 1 |>.takeWhile (· != "}")
  body.filter fun l => l != "" && !l.startsWith "."

/-- Each label with the number of the instruction after it. -/
def labelsOf : List String → Nat → List (String × Nat)
  | [], _ => []
  | l :: rest, n =>
    if l.endsWith ":" then ((l.dropEnd 1).toString, n) :: labelsOf rest n else labelsOf rest (n + 1)

/-- The types of a kernel's parameters, as it declares them: `u64` for `.param .u64 vector_add_param_0,`. -/
def parameterTypes (text entry : String) : List String :=
  let lines := (text.splitOn "\n").map fun l => l.trimAscii.toString
  let declared := (lines.dropWhile (· != s!".visible .entry {entry}(")).drop 1 |>.takeWhile (· != ")")
  declared.map fun l => ((l.splitOn " ").getD 1 "").drop 1 |>.toString

/-- The bytes of the thread's own memory, as a kernel declares it: `.local .align 8 .b8 values[24];`, or 0 when it
declares none. `none` for any other declaration of such memory. -/
def valuesSize (text entry : String) : Option Nat :=
  let lines := (text.splitOn "\n").map fun l => l.trimAscii.toString
  let body := (lines.dropWhile (· != s!".visible .entry {entry}(")).dropWhile (· != "{") |>.takeWhile (· != "}")
  match body.filter (·.startsWith ".local") with
  | [] => some 0
  | [line] =>
    match line.splitOn " .b8 values[" with
    | [_, size] => (size.dropEnd 2).toString.toNat?
    | _ => none
  | _ => none

def read (text entry : String) : Option (List Instr) :=
  let lines := bodyLines text entry
  (lines.filter fun l => !l.endsWith ":").mapM fun l => instruction (labelsOf lines 0) (words l)

end PTXModel.Emitted
