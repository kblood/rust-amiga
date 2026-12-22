; LLVM issue 236799: a[i] on the stack. The code made for it reads a[0], whatever %i is.
target datalayout = "E-m:e-p:32:16:32-i8:8:8-i16:16:16-i32:16:32-n8:16:32-a:0:16-S16"
target triple = "m68k-unknown-none"
declare void @fill(ptr)
define i32 @pick(i32 %i) {
  %a = alloca [4 x i32], align 4
  call void @fill(ptr %a)
  %p = getelementptr [4 x i32], ptr %a, i32 0, i32 %i
  %v = load i32, ptr %p
  ret i32 %v
}
