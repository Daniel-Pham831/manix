#!/bin/sh
# Every check for the manix command itself. Needs the engine binary in bin/.
# One test opens a window and is left out. To run it: ./test.sh changed_picture -- --ignored
set -e
here=$(cd "$(dirname "$0")" && pwd)
"$here/manix" --version
for dir in "$HOME/.cargo/bin" /opt/homebrew/opt/rustup/bin /usr/local/opt/rustup/bin; do
	command -v cargo >/dev/null 2>&1 && break
	if [ -x "$dir/cargo" ]; then PATH="$dir:$PATH"; export PATH; fi
done
cache=${MANIX_CACHE:-$HOME/Library/Caches/manix}
# One folder per checkout: the command remembers which engine checkout it belongs to.
cli="$cache/cli/$(printf %s "$here" | cksum | cut -d" " -f1)"
export CARGO_TARGET_DIR="$cli" CARGO_BUILD_JOBS="${MANIX_JOBS:-4}"
cd "$here/cli"
cargo fmt --check
cargo clippy --quiet --locked --all-targets -- -D warnings
cargo test --quiet --locked "$@"
cd "$here/starter"
cargo fmt --check
