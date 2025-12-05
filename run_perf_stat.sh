#!/usr/bin/env bash

MALLOC_CONF="thp:always,metadata_thp:always" cargo b --release
perf stat -C 0-11 -d -d "$CARGO_TARGET_DIR"/release/onebrc "$@"
