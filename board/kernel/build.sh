#!/bin/bash
# Builds the board's kernel and the library beside it. Apache-2.0.
#
# Runs as root in a NEW container of the image named in IMAGE below, never on a PC directly:
#
#   docker run --rm -v "$PWD/board:/board:ro" -v "$PWD/out:/out" \
#     ubuntu@sha256:f8094bc50f643efc04935a4bc01e4050c7e117cfaefc6653c8215aa876f7762f bash /board/kernel/build.sh
#
# Result in /out: linux (GPL-2.0, built from the unchanged official source), noise.so, linux.config (the complete
# settings, derived from the kernel's own files, so not in this repository), build.txt, SHA256SUMS.
# The last step compares with board/fingerprints.sha256. Exit code 0: equal. 3: built, but something differs.
#
# Environment: JOBS (default 3). FOLDER (default /build/mechmesh-kernel): another one gives another fingerprint.
#   SOURCE: a folder that already holds the source archive, to save the download. Its sum is checked all the same.
set -euo pipefail
IMAGE=ubuntu@sha256:f8094bc50f643efc04935a4bc01e4050c7e117cfaefc6653c8215aa876f7762f   # Ubuntu 22.04
PACKAGES_OF=20261220T000000Z            # the packages come from Ubuntu's archive as it was at this moment
VERSION=6.18.71
SOURCE_SHA256=d11c81147c62c5e79497a5b21c53e157cc76ffca768b677f52d8433664896536          # from kernel.org's own list, v6.x/sha256sums.asc
SOURCE_URL=https://cdn.kernel.org/pub/linux/kernel/v6.x/linux-$VERSION.tar.xz
FOLDER=${FOLDER:-/build/mechmesh-kernel}
BOARD=$(cd "$(dirname "$0")/.." && pwd)
BESIDE=${BESIDE:-$BOARD/beside}
OUT=${OUT:-/out}
export DEBIAN_FRONTEND=noninteractive LC_ALL=C

THIS=$(. /etc/os-release; echo "$ID $VERSION_ID")
[ "$THIS" = "ubuntu 22.04" ] || { echo "This script wants the image $IMAGE, and this is $THIS."; exit 2; }
mkdir -p "$OUT"

echo "== 1. tools, from Ubuntu's archive of $PACKAGES_OF"
# The archive of old states speaks https only, and the image has no certificates: those come first, from the normal archive.
apt-get update -q >/dev/null; apt-get install -y -q --no-install-recommends ca-certificates >/dev/null
{ for p in jammy jammy-updates jammy-security; do echo "deb http://snapshot.ubuntu.com/ubuntu/$PACKAGES_OF $p main"; done; } >/etc/apt/sources.list
apt-get update -q -o APT::Update::Error-Mode=any >/dev/null
apt-get install -y -q --no-install-recommends --allow-downgrades gcc make flex bison bc curl xz-utils perl libc6-dev diffutils >/dev/null

echo "== 2. the official source"
mkdir -p "$FOLDER"; cd "$FOLDER"
T=linux-$VERSION.tar.xz
if [ -n "${SOURCE:-}" ]; then cp "$SOURCE/$T" .; else curl -sSfO "$SOURCE_URL"; fi
echo "$SOURCE_SHA256  $T" | sha256sum -c
rm -rf "linux-$VERSION" build; tar xf "$T"; mkdir build

echo "== 3. settings"
S=$FOLDER/linux-$VERSION; O=$FOLDER/build; cd "$S"
make -s ARCH=um O="$O" x86_64_defconfig
want=()
while read -r how name value; do
  case $how in
    on) want+=(-e "$name");; off) want+=(-d "$name");; set) want+=(--set-val "$name" "$value");;
    ''|'#'*) ;; *) echo "settings.txt: unknown line: $how $name $value"; exit 2;;
  esac
done <"$BOARD/kernel/settings.txt"
scripts/config --file "$O/.config" "${want[@]}"
make -s ARCH=um O="$O" olddefconfig
# The kernel's tool drops a setting without a word when something that it needs is missing. So look at each line.
bad=0
while read -r how name value; do
  case $how in
    on) grep -q "^CONFIG_$name=y$" "$O/.config" || { echo "NOT ON: $name"; bad=1; };;
    off) ! grep -q "^CONFIG_$name=" "$O/.config" || { echo "NOT OFF: $name"; bad=1; };;
    set) grep -q "^CONFIG_$name=$value$" "$O/.config" || { echo "NOT $value: $name"; bad=1; };;
  esac
done <"$BOARD/kernel/settings.txt"
[ $bad = 0 ] || exit 2

echo "== 4. the kernel"
# Linux mixes the text of its own version into its random numbers, so all of it is fixed.
export KBUILD_BUILD_TIMESTAMP=2026-06-01 KBUILD_BUILD_USER=mechmesh KBUILD_BUILD_HOST=mechmesh KBUILD_BUILD_VERSION=1
nice make -s ARCH=um O="$O" -j"${JOBS:-3}" linux
strip -o "$OUT/linux" "$O/linux"
cp "$O/.config" "$OUT/linux.config"

echo "== 5. the library beside the kernel"
gcc -std=gnu11 -O2 -Wall -Wextra -Werror -shared -fPIC -Wl,--build-id=none -s -o "$OUT/noise.so" "$BESIDE/noise.c" -ldl

echo "== 6. what was built"
{ echo "kernel $VERSION, source sha256 $SOURCE_SHA256, folder $FOLDER"
  gcc --version | head -1; ld --version | head -1; ldd --version | head -1
  echo "newest version of the C library that is needed: linux $(objdump -T "$OUT/linux" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1), noise.so $(objdump -T "$OUT/noise.so" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)"
  dpkg-query -W -f '${Package} ${Version}\n' gcc-11 binutils libc6-dev flex bison make; } | tee "$OUT/build.txt"
cd "$OUT"; sha256sum linux noise.so linux.config | tee SHA256SUMS
if diff "$BOARD/fingerprints.sha256" SHA256SUMS; then echo "EQUAL to board/fingerprints.sha256"; else echo "DIFFERENT from board/fingerprints.sha256"; exit 3; fi
