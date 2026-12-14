#!/usr/bin/env bash
# Installs or removes the gemini-chan binary and its gemini-chan-tui / gemini-chan-overlay links.
set -euo pipefail

usage() {
    cat <<'USAGE'
Usage: install.sh [options]

Options:
  --prefix <dir>    Install prefix (default: $PREFIX or ~/.local); binaries go into <dir>/bin
  --bin-dir <dir>   Binary directory (default: <prefix>/bin)
  --binary <path>   Install this gemini-chan binary instead of building one
  --no-hook         Do not register (or, with --uninstall, remove) the user hook
  --uninstall       Remove the binary and its links; settings and caches are kept
  -h, --help        Show this help
USAGE
}

die() {
    echo "install.sh: $1" >&2
    exit "${2:-1}"
}

prefix=${PREFIX:-$HOME/.local}
bin_dir=
binary=
hook=1
uninstall=0

while (($#)); do
    case $1 in
    --prefix | --bin-dir | --binary)
        [[ $# -ge 2 && -n $2 ]] || die "$1 requires a value" 2
        case $1 in
        --prefix) prefix=$2 ;;
        --bin-dir) bin_dir=$2 ;;
        --binary) binary=$2 ;;
        esac
        shift 2
        ;;
    --no-hook)
        hook=0
        shift
        ;;
    --uninstall)
        uninstall=1
        shift
        ;;
    -h | --help)
        usage
        exit 0
        ;;
    *) die "unknown option: $1" 2 ;;
    esac
done

bin_dir=${bin_dir:-$prefix/bin}
dst=$bin_dir/gemini-chan

if ((uninstall)); then
    if ((hook)) && [[ -x $dst ]]; then
        "$dst" uninstall-hook
    fi
    rm -f -- "$dst" "$bin_dir/gemini-chan-tui" "$bin_dir/gemini-chan-overlay"
    echo "Removed gemini-chan from $bin_dir"
    exit 0
fi

if [[ -n $binary ]]; then
    [[ -f $binary ]] || die "binary not found: $binary"
    src_bin=$binary
else
    root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
    if [[ -f $root/Cargo.toml ]]; then
        command -v cargo >/dev/null || die "cargo not found; install Rust or pass --binary <path>"
        # The target directory is fixed so that the built binary is where it is expected.
        (cd "$root" && CARGO_TARGET_DIR="$root/target" cargo build --release --locked -p gemini-chan)
        src_bin=$root/target/release/gemini-chan
    elif [[ -f $root/gemini-chan ]]; then
        src_bin=$root/gemini-chan
    else
        die "no Cargo.toml or gemini-chan binary in $root; pass --binary <path>"
    fi
fi

mkdir -p -- "$bin_dir"
src_real=$(readlink -f -- "$src_bin")
dst_real=$(readlink -f -- "$dst")
if [[ $src_real != "$dst_real" ]]; then
    # Renaming over the destination works while the old binary is running; writing into it does not.
    tmp=$bin_dir/.gemini-chan.tmp.$$
    trap 'rm -f -- "$tmp"' EXIT
    install -m 0755 -- "$src_bin" "$tmp"
    mv -f -- "$tmp" "$dst"
fi

ln -sfn gemini-chan "$bin_dir/gemini-chan-tui"
ln -sfn gemini-chan "$bin_dir/gemini-chan-overlay"

if ((hook)); then
    "$dst" install-hook
fi

echo "Installed:"
printf '  %s\n' "$dst" "$bin_dir/gemini-chan-tui" "$bin_dir/gemini-chan-overlay"
if [[ ":$PATH:" != *":$bin_dir:"* ]]; then
    echo "Add $bin_dir to PATH to run these commands by name."
fi
echo "Antigravity statusLine can invoke: gemini-chan statusline"
