#!/usr/bin/env bash

MALLOC_CONF="thp:always,metadata_thp:always" cargo b --release
perf record -C 0-11 --call-graph=dwarf "$CARGO_TARGET_DIR"/release/onebrc "$@"
