#!/usr/bin/env bash

cargo b --release
samply record --save-only -o prof.json "$CARGO_TARGET_DIR"/release/onebrc "$@"
