# The made-up repository of change-memory.rows, and the words its steps use. Sourced by bash with the repository's
# top folder as the current folder; every step runs under `set -eu`.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=Fixture GIT_AUTHOR_EMAIL=fixture@example.invalid
export GIT_COMMITTER_NAME=Fixture GIT_COMMITTER_EMAIL=fixture@example.invalid

# COUNT lines "WORD 1", "WORD 2", ... on stdout. A redirection with > writes in place: the file keeps its inode and
# its folder is not touched, unlike `sed -i` or an editor's rename.
lines() { for ((n = 1; n <= $1; n++)); do printf '%s %d\n' "$2" "$n"; done; }

# Runs a command that writes FILE, then sets FILE's modification time back to what it was.
same_time() {
    local file=$1 time
    shift
    time=$(stat -c %y -- "$file")
    "$@"
    touch -d "$time" -- "$file"
}

# Writes TEXT (with printf's escapes) into FILE in place.
put() { printf '%b' "$2" >"$1"; }

# Writes TEXT over the start of FILE through a shared mapping, no write call. With `stay` the program keeps the file
# mapped and open for 90 s more, in the background, so that nothing is closed.
mapped() {
    local words='
import mmap, sys, time
with open(sys.argv[1], "r+b") as file:
    view = mmap.mmap(file.fileno(), 0)
    text = sys.argv[2].encode().decode("unicode_escape").encode()
    view[: len(text)] = text
    print("written", flush=True)
    time.sleep(90 if sys.argv[3:] else 0)
'
    if [[ ${3:-} == stay ]]; then
        python3 -I -c "$words" "$@" >"$PWD/.git/mapped" 2>/dev/null &
        until [[ -s .git/mapped ]]; do sleep 0.02; done
        rm .git/mapped
    else
        python3 -I -c "$words" "$@" >/dev/null
    fi
}

# Two commits on main (tags first and base), and a branch side (tag base-side) with one commit more. A worktree of
# branch wt stands beside the repository, in a folder named as it is with "-wt" at the end.
make() {
    git init -q -b main
    mkdir -p deep/er/est
    lines 2 a >a.txt
    lines 4 b >b.txt
    lines 1 keep >deep/er/est/keep.txt
    lines 6 move >deep/er/est/move.txt
    put .gitignore '*.log\nout/\n'
    put deep/.gitignore '*.tmp\n'
    put .gitattributes '*.raw -diff\n'
    git add -A
    git commit -q -m first
    git tag first
    lines 3 a >a.txt
    git commit -q -am base
    git tag base
    git checkout -q -b side
    lines 2 side >side.txt
    put .gitignore 'out/\n'
    git add -A
    git commit -q -m side
    git tag base-side
    git checkout -q main
    git worktree add -q -b wt "$PWD-wt" base
}

# Takes the repository back to where every row starts, whatever the row before it did, then makes these changes:
# b.txt line 2 changed, extra.txt (20 lines), new.txt (10) and p.raw (binary by attribute) untracked, and three
# ignored files. Counted: M b.txt +1 -1, U deep/er/est/extra.txt +20, U new.txt +10, U p.raw binary: 4 files +31 -1.
reset() {
    mkdir -p .git/info
    : >.git/info/exclude
    rm -f .git/info/attributes "$PWD-link"
    git config --unset core.excludesFile || true
    git clean -qffdx
    git checkout -q -f --detach base
    git reset -q --hard base
    git branch -q -f main base
    git branch -q -f side base-side
    git checkout -q main
    git stash clear
    git clean -qffdx
    git -C "$PWD-wt" checkout -q -f wt
    git -C "$PWD-wt" reset -q --hard base
    git -C "$PWD-wt" clean -qffdx
    put b.txt 'b 1\nb 2 changed\nb 3\nb 4\n'
    lines 20 extra >deep/er/est/extra.txt
    lines 10 n >new.txt
    lines 3 raw >p.raw
    lines 100 log >trace.log
    mkdir out
    lines 200 out >out/x.txt
    lines 300 tmp >deep/er/n.tmp
}
