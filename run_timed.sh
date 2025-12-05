#!/usr/bin/env bash

MALLOC_CONF="thp:always,metadata_thp:always" cargo b --release
time "$CARGO_TARGET_DIR"/release/onebrc "$@"
