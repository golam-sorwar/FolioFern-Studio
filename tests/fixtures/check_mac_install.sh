#!/bin/bash
# Exercise the real commit step without touching Applications or downloading anything.
set -euo pipefail
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
sed '/^main() {/,$d' packaging/install-mac.sh > "$work/functions.sh"
source "$work/functions.sh"
cd "$work"
file=QuireHut-macos-intel.dmg
echo download > "$file"
echo different > "other  $file"
shasum -a 256 "other  $file" > sums
if verify_image "$file"; then echo "Accepted a filename suffix" >&2; exit 1; fi
shasum -a 256 "$file" >> sums
verify_image "$file"
shasum -a 256 "$file" >> sums
if verify_image "$file"; then echo "Accepted duplicate checksums" >&2; exit 1; fi
shasum -a 256 "$file" > sums
echo changed >> "$file"
if verify_image "$file"; then echo "Accepted a changed download" >&2; exit 1; fi
echo "Image identity and checksum checks passed."

app="$work/QuireHut.app"
stage="$work/Üser's staged.app"
mkdir "$stage"
echo first > "$stage/version"
commit_bundle "$stage" "$app" ""
mkdir "$stage"
echo second > "$stage/version"
# A competing first installation must not be overwritten.
if commit_bundle "$stage" "$app" "" 2>/dev/null; then exit 1; fi
original=$(stat -f '%d:%i:%c' "$app")
mv "$app" previous
mkdir "$app"
echo other > "$app/version"
if commit_bundle "$stage" "$app" "$original"; then exit 1; fi
test "$(cat "$app/version")" = other
mv "$app" other
mv previous "$app"
original=$(stat -f '%d:%i:%c' "$app")
# Hold the same bundle lock as a competing installer. Exiting must release it.
python3 - "$stage" "$app" "$original" <<'PY'
import fcntl, os, subprocess, sys
fd = os.open(sys.argv[2], os.O_RDONLY)
fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
call = 'source ./functions.sh; commit_bundle "$1" "$2" "$3"'
result = subprocess.run(["bash", "-c", call, "bash", *sys.argv[1:]], capture_output=True, timeout=10)
if result.returncode == 0 or b"Could not lock the installed app" not in result.stderr:
    raise SystemExit(f"Unexpected concurrent install result: {result}")
PY
# Simulate abrupt exit just before or after the single commit operation.
for point in before after; do
  (
    if [ "$point" = after ]; then commit_bundle "$stage" "$app" "$original"; fi
    exit 75
  ) && exit 1 || test "$?" = 75
  if [ "$point" = before ]; then
    test "$(cat "$app/version")" = first
  else
    test "$(cat "$app/version")" = second
    test "$(cat "$stage/version")" = first
  fi
done
echo "Exclusive install, concurrent replacement and interrupted upgrade passed."
