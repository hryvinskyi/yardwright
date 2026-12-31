#!/usr/bin/env bash
# The samples of docs/extensions.md do what the guide says. The program in Python, the module in Rust and the checks
# that yw has itself judge the same cases alike.
#
#   scripts/tests/extension-guide.test.sh <yw>
#
# It needs python3, git and Rust with the target wasm32-wasip1. On macOS TMPDIR may not lie on a RAM disk.
set -euo pipefail

yw="$(realpath "$1")"
root="$(realpath "$(dirname "$0")/../..")"
guide="$root/docs/extensions.md"

# The harness gives the test a home of its own, and Rust stays in the one of whoever runs it.
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
. "$root/scripts/tests/harness.sh"

# block <heading> <language> <n>: the n-th sample in this language under the heading, as a reader copies it.
block() {
  awk -v heading="## $1" -v language="$2" -v wanted="$3" '
    /^## / { inside = ($0 == heading) }
    taking && /^ *```$/ { exit }
    taking { print substr($0, indent + 1) }
    inside && $0 ~ "^ *```" language "$" && ++seen == wanted { taking = 1; indent = index($0, "`") - 1 }
  ' "$guide" | grep '' || { echo "FAIL - the guide has no sample $3 in $2 under '$1'" >&2; exit 1; }
}

# expect_block <description> <heading> <n>: the last output is this sample of the guide, line by line.
expect_block() {
  local printed="$output"
  check "$1" 0 diff <(block "$2" text "$3") <(printf '%s\n' "$printed")
}

first="Your first check"
rust="Write it in Rust"

python="$scratch/headers"
mkdir "$python"
block "$first" python 1 >"$python/headers"
chmod +x "$python/headers"
block "$first" toml 1 >"$python/extension.toml"
block "$first" toml 2 >"$python/cases.toml"
block "$first" toml 3 >"$python/settings.toml"

check "yw can plug the program in" 0 "$yw" extension check "$python/extension.toml"
expect_block "and says of it what the guide shows" "$first" 1
check "the program judges the cases as they say" 0 "$yw" extension test "$python/extension.toml"
expect_block "and yw says what the guide shows" "$first" 2

widgets="$(new_repo widgets)"
echo 'print("Hello")' >"$widgets/hello.py"
git -C "$widgets" add hello.py
git -C "$widgets" commit -q -m "Greet"
check "a file without a licence breaks the rule" 1 \
  "$yw" extension call "$python/extension.toml" --tree "$widgets" --settings "$python/settings.toml"
commit="$(git -C "$widgets" rev-parse HEAD)" shown="<the commit that was judged>"
output="${output/$commit/$shown}"
expect_block "and yw says where, as the guide shows" "$first" 3

crate="$scratch/module"
mkdir -p "$crate/src"
block "$rust" rust 1 >"$crate/src/main.rs"
block "$rust" toml 1 >"$crate/extension.toml"
cp "$python/cases.toml" "$crate/cases.toml"
# The kit is the one of this repository, with the versions that it is built with here.
cat >"$crate/Cargo.toml" <<TOML
[package]
name = "headers"
version = "1.0.0"
edition = "2024"

[dependencies]
serde = { version = "1", features = ["derive"] }
yw-extension-kit = { path = "$root/crates/extension-kit" }
TOML
cp "$root/Cargo.lock" "$crate/Cargo.lock"
built="$(sed -n 's/^module = "target\/\(.*\)"$/\1/p' "$crate/extension.toml")"
build() {
  cargo build --quiet --release --target wasm32-wasip1 --target-dir "$root/target" "$@"
}
check "the module of the guide builds" 0 build --manifest-path "$crate/Cargo.toml"
mkdir -p "$crate/target/$(dirname "$built")"
cp "$root/target/$built" "$crate/target/$built"
check "the module judges the cases as they say" 0 "$yw" extension test "$crate/extension.toml"
expect_output "and all of them" "example.headers 1.0.0: 3 of 3 cases in order."

check "the check that yw has judges them the same" 0 "$yw" extension test yw.headers --cases "$python/cases.toml"
expect_output "and all of them" "3 of 3 cases in order."

finish
