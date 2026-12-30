#!/usr/bin/env bash
# A person tries yw in a repository of their own, with a real container program: what they made is there after a
# stop, and removing the trial leaves nothing of it.
#
#   scripts/tests/try.test.sh <yw> <docker|podman>
#
# The program has to hold the server's image of yw's own version already; with Podman, Docker has to be missing or
# connected to another computer, because yw takes the first of the two that it can use here.
set -euo pipefail

yw="$(realpath "$1")"
program="$2"

fail() {
  echo "FAIL ($program): $1" >&2
  exit 1
}

dir="$(mktemp -d)"
trap 'rm -rf "$dir"' EXIT
export YW_CONFIG_DIR="$dir/config" YW_STATE_DIR="$dir/state"
git init -q "$dir/widgets"
cd "$dir/widgets"

held() {
  "$program" ps --all --quiet --filter label=yw.try
  "$program" volume ls --quiet --filter label=yw.try
}

"$yw" try --yes --json | tee "$dir/first"
[ "$(held | wc -l)" -eq 2 ] || fail "it holds other than one container and one volume"
[ -z "$(git status --porcelain)" ] || fail "git lists a file"
"$yw" new 'Weigh a parcel'

"$yw" try --stop
if "$yw" whoami; then
  fail "the server answers after a stop"
fi
"$yw" try --yes --json >"$dir/second"
cmp "$dir/first" "$dir/second" || fail "it is another trial after a stop"
"$yw" items | grep -F 'Weigh a parcel' || fail "the item is gone after a stop"

"$yw" try --remove --yes
[ -z "$(held)" ] || fail "something is left: $(held)"
[ ! -e .yw.toml ] || fail "the settings file is left"
if grep -F '127.0.0.1' "$YW_CONFIG_DIR/credentials.toml"; then
  fail "the sign-in is left"
fi
echo "ok ($program)"
