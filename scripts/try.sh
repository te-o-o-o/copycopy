#!/bin/sh
# Builds this checkout and runs it beside the installed copycopy without
# touching it: a copy in target/try, in portable mode, with its own settings and
# its own history. Quit it from its settings, or with `scripts/try.sh --quit`.
#
# One switch still reaches the system: "Start with the session" would point the
# login entry at this copy, so leave it off here.
set -e
cd "$(dirname "$0")/.."
dir="$PWD/target/try"
if [ "$1" = "--quit" ]; then
    exec "$dir/copycopy" --demo --quit
fi
cargo build --release -p copycopy
mkdir -p "$dir"
# One left running would answer in place of the new build. It saves its settings
# on the way out, hence the wait.
[ ! -x "$dir/copycopy" ] || { "$dir/copycopy" --demo --quit && sleep 2; } >/dev/null 2>&1 || true
# Afresh each time, so it opens as a first launch does. Not the installed copy's
# shortcut, which would open both.
printf 'hotkey = "Ctrl+Alt+V"\n' > "$dir/copycopy.conf"
# Removed first: macOS kills a signed binary overwritten in place.
rm -f "$dir/copycopy"
cp target/release/copycopy "$dir/copycopy"
exec "$dir/copycopy" --demo --open "$@"
