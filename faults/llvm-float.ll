; LLVM makes no FPU instruction for m68k: this becomes a call of __addsf3 even for a 68040.
target datalayout = "E-m:e-p:32:16:32-i8:8:8-i16:16:16-i32:16:32-n8:16:32-a:0:16-S16"
target triple = "m68k-unknown-none"
define float @add(float %a, float %b) {
  %s = fadd float %a, %b
  ret float %s
}
