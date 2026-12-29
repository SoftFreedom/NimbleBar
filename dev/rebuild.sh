#!/usr/bin/env bash
# Rebuild NimbleBar while it runs, and switch the running bar to the new build.
#
# cargo can't overwrite a running exe, but Windows lets it be renamed, so the
# running pair is moved aside first. The running bar then restarts itself
# (`--restart`): it starts the exe at its own original path, which is now the
# new build. Old copies are deleted once nothing holds them.
#
#   dev/rebuild.sh            build, restart
#   dev/rebuild.sh --shot X   ...then save shots (bar | flyout | settings | all)
set -euo pipefail
cd "$(dirname "$0")/.."
rel=target/release
ts=$(date +%Y%m%d-%H%M%S)
for exe in nimblebar nimblebar-guard; do
    [ -f "$rel/$exe.exe" ] && mv "$rel/$exe.exe" "$rel/old-$exe-$ts.exe"
done
if ! cargo build --release 2>&1 | grep -E "^(warning|error)|-->|Finished"; then :; fi
if [ ! -f "$rel/nimblebar.exe" ]; then
    echo "build failed; putting the previous exes back"
    for exe in nimblebar nimblebar-guard; do mv "$rel/old-$exe-$ts.exe" "$rel/$exe.exe"; done
    exit 1
fi
"$rel/nimblebar.exe" --restart || echo "no running NimbleBar; start it with: explorer.exe $(cygpath -w "$rel/nimblebar.exe")"
sleep 3
rm -f "$rel"/old-nimblebar-*.exe 2>/dev/null || true
grep -a "started: build" "$rel/data/nimblebar.log" | tail -1
if [ "${1:-}" = "--shot" ]; then
    "$rel/nimblebar.exe" --shot "${2:-all}"
fi
