#!/usr/bin/env bash

MALLOC_CONF="thp:always,metadata_thp:always" cargo b --release
samply record --save-only -o prof.json "$CARGO_TARGET_DIR"/release/onebrc "$@"
