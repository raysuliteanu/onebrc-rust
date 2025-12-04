#!/usr/bin/env bash

cargo b --release
perf record -C 0-11 --call-graph=dwarf "$CARGO_TARGET_DIR"/release/onebrc "$@"
