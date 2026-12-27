#!/bin/bash
mkdir -p out; T=$(ls target/debug/deps/shell_small-* | grep -v '\.d$')
N="--exact thin_bosses_stay_solid_and_wide_ones_do_not --nocapture"
echo "== 指紋"; objcopy -O binary -j .text $T /tmp/text.bin; sha256sum /tmp/text.bin
objcopy -O binary -j .rodata $T /tmp/ro.bin; sha256sum /tmp/ro.bin
ldd $T | awk '{print $3}' | grep / | xargs sha256sum; dpkg -l libc6 libstdc++6 | tail -2 | awk '{print $2,$3}'
t(){ n=$1; shift; r=""; for i in 1 2 3 4; do env "$@" $T $N >/tmp/o 2>&1; r="$r $?"; done; echo "$n:$r"; }
echo "== 条件を変える"
t base A=1
t nofma GLIBC_TUNABLES=glibc.cpu.hwcaps=-FMA
t noavx2fma GLIBC_TUNABLES=glibc.cpu.hwcaps=-FMA,-AVX2
t noerms GLIBC_TUNABLES=glibc.cpu.hwcaps=-ERMS,-FSRM
t tcache0 GLIBC_TUNABLES=glibc.malloc.tcache_count=0
t arena1 MALLOC_ARENA_MAX=1
t threads1 RUST_TEST_THREADS=1
t cleanenv -i A=1
r=""; for i in 1 2 3 4; do setarch -R $T $N >/tmp/o 2>&1; r="$r $?"; done; echo "noaslr:$r"
gcc -O2 -shared -fPIC -o /tmp/rmalloc.so diag/rmalloc.c -lpthread; gcc -O2 -shared -fPIC -o /tmp/qmalloc.so diag/qmalloc.c -lpthread
r=""; for i in $(seq 1 30); do RSEED=$i LD_PRELOAD=/tmp/rmalloc.so $T $N >/tmp/o 2>&1; r="$r $?"; done; echo "rmalloc:$r"
r=""; for i in $(seq 1 6); do RSEED=$i LD_PRELOAD=/tmp/qmalloc.so $T $N >/tmp/q$i 2>&1; r="$r $?"; done; echo "qmalloc:$r"
head -60 /tmp/q1 | cut -c1-200
echo "== gdb"
cat > /tmp/g <<'G'
set pagination off
set print pretty off
run
bt 12
x/14i $pc-30
info registers
frame 0
info locals
p *this
frame 1
info locals
p *this
frame 3
p pBFace
p pOFace
p pBSurface
p pOSurface
p *pBFace
p *pOFace
frame 5
info locals
G
gdb -q -batch -x /tmp/g --args $T $N 2>&1 | cut -c1-900 | tail -n +1 | head -260
echo "== valgrind"
valgrind --track-origins=yes --num-callers=30 $T $N 2>&1 | head -150
true
