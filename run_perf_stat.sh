#!/usr/bin/env bash

cargo b --release
perf stat -C 0-11 -d -d "$CARGO_TARGET_DIR"/release/onebrc "$@"
