#!/usr/bin/env bash

cargo b --release
time "$CARGO_TARGET_DIR"/release/onebrc "$@"
