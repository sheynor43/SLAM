#!/usr/bin/env bash
# Runs a command (usually cargo) so that the machine stays usable:
# two hardware threads stay free, memory is capped below the total,
# CPU and disk get the lowest priority. Override the number of free
# threads with SLAM_FREE_THREADS; disable all limits with SLAM_LOWPRIO=0.
set -euo pipefail

if [[ "${SLAM_LOWPRIO:-1}" == "0" ]]; then
  exec "$@"
fi

threads=$(nproc)
free=${SLAM_FREE_THREADS:-2}
jobs=$((threads - free))
((jobs < 1)) && jobs=1

export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-$jobs}
export NEXTEST_TEST_THREADS=${NEXTEST_TEST_THREADS:-$jobs}
export RUST_TEST_THREADS=${RUST_TEST_THREADS:-$jobs}

prio=(nice -n 19)
command -v ionice &>/dev/null && prio+=(ionice -c 3)

if command -v systemd-run &>/dev/null &&
  systemd-run --user --scope --quiet true &>/dev/null; then
  exec systemd-run --user --scope --quiet \
    -p "CPUQuota=$((jobs * 100))%" \
    -p MemoryHigh=75% -p MemoryMax=85% \
    "${prio[@]}" "$@"
fi
exec "${prio[@]}" "$@"
