#!/bin/sh
# Shows each fault again: sh check.sh OUTPUT_FOLDER
# Needs AMIGA_LLVM_BIN (folder of the nightly's llvm-tools), AMIGA_GCC, AMIGA_LD (amiga-ld) and VAMOS.
set -e
here=$(cd "$(dirname "$0")" && pwd); out=${1:?folder for the output}; mkdir -p "$out"; cd "$out"
LLC=$AMIGA_LLVM_BIN/llc
cc="$AMIGA_GCC -O2 -ffreestanding -w"
run() { "$AMIGA_LD" -o "$1" "$1".o $2 >/dev/null; code=0; "$VAMOS" -C 68040 -H disable -- "./$1" >/dev/null 2>&1 || code=$?
    [ $code = 0 ] && echo "$1: right" || echo "$1: WRONG (return code $code)"; }
for n in llvm-stack-index llvm-division; do
    for cpu in M68020 M68040; do
        "$LLC" -O2 -mtriple=m68k-unknown-none -mcpu=$cpu -filetype=obj -o $n-code.o "$here/$n.ll"
        $cc -m68020 -c -o $n.o "$here/$n.c"
        echo "$cpu $(run $n $n-code.o)"
    done
    "$AMIGA_LLVM_BIN/llvm-as" -o $n.bc "$here/$n.ll"
    echo "through amiga-ld: $(run $n "$n.bc --keep=pick --keep=two")"
done
"$LLC" -O2 -mtriple=m68k-unknown-none -mcpu=M68040 -o llvm-float.s "$here/llvm-float.ll"
grep -q addsf3 llvm-float.s && echo "llvm-float: calls __addsf3, no FPU instruction" || echo "llvm-float: uses the FPU"
for flag in "" -fno-auto-inc-dec; do
    $cc -m68020 $flag -S -o gcc-auto-inc.s "$here/gcc-auto-inc.c"
    if grep -Eq 'move\.b -\((%a[0-7])\),\(\1,' gcc-auto-inc.s; then echo "gcc-auto-inc $flag: WRONG"; else echo "gcc-auto-inc $flag: right"; fi
done
for flag in "" -fno-caller-saves; do
    $cc -m68040 $flag -S -o gcc-saved-float.s "$here/gcc-saved-float.c"
    if grep -q 'fmove\.x %fp0,.*(%sp)' gcc-saved-float.s; then echo "gcc-saved-float $flag: WRONG"; else echo "gcc-saved-float $flag: right"; fi
done
# A zero put into %a1 before a product must not be there any more when %a1 is added.
for flag in "" -mlra; do
    $cc -m68040 $flag -ffreestanding -fwrapv -fno-strict-aliasing -fno-auto-inc-dec -fno-caller-saves -fomit-frame-pointer \
        -S -o gcc-long-product.s "$here/gcc-long-product.c"
    if awk '/:$|\tj/ { z = 0 } /,%a1$/ { z = 0 } /sub\.l %a1,%a1$/ { z = 1 } /mul[su]\.l/ && z { z = 2 }
            /add\.l %a1,/ && z == 2 { bad = 1 } END { exit !bad }' gcc-long-product.s
    then echo "gcc-long-product $flag: WRONG"; else echo "gcc-long-product $flag: right"; fi
done
for n in vamos-sqrt vamos-add; do $cc -m68040 -c -o $n.o "$here/$n.s"; run $n; done
