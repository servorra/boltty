#!/usr/bin/env bash
# P1 gate: a .deb for Debian 13 and Ubuntu 26.04, and an Arch PKGBUILD, each installed in a clean container.
# Prints "PASS: P1 packages" or exits non-zero with FAIL lines.
#
# Interface the packaging work must provide (the gate only calls these):
#   scripts/build-deb.sh OUTDIR    builds boltty_<version>-1_amd64.deb into OUTDIR (empty, absolute) and prints its path
#   packaging/arch/PKGBUILD        pkgname=boltty, pkgver=<Cargo version>, pkgrel=1; source boltty-$pkgver.tar.gz
#
# Expected values, fixed before the work starts:
#   version         the workspace version in Cargo.toml (scripts/packaging-version.py)
#   .deb version    <version>-1, architecture amd64
#   .deb files      exactly the list in expect_deb_files below
#   in each distro  the package installs with the distro's own dependencies; `ldd` of the program holding the
#                   history command (boltty in the .deb, boltty-cli on Arch) has no "not found" and links
#                   libsqlite3.so.0; its `history path` with HOME=/tmp/h prints
#                   /tmp/h/.local/share/boltty/history.sqlite3; its `history list` prints "No saved commands."
#   Arch            makepkg builds exactly three package files, boltty, boltty-cli and boltty-server (no debug split
#                   package); `pacman -Q` of each prints "NAME <arch version>-1", the arch version being the Cargo
#                   version with its "-" left out (2.0.0-dev.29 -> 2.0.0dev.29, packaging/arch-git's rule, so vercmp
#                   sorts it before 2.0.0); namcap reports no error (E:) lines. Each package puts exactly its own
#                   program in /usr/bin; each program has no "not found" under ldd, no .debug_info section
#                   (readelf -S), and its `--version`'s last word is the Cargo version.
#                   /usr/share/applications/boltty.desktop says Exec=boltty. The PKGBUILD's options hold '!debug'
#                   and '!lto': with LTO, makepkg turns the C the crates build into GCC bitcode the Rust linker cannot
#                   read, so the build itself fails.
#
# Usage: gate-p1-packages.sh [--arch] [--faults]. --arch checks the Arch package only (the release run: Fedora and
# Debian are not built for now); without it the .deb is checked too.
#
# --faults plants faults, one at a time, and passes only if each is caught:
#   deb-depends     libsqlite3 dependency removed from the .deb    -> caught by install/ldd in Debian 13
#   deb-files       the man page removed from the .deb             -> caught by the file list
#   arch-version    pkgver changed to 0.0.0 in the PKGBUILD        -> caught by pacman -Q
#   arch-no-window  the PKGBUILD's line that installs boltty removed             -> caught by the file check
#   arch-no-cli     the PKGBUILD's line that installs boltty-cli removed         -> caught by the file check
#   arch-debug      '!debug' turned into 'debug' in the PKGBUILD's options       -> caught by the package count
#   arch-lto        '!lto' turned into 'lto' in the PKGBUILD's options           -> caught by makepkg failing
# (the install faults delete the PKGBUILD's matching line, the option faults change the quoted option; a fault that
# finds no such text fails loudly, since it would plant nothing). With --arch only the arch faults run.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(python3 scripts/packaging-version.py)
cargo_version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["workspace"]["package"]["version"])')
arch_version=${cargo_version//-/}
work=${BOLTTY_P1_WORK:-${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-p1-gate}
fault=${BOLTTY_P1_FAULT:-}
DEBIAN=docker.io/library/debian:13
UBUNTU=docker.io/library/ubuntu:26.04
ARCH=docker.io/library/archlinux:latest

arch_only=${BOLTTY_P1_ARCH_ONLY:-}
faults_mode=
for arg in "$@"; do
    case $arg in
        --arch) arch_only=1 ;;
        --faults) faults_mode=1 ;;
        *) echo "FAIL: unknown argument $arg" >&2; exit 2 ;;
    esac
done

if [[ -n $faults_mode ]]; then
    arch_faults=(arch-version arch-no-window arch-no-cli arch-debug arch-lto)
    if [[ -n $arch_only ]]; then planted=("${arch_faults[@]}")
    else planted=(deb-depends deb-files "${arch_faults[@]}"); fi
    caught=0
    for f in "${planted[@]}"; do
        if BOLTTY_P1_ARCH_ONLY=$arch_only BOLTTY_P1_FAULT=$f "$0" > "$work-fault-$f.log" 2>&1; then
            echo "FAIL: planted fault $f was not caught (log $work-fault-$f.log)"
        else
            echo "CAUGHT: $f ($(grep -m1 '^FAIL' "$work-fault-$f.log" || echo 'non-zero exit'))"
            caught=$((caught + 1))
        fi
    done
    [[ $caught == "${#planted[@]}" ]] && { echo "PASS: P1 gate catches all ${#planted[@]} planted faults"; exit 0; }
    exit 1
fi

fail() { echo "FAIL: $*" >&2; exit 1; }
rm -rf "$work"; mkdir -p "$work/deb" "$work/arch"

# The probe runs inside each container, so its expansions are the container's, never this shell's. $1 is the program
# that has the history command.
# shellcheck disable=SC2016
probe='set -e
export HOME=/tmp/h; unset XDG_DATA_HOME; mkdir -p $HOME
c=/usr/bin/$1
if ldd $c | grep -q "not found"; then echo "FAIL: missing library: $(ldd $c | grep "not found")"; exit 1; fi
ldd $c | grep -q "libsqlite3.so.0 =>" || { echo "FAIL: not linked to the system libsqlite3"; exit 1; }
p=$($c history path); [ "$p" = /tmp/h/.local/share/boltty/history.sqlite3 ] || { echo "FAIL: history path $p"; exit 1; }
l=$($c history list); [ "$l" = "No saved commands." ] || { echo "FAIL: history list printed: $l"; exit 1; }
echo PROBE-OK'

if [[ -z $arch_only ]]; then
# ---- .deb ----------------------------------------------------------------------------------------
deb=$(scripts/build-deb.sh "$work/deb" | tail -n 1)
[[ -f $deb ]] || fail "build-deb.sh printed no .deb path"
[[ $(basename "$deb") == "boltty_${version}-1_amd64.deb" ]] || fail "deb file name $(basename "$deb")"

if [[ $fault == deb-depends || $fault == deb-files ]]; then
    x="$work/deb/x"; mkdir -p "$x"; dpkg-deb -R "$deb" "$x"
    if [[ $fault == deb-depends ]]; then
        sed -i -E 's/(, *)?libsqlite3-0[^,]*//; s/Depends: *, */Depends: /' "$x/DEBIAN/control"
    else
        rm -f "$x/usr/share/man/man1/boltty.1.gz"
        sed -i '/man1\/boltty.1.gz/d' "$x/DEBIAN/md5sums" 2>/dev/null || true
    fi
    dpkg-deb --root-owner-group -b "$x" "$deb" > /dev/null
fi

[[ $(dpkg-deb -f "$deb" Version) == "${version}-1" ]] || fail "deb Version $(dpkg-deb -f "$deb" Version), expected ${version}-1"
[[ $(dpkg-deb -f "$deb" Architecture) == amd64 ]] || fail "deb Architecture $(dpkg-deb -f "$deb" Architecture)"
expect_deb_files() {
    cat <<'EOF'
/usr/bin/boltty
/usr/share/applications/boltty.desktop
/usr/share/doc/boltty/copyright
/usr/share/icons/hicolor/128x128/apps/boltty.png
/usr/share/icons/hicolor/16x16/apps/boltty.png
/usr/share/icons/hicolor/22x22/apps/boltty.png
/usr/share/icons/hicolor/24x24/apps/boltty.png
/usr/share/icons/hicolor/256x256/apps/boltty.png
/usr/share/icons/hicolor/32x32/apps/boltty.png
/usr/share/icons/hicolor/48x48/apps/boltty.png
/usr/share/icons/hicolor/512x512/apps/boltty.png
/usr/share/icons/hicolor/64x64/apps/boltty.png
/usr/share/icons/hicolor/scalable/apps/boltty.svg
/usr/share/icons/hicolor/symbolic/apps/boltty-symbolic.svg
/usr/share/man/man1/boltty.1.gz
/usr/share/metainfo/com.servorra.Boltty.metainfo.xml
EOF
}
dpkg-deb -c "$deb" | awk '$1 !~ /^d/ {sub(/^\./, "", $6); print $6}' | LC_ALL=C sort > "$work/deb-files"
diff -u <(expect_deb_files) "$work/deb-files" || fail "deb file list differs from the expected list"

for image in "$DEBIAN" "$UBUNTU"; do
    out=$(podman run --rm --network=host -v "$deb:/tmp/boltty.deb:ro,Z" "$image" sh -c \
        "export DEBIAN_FRONTEND=noninteractive; apt-get update -qq >/dev/null && apt-get install -y -qq /tmp/boltty.deb >/dev/null 2>&1 || { echo 'FAIL: apt-get install failed'; exit 1; }; set -- boltty; $probe" 2>&1) \
        || fail "$image: $(grep -m1 FAIL <<<"$out" || tail -n 3 <<<"$out")"
    grep -q PROBE-OK <<<"$out" || fail "$image: probe did not finish"
    echo "ok: $image"
done
fi

# ---- Arch ----------------------------------------------------------------------------------------
cp packaging/arch/PKGBUILD "$work/arch/PKGBUILD"
[[ $fault == arch-version ]] && sed -i -E 's/^pkgver=.*/pkgver=0.0.0/' "$work/arch/PKGBUILD"
# The install faults delete the PKGBUILD's own lines; one that matches nothing would plant nothing.
plant() {
    grep -Eq "$1" "$work/arch/PKGBUILD" || fail "fault $fault: no PKGBUILD line matches /$1/, so nothing is planted"
    sed -i -E "\\|$1|d" "$work/arch/PKGBUILD"
}
[[ $fault == arch-no-window ]] && plant 'install .*/boltty" '
[[ $fault == arch-no-cli ]] && plant 'install .*/boltty-cli" '
# The option faults turn one quoted option on; options=() must hold it quoted, or nothing would be planted.
plant_option() {
    grep -Eq "^options=.*'!$1'" "$work/arch/PKGBUILD" || fail "fault $fault: options=() holds no '!$1', so nothing is planted"
    sed -i -E "/^options=/s/'!$1'/'$1'/" "$work/arch/PKGBUILD"
}
[[ $fault == arch-debug ]] && plant_option debug
[[ $fault == arch-lto ]] && plant_option lto
# The gate builds from this commit's sources, not from a GitHub download: a local tarball under the
# name the PKGBUILD expects, checksums skipped.
pkgver=$(sed -n -E 's/^pkgver=//p' "$work/arch/PKGBUILD")
git archive --prefix="boltty-$pkgver/" -o "$work/arch/boltty-$pkgver.tar.gz" HEAD
out=$(podman run --rm --network=host -v "$work/arch:/src:Z" "$ARCH" bash -c '
set -e
pacman -Syu --noconfirm --needed base-devel namcap >/dev/null 2>&1
useradd -m b; cp -r /src /home/b/pkg; chown -R b /home/b/pkg
namcap /home/b/pkg/PKGBUILD | grep " E: " && { echo "FAIL: namcap errors in PKGBUILD"; exit 1; }
cd /home/b/pkg
echo "b ALL=(ALL) NOPASSWD: /usr/bin/pacman" > /etc/sudoers.d/b
sudo -u b env MAKEFLAGS=-j8 CARGO_BUILD_JOBS=8 makepkg -s --noconfirm --skipchecksums >/tmp/makepkg.log 2>&1 || { tail -n 20 /tmp/makepkg.log; echo "FAIL: makepkg failed"; exit 1; }
built=$(find /home/b/pkg -maxdepth 1 -name "*.pkg.tar.zst" -printf "%f\n" | sort)
[ "$(printf "%s\n" "$built" | wc -l)" = 3 ] || { echo "FAIL: makepkg did not build exactly three packages: $(echo $built)"; exit 1; }
(cd /home/b/pkg && pacman -U --noconfirm $built >/dev/null)
for name in boltty boltty-cli boltty-server; do
    echo "PACMAN-Q $(pacman -Q $name)"
    bins=$(pacman -Qlq $name | grep "^/usr/bin/." | tr "\n" " ")
    [ "$bins" = "/usr/bin/$name " ] || { echo "FAIL: $name puts \"$bins\" in /usr/bin"; exit 1; }
    b=/usr/bin/$name
    if readelf -S $b | grep -q "\.debug_info"; then echo "FAIL: $b carries debug information (.debug_info)"; exit 1; fi
    if ldd $b | grep -q "not found"; then echo "FAIL: $name misses a library: $(ldd $b | grep "not found")"; exit 1; fi
    echo "VERSION $name $($b --version 2>&1 | tail -n 1)"
done
echo "DESKTOP-EXEC $(grep -m1 "^Exec=" /usr/share/applications/boltty.desktop)"
set -- boltty-cli
'"$probe" 2>&1) || fail "Arch: $(grep -m1 FAIL <<<"$out" || tail -n 3 <<<"$out")"
grep -q PROBE-OK <<<"$out" || fail "Arch: probe did not finish"
for name in boltty boltty-cli boltty-server; do
    got=$(sed -n "s/^PACMAN-Q \($name .*\)/\1/p" <<<"$out")
    [[ $got == "$name ${arch_version}-1" ]] || fail "Arch: pacman -Q printed '$got', expected '$name ${arch_version}-1'"
    said=$(sed -n "s/^VERSION $name //p" <<<"$out")
    [[ ${said##* } == "$cargo_version" ]] ||
        fail "Arch: $name --version printed '$said', expected it to end with $cargo_version"
done
exec_line=$(sed -n 's/^DESKTOP-EXEC //p' <<<"$out")
[[ $exec_line == "Exec=boltty" ]] || fail "Arch: boltty.desktop says '$exec_line', expected 'Exec=boltty'"
echo "ok: $ARCH"
echo 'PASS: P1 packages'
