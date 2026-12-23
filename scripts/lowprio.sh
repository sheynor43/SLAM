#!/usr/bin/env bash
# Runs a command (usually cargo) so that the machine stays usable:
# at most four jobs, memory capped at half of the total with little swap,
# CPU and disk at the lowest priority. Override the number of jobs with
# SLAM_JOBS; disable all limits with SLAM_LOWPRIO=0.
# Only one wrapped command runs at a time on the machine (a shared lock file), so two
# working copies never build at once; the second waits. SLAM_BUILD_LOCK=0 skips the lock
# (for running an already built binary).
set -euo pipefail

if [[ "${SLAM_BUILD_LOCK:-1}" != "0" && -z "${SLAM_BUILD_LOCK_HELD:-}" ]] && command -v flock &>/dev/null; then
  exec 9>"${TMPDIR:-/tmp}/slam-build.lock"
  if ! flock -n 9; then
    echo "lowprio: another build is running, waiting..." >&2
    flock 9
  fi
  export SLAM_BUILD_LOCK_HELD=1
fi

if [[ "${SLAM_LOWPRIO:-1}" == "0" ]]; then
  exec "$@"
fi

# More linkers at once fill the memory and the whole machine stalls.
jobs=${SLAM_JOBS:-4}
half=$(($(nproc) / 2))
((jobs > half)) && jobs=$half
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
    -p MemoryHigh=40% -p MemoryMax=50% -p MemorySwapMax=2G -p IOWeight=10 \
    "${prio[@]}" "$@"
fi
exec "${prio[@]}" "$@"
