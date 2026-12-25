#!/usr/bin/env bash
# Instruction counts for a change: a gungraun harness built against a
# committed revision ("before") and the working tree ("after"), compared.
#
# Counts are deterministic, so unlike wall-clock benches there is no
# machine noise to average away: any difference is real. Run inside WSL
# (Valgrind is Linux-only); from Git Bash or PowerShell:
#
#   wsl -d Ubuntu -- bash /mnt/c/Files/Code/Rust/voxell/motiongfx/scripts/callgrind/ab.sh \
#       world HEAD scripts/callgrind/scenery_2d scenery_2d scenery_render
#
# Arguments: a name for this comparison, the "before" revision, the harness
# directory (a package using `workspace = true` dependencies), then the
# crates it needs. For a crate renamed during the comparison, pass
# `old_name:new_name`.
# A revision of `-` only runs the working tree, for a
# harness that compares two implementations side by side. Extra gungraun
# arguments go in GUNGRAUN_ARGS, e.g. a filter. Each side builds in its own target directory: a shared one lets
# Cargo reuse one side's binary for the other.
#
# Both sides run the working tree's harness, so they measure the same
# workload. When an API the harness calls changes between them (the same
# workload spelled differently), AB_OWN_HARNESS=1 gives the "before" side
# the harness from its own revision.
#
# Needs valgrind and `cargo install gungraun-runner --version 0.20.1`.
set -euo pipefail

# One codegen unit per crate: otherwise how rustc partitions a crate into
# units (and so what it inlines) shifts when unrelated code changes, and
# unchanged functions report different counts.
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1

if [ $# -lt 4 ]; then
    sed -n '2,26p' "$0"
    exit 1
fi
name=$1 before=$2 harness=$3
shift 3
crates=("$@")

repo=$(cd "$(dirname "$0")/../.." && pwd)
root=$HOME/mgfx-ab/$name
git=(git -c safe.directory='*' -C "$repo")

# A workspace holding only the needed crates and the harness, with the
# repository's dependency versions and lock file.
prepare() {
    local side=$1 dir=$root/$1
    local crate
    local -a selected=()
    # A crate the side doesn't hold (such as one moved to another
    # repository) comes through the workspace's path dependency instead.
    for crate in "${crates[@]}"; do
        if [ "$side" = before ]; then
            crate=${crate%%:*}
            "${git[@]}" cat-file -e "$before:crates/$crate" 2>/dev/null ||
                continue
        else
            crate=${crate##*:}
            [ -d "$repo/crates/$crate" ] || continue
        fi
        selected+=("$crate")
    done
    rm -rf "$dir"
    mkdir -p "$dir/crates"
    if [ "$side" = before ]; then
        # Dated now (`-m`), not when they were committed: Cargo would take
        # what it built of another revision for up to date.
        "${git[@]}" archive "$before" Cargo.toml Cargo.lock \
            "${selected[@]/#/crates/}" | tar -xm -C "$dir"
    else
        cp "$repo/Cargo.toml" "$repo/Cargo.lock" "$dir/"
        for crate in "${selected[@]}"; do
            cp -r "$repo/crates/$crate" "$dir/crates/"
        done
    fi
    if [ "$side" = before ] && [ "${AB_OWN_HARNESS:-}" = 1 ]; then
        mkdir -p "$dir/bench"
        "${git[@]}" archive "$before" "$harness" |
            tar -xm -C "$dir/bench" --strip-components="$(
                tr -cd / <<<"${harness%/}/" | wc -c)"
    else
        cp -r "$repo/$harness" "$dir/bench"
    fi
    # A crate move can change imports without changing the measured workload.
    if [ -f "$dir/bench/Cargo.$side.toml" ]; then
        cp "$dir/bench/Cargo.$side.toml" "$dir/bench/Cargo.toml"
    fi
    # The local override of the git dependencies (sibling checkouts), with
    # its paths made absolute, so both sides build against the checkouts.
    if [ -f "$repo/.cargo/config.toml" ]; then
        mkdir -p "$dir/.cargo"
        sed "s|path = \"\.\./|path = \"$repo/../|" "$repo/.cargo/config.toml" \
            > "$dir/.cargo/config.toml"
    fi
    # Paths that leave the repository are made absolute so they still resolve.
    python3 - "$dir/Cargo.toml" "$repo" <<'EOF'
import os, re, sys
path, repo = sys.argv[1], sys.argv[2]
text = open(path).read()
# The root package (the `scenery` facade) isn't copied, so the manifest
# keeps only its workspace.
text = text[text.index("[workspace]\n"):]
text = re.sub(r"(?ms)^default-members = \[.*?\]\n", "", text, count=1)
text = re.sub(r"(?ms)^members = \[.*?\]\n", 'members = ["crates/*", "bench"]\n', text, count=1)
text = re.sub(r"(?ms)^exclude = \[.*?\]\n", "", text, count=1)
text = re.sub(r'path = "(\.\./[^"]*)"',
              lambda m: 'path = "%s"' % os.path.normpath(os.path.join(repo, m.group(1))),
              text)
open(path, "w").write(text)
EOF
}

package=$(tr -d '\r' < "$repo/$harness/Cargo.toml" |
    sed -n 's/^name = "\(.*\)"/\1/p' | head -1)
run() {
    local side=$1
    shift
    (cd "$root/$side" &&
        CARGO_PROFILE_BENCH_DEBUG=line-tables-only CARGO_TARGET_DIR=$root/target-$side cargo bench -q -p "$package" -- \
            --home="$root/results" ${GUNGRAUN_ARGS:-} "$@")
}

prepare after
if [ "$before" = - ]; then
    run after
    exit
fi
prepare before
echo "== before ($before); compared with whatever ran last, so ignore that"
run before --save-baseline=before
echo "== after (working tree)"
run after --baseline=before
