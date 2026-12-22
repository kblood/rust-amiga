; LLVM issue 253834: 32-bit division. A register that is still needed is overwritten.
target datalayout = "E-m:e-p:32:16:32-i8:8:8-i16:16:16-i32:16:32-n8:16:32-a:0:16-S16"
target triple = "m68k-unknown-none"
define i32 @two(i32 %a, i32 %b, i32 %c) { 
  %q = udiv i32 %a, %b
  %r = udiv i32 %c, %b
  %s = sdiv i32 %c, %a
  %x = shl i32 %q, 8
  %y = xor i32 %x, %r
  %z = shl i32 %s, 16
  %w = xor i32 %y, %z
  ret i32 %w
}
