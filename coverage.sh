#!/bin/sh
# Fails when the tests cover less than 90% of the lines. Needs cargo-llvm-cov.
cd "$(dirname "$0")/.." && exec cargo llvm-cov -p rexkit-jukebox --fail-under-lines 90 "$@"
