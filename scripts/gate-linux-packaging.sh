#!/usr/bin/env bash
# Linux packaging gate: the desktop entry, the AppStream metadata and the packages built from them. Prints
# "PASS: Linux packaging" or exits non-zero.
#
# Usage: gate-linux-packaging.sh [--arch]
#
# Without --arch: the shared desktop entry and AppStream file, then the Fedora RPM and SRPM (file list, rpmlint).
# With --arch (or BOLTTY_PACKAGING_ARCH_ONLY=1): Boltty is built and packaged for Arch Linux (Omarchy) only for now
# (Marc, 2026-11-29), so the Fedora steps are left out and both Arch PKGBUILDs are checked
# instead. Expected, fixed before the work:
#   desktop     packaging/linux/boltty.desktop passes desktop-file-validate and has exactly one each of
#               Exec=boltty, Icon=boltty, Name=Boltty; the entry the Arch packages ship (Exec rewritten to
#               boltty-gpui, the new window) passes desktop-file-validate too and has exactly Exec=boltty-gpui,
#               Icon=boltty, Name=Boltty.
#   AppStream   appstreamcli validate --no-net passes on the metainfo file.
#   PKGBUILDs   packaging/arch/PKGBUILD and packaging/arch-git/PKGBUILD each: options=() holds '!debug' and '!lto';
#               the cargo build line builds -p boltty-gpui --bin boltty-gpui and -p boltty --bin boltty; package()
#               installs both binaries into $pkgdir/usr/bin (boltty stays the command-line tool) and rewrites the
#               desktop entry's Exec=boltty to Exec=boltty-gpui. Building and installing packaging/arch for real is
#               gate-p1-packages.sh --arch.
#
# Planted faults (BOLTTY_GATE_FAULT; each must make the gate fail): version (the spec's Version, Fedora only),
# desktop (Exec=boltty-broken in the entry), arch-git-debug ('!debug' taken out of a copy of packaging/arch-git's
# options; --arch only), arch-old-window (the Exec rewrite taken out of a copy of packaging/arch's PKGBUILD; --arch
# only).
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
arch_only=${BOLTTY_PACKAGING_ARCH_ONLY:-}
for arg in "$@"; do
    case $arg in
        --arch) arch_only=1 ;;
        *) echo "FAIL: unknown argument $arg" >&2; exit 2 ;;
    esac
done
build="${BOLTTY_PACKAGE_BUILD_DIR:-${CARGO_TARGET_DIR:-$root/target}/packaging}"
export BOLTTY_PACKAGE_BUILD_DIR="$build"
lock="${BOLTTY_BUILD_LOCK:-${CARGO_TARGET_DIR:-$root/target}/.build.lock}"
export BOLTTY_BUILD_LOCK="$lock"
export CARGO_TARGET_DIR="$build/target"
[[ -n $arch_only ]] || : "${CARGO_HOME:?set CARGO_HOME}"
export CARGO_NET_OFFLINE=true
export CARGO_BUILD_JOBS=8
mkdir -p "$build"
work=$(mktemp -d "$build/gate.XXXXXXXX")
said_fail() {
    local rc=$?
    if (( rc != 0 )); then echo "FAIL: Linux packaging (exit $rc)" >&2; fi
}
trap said_fail EXIT
mkdir -p "$work/desktop" "$work/rpmbuild"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}
cp packaging/fedora/boltty.spec "$work/boltty.spec"
if [[ ${BOLTTY_GATE_FAULT:-} == version ]]; then
    python3 - "$work/boltty.spec" <<'PY'
import pathlib, re, sys
p = pathlib.Path(sys.argv[1])
s, count = re.subn(r'^Version:\s*\S+', 'Version: 0.0.0', p.read_text(), flags=re.MULTILINE)
assert count == 1
p.write_text(s)
PY
fi
version=$(python3 scripts/packaging-version.py)
tarball="$work/rpmbuild/SOURCES/boltty-$version.tar.gz"
[[ -n $arch_only ]] || python3 scripts/packaging-version.py --check --spec "$work/boltty.spec" --tarball "$tarball"
cp packaging/linux/boltty.desktop "$work/desktop/boltty.desktop"
if [[ ${BOLTTY_GATE_FAULT:-} == desktop ]]; then
    python3 - "$work/desktop/boltty.desktop" <<'PY'
import pathlib, sys
p = pathlib.Path(sys.argv[1])
s = p.read_text()
lines = s.splitlines(keepends=True)
assert sum(line.startswith('Exec=') for line in lines) == 1
p.write_text(''.join('Exec=boltty-broken\n' if line.startswith('Exec=') else line for line in lines))
PY
fi
check_desktop() {
    timeout 30 python3 - "$1" "${2:-boltty}" <<'PY'
import pathlib, sys
path = pathlib.Path(sys.argv[1])
lines = path.read_text().splitlines()
for expected in (f'Exec={sys.argv[2]}', 'Icon=boltty', 'Name=Boltty'):
    key = expected.split('=', 1)[0] + '='
    observed = [line for line in lines if line.startswith(key)]
    if observed != [expected]:
        print(f'FAIL: {path}: expected {expected!r}; observed {observed!r}', file=sys.stderr)
        sys.exit(1)
PY
}
timeout 30 desktop-file-validate "$work/desktop/boltty.desktop"
check_desktop "$work/desktop/boltty.desktop"
timeout 30 appstreamcli validate --no-net packaging/linux/com.servorra.Boltty.metainfo.xml
if [[ -n $arch_only ]]; then
    # The entry the Arch packages ship: the same file with Exec pointed at the new window.
    sed 's/^Exec=boltty$/Exec=boltty-gpui/' "$work/desktop/boltty.desktop" > "$work/desktop/arch.desktop"
    timeout 30 desktop-file-validate "$work/desktop/arch.desktop"
    check_desktop "$work/desktop/arch.desktop" boltty-gpui
    mkdir -p "$work/arch" "$work/arch-git"
    cp packaging/arch/PKGBUILD "$work/arch/PKGBUILD"
    cp packaging/arch-git/PKGBUILD "$work/arch-git/PKGBUILD"
    case ${BOLTTY_GATE_FAULT:-} in
        arch-git-debug)
            grep -q "^options=.*'!debug'" "$work/arch-git/PKGBUILD" || { echo "FAIL: fault arch-git-debug plants nothing" >&2; exit 1; }
            sed -i "/^options=/s/'!debug'//" "$work/arch-git/PKGBUILD" ;;
        arch-old-window)
            grep -q 'Exec=boltty-gpui' "$work/arch/PKGBUILD" || { echo "FAIL: fault arch-old-window plants nothing" >&2; exit 1; }
            sed -i '/Exec=boltty-gpui/d' "$work/arch/PKGBUILD" ;;
    esac
    timeout 30 python3 - "$work/arch/PKGBUILD" "$work/arch-git/PKGBUILD" <<'PY'
import re, sys
from pathlib import Path

failed = False
for name in sys.argv[1:]:
    text = Path(name).read_text()
    label = 'packaging/' + Path(name).parent.name + '/PKGBUILD'
    options = re.search(r"^options=\(([^)]*)\)", text, re.MULTILINE)
    held = set(re.findall(r"'([^']*)'", options.group(1))) if options else set()
    builds = [line for line in text.splitlines() if re.match(r'\s*cargo build\b', line)]
    wants = {
        "options=() holds '!debug'": '!debug' in held,
        "options=() holds '!lto'": '!lto' in held,
        'cargo build builds -p boltty-gpui --bin boltty-gpui': any('-p boltty-gpui --bin boltty-gpui' in b for b in builds),
        'cargo build builds -p boltty --bin boltty': any('-p boltty --bin boltty' in b for b in builds),
        'package() installs boltty-gpui into $pkgdir/usr/bin':
            re.search(r'install -Dm755 \S*boltty-gpui"? "\$pkgdir/usr/bin/boltty-gpui"', text) is not None,
        'package() installs boltty into $pkgdir/usr/bin':
            re.search(r'install -Dm755 \S*/boltty"? "\$pkgdir/usr/bin/boltty"', text) is not None,
        'package() rewrites the desktop entry to Exec=boltty-gpui':
            re.search(r"sed -i 's/\^Exec=boltty\$/Exec=boltty-gpui/' \"\$pkgdir/usr/share/applications/boltty.desktop\"",
                      text) is not None,
    }
    for want, ok in wants.items():
        if not ok:
            print(f'FAIL: {label}: {want}', file=sys.stderr)
            failed = True
sys.exit(1 if failed else 0)
PY
    echo 'PASS: Linux packaging (Arch: desktop entries, AppStream, both PKGBUILDs; Fedora not built)'
    exit 0
fi
timeout 1800 "$root/scripts/vendor-tarball.sh" "$tarball"
timeout 1800 flock "$lock" rpmbuild -bb \
    --define "_topdir $work/rpmbuild" --define '_smp_mflags -j8' \
    packaging/fedora/boltty.spec
mapfile -t rpms < <(find "$work/rpmbuild/RPMS" -type f -name '*.rpm' ! -name '*debuginfo*' ! -name '*debugsource*')
[[ ${#rpms[@]} == 1 ]] || { echo 'Expected exactly one binary RPM' >&2; exit 1; }
mkdir -p "$work/extracted"
(cd "$work/extracted" && timeout 30 rpm2cpio "${rpms[0]}" | timeout 30 cpio -id --quiet ./usr/share/applications/boltty.desktop)
check_desktop "$work/extracted/usr/share/applications/boltty.desktop"
rpm -qlp "${rpms[0]}" | LC_ALL=C sort > "$work/all-files"
rpm -qp --qf '[%{FILENAMES}\t%{FILEMODES}\t%{FILELINKTOS}\n]' "${rpms[0]}" > "$work/file-metadata"
python3 - "$work/all-files" "$work/file-metadata" "$work/actual-files" <<'PY'
import pathlib, posixpath, re, stat, sys
all_paths = pathlib.Path(sys.argv[1]).read_text().splitlines()
metadata = {}
for row in pathlib.Path(sys.argv[2]).read_text().splitlines():
    path, mode, target = row.split('\t', 2)
    if path in metadata:
        sys.exit(f'FAIL: duplicate RPM metadata path: {path}')
    metadata[path] = (int(mode), target)
pattern = re.compile(r'^/usr/lib/\.build-id(/[0-9a-f]{2}(/[0-9a-f]{38}(\.debug)?)?)?$')
remaining = []
links = 0
for path in all_paths:
    if not pattern.fullmatch(path):
        remaining.append(path)
        continue
    mode, target = metadata[path]
    if path.count('/') < 5:
        if not stat.S_ISDIR(mode):
            sys.exit(f'FAIL: build-ID directory is not a directory: {path}')
    else:
        resolved = posixpath.normpath(posixpath.join(posixpath.dirname(path), target))
        if not stat.S_ISLNK(mode) or resolved != '/usr/bin/boltty':
            sys.exit(f'FAIL: build-ID link {path} targets {target!r}, expected /usr/bin/boltty')
        links += 1
if not links:
    sys.exit('FAIL: no build-ID link to /usr/bin/boltty')
pathlib.Path(sys.argv[3]).write_text(''.join(path + '\n' for path in remaining))
PY
cat > "$work/expected-files" <<'EOF'
/usr/bin/boltty
/usr/share/applications/boltty.desktop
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
/usr/share/licenses/boltty
/usr/share/licenses/boltty/LICENSE-APACHE
/usr/share/licenses/boltty/LICENSE-Catppuccin
/usr/share/licenses/boltty/LICENSE-DejaVu.txt
/usr/share/licenses/boltty/LICENSE-MIT
/usr/share/licenses/boltty/NOTICE
/usr/share/licenses/boltty/OFL-Geist.txt
/usr/share/licenses/boltty/OFL-Inter.txt
/usr/share/licenses/boltty/OFL-JetBrainsMono.txt
/usr/share/man/man1/boltty.1.gz
/usr/share/metainfo/com.servorra.Boltty.metainfo.xml
EOF
diff -u "$work/expected-files" "$work/actual-files"
rpmlint packaging/fedora/boltty.spec "${rpms[0]}"
srpm=$(timeout 1800 "$root/scripts/build-srpm.sh" "$work/srpm-output")
actual_version=$(rpm -qp --qf '%{VERSION}' "$srpm")
[[ $actual_version == "$version" ]] || { echo "FAIL: SRPM version $actual_version, expected $version" >&2; exit 1; }
rpm -qpl "$srpm" > "$work/srpm-files"
python3 - "$work/srpm-files" "$version" <<'PY'
import pathlib, sys
files = pathlib.Path(sys.argv[1]).read_text().splitlines()
expected = f'boltty-{sys.argv[2]}.tar.gz'
if files.count(expected) != 1:
    sys.exit(f'FAIL: SRPM expected source {expected!r}; observed {files!r}')
PY
echo "SRPM: $srpm"
echo "RPM: ${rpms[0]}"
echo 'PASS: Linux packaging'
