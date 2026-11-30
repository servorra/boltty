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
#   in each distro  the package installs with the distro's own dependencies; `ldd /usr/bin/boltty` has no
#                   "not found" and links libsqlite3.so.0; `boltty history path` with HOME=/tmp/h prints
#                   /tmp/h/.local/share/boltty/history.sqlite3; `boltty history list` prints "No saved commands."
#   Arch            `pacman -Q boltty` prints "boltty <arch version>-1", the arch version being the Cargo version
#                   with its "-" left out (2.0.0-dev.29 -> 2.0.0dev.29, packaging/arch-git's rule, so vercmp sorts it
#                   before 2.0.0); namcap reports no error (E:) lines. The package ships the new window (Marc,
#                   2026-11-29: build and package for Arch/Omarchy only; packaging/arch ships it
#                   as packaging/arch-git does): /usr/bin/boltty-gpui and /usr/bin/boltty are installed,
#                   /usr/share/applications/boltty.desktop says Exec=boltty-gpui, `ldd /usr/bin/boltty-gpui` has no
#                   "not found", and `boltty-gpui --version`'s last word is the Cargo version. boltty stays the
#                   command-line tool: the probe above runs it, and `boltty --version`'s last word is the Cargo
#                   version too. The PKGBUILD's options hold '!debug' and '!lto', as packaging/arch-git's do: makepkg
#                   builds exactly one package file (no boltty-debug split package), and neither binary has a
#                   .debug_info section (readelf -S); with LTO, makepkg turns the C the crates build into GCC bitcode
#                   the Rust linker cannot read, so the build itself fails.
#
# Usage: gate-p1-packages.sh [--arch] [--faults]. --arch checks the Arch package only (the release run: Fedora and
# Debian are not built for now); without it the .deb is checked too.
#
# --faults plants faults, one at a time, and passes only if each is caught:
#   deb-depends     libsqlite3 dependency removed from the .deb    -> caught by install/ldd in Debian 13
#   deb-files       the man page removed from the .deb             -> caught by the file list
#   arch-version    pkgver changed to 0.0.0 in the PKGBUILD        -> caught by pacman -Q
#   arch-old-window the PKGBUILD's line that points the .desktop at boltty-gpui removed -> caught by the Exec check
#   arch-no-gpui    the PKGBUILD's line that installs boltty-gpui removed               -> caught by the file check
#   arch-debug      '!debug' turned into 'debug' in the PKGBUILD's options               -> caught by the package count
#   arch-lto        '!lto' turned into 'lto' in the PKGBUILD's options                   -> caught by makepkg failing
# (the window faults delete the PKGBUILD lines matching "Exec=boltty-gpui" and "install .*boltty-gpui", the option
# faults change the quoted option; a fault that finds no such text fails loudly, since it would plant nothing). With
# --arch only the arch faults run.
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
    arch_faults=(arch-version arch-old-window arch-no-gpui arch-debug arch-lto)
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

# The probe runs inside each container, so its expansions are the container's, never this shell's.
# shellcheck disable=SC2016
probe='set -e
export HOME=/tmp/h; unset XDG_DATA_HOME; mkdir -p $HOME
if ldd /usr/bin/boltty | grep -q "not found"; then echo "FAIL: missing library: $(ldd /usr/bin/boltty | grep "not found")"; exit 1; fi
ldd /usr/bin/boltty | grep -q "libsqlite3.so.0 =>" || { echo "FAIL: not linked to the system libsqlite3"; exit 1; }
p=$(boltty history path); [ "$p" = /tmp/h/.local/share/boltty/history.sqlite3 ] || { echo "FAIL: history path $p"; exit 1; }
l=$(boltty history list); [ "$l" = "No saved commands." ] || { echo "FAIL: history list printed: $l"; exit 1; }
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
        "export DEBIAN_FRONTEND=noninteractive; apt-get update -qq >/dev/null && apt-get install -y -qq /tmp/boltty.deb >/dev/null 2>&1 || { echo 'FAIL: apt-get install failed'; exit 1; }; $probe" 2>&1) \
        || fail "$image: $(grep -m1 FAIL <<<"$out" || tail -n 3 <<<"$out")"
    grep -q PROBE-OK <<<"$out" || fail "$image: probe did not finish"
    echo "ok: $image"
done
fi

# ---- Arch ----------------------------------------------------------------------------------------
cp packaging/arch/PKGBUILD "$work/arch/PKGBUILD"
[[ $fault == arch-version ]] && sed -i -E 's/^pkgver=.*/pkgver=0.0.0/' "$work/arch/PKGBUILD"
# The window faults delete the PKGBUILD's own lines; one that matches nothing would plant nothing.
plant() {
    grep -Eq "$1" "$work/arch/PKGBUILD" || fail "fault $fault: no PKGBUILD line matches /$1/, so nothing is planted"
    sed -i -E "\\|$1|d" "$work/arch/PKGBUILD"
}
[[ $fault == arch-old-window ]] && plant 'Exec=boltty-gpui'
[[ $fault == arch-no-gpui ]] && plant 'install .*boltty-gpui'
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
[ "$(printf "%s\n" "$built" | wc -l)" = 1 ] || { echo "FAIL: makepkg built more than one package (debug on?): $(echo $built)"; exit 1; }
pacman -U --noconfirm /home/b/pkg/$built >/dev/null
echo "PACMAN-Q $(pacman -Q boltty)"
for b in /usr/bin/boltty /usr/bin/boltty-gpui; do
    [ -x "$b" ] || continue
    if readelf -S "$b" | grep -q "\.debug_info"; then echo "FAIL: $b carries debug information (.debug_info)"; exit 1; fi
done
echo "CLI-VERSION $(/usr/bin/boltty --version 2>&1 | tail -n 1)"
[ -x /usr/bin/boltty-gpui ] || { echo "FAIL: /usr/bin/boltty-gpui is not installed"; exit 1; }
if ldd /usr/bin/boltty-gpui | grep -q "not found"; then echo "FAIL: boltty-gpui misses a library: $(ldd /usr/bin/boltty-gpui | grep "not found")"; exit 1; fi
echo "DESKTOP-EXEC $(grep -m1 "^Exec=" /usr/share/applications/boltty.desktop)"
echo "GPUI-VERSION $(/usr/bin/boltty-gpui --version 2>&1 | tail -n 1)"
'"$probe" 2>&1) || fail "Arch: $(grep -m1 FAIL <<<"$out" || tail -n 3 <<<"$out")"
grep -q PROBE-OK <<<"$out" || fail "Arch: probe did not finish"
got=$(sed -n 's/^PACMAN-Q //p' <<<"$out")
[[ $got == "boltty ${arch_version}-1" ]] || fail "Arch: pacman -Q printed '$got', expected 'boltty ${arch_version}-1'"
exec_line=$(sed -n 's/^DESKTOP-EXEC //p' <<<"$out")
[[ $exec_line == "Exec=boltty-gpui" ]] || fail "Arch: boltty.desktop says '$exec_line', expected 'Exec=boltty-gpui' (the new window)"
gpui_version=$(sed -n 's/^GPUI-VERSION //p' <<<"$out")
[[ ${gpui_version##* } == "$cargo_version" ]] || fail "Arch: boltty-gpui --version printed '$gpui_version', expected it to end with $cargo_version"
cli_version=$(sed -n 's/^CLI-VERSION //p' <<<"$out")
[[ ${cli_version##* } == "$cargo_version" ]] || fail "Arch: boltty --version printed '$cli_version', expected it to end with $cargo_version"
echo "ok: $ARCH"
echo 'PASS: P1 packages'
