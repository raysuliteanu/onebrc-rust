#!/usr/bin/env bash

cargo b --release
perf record --call-graph=dwarf "$CARGO_TARGET_DIR"/release/onebrc "$@"
