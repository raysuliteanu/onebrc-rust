#!/usr/bin/env bash

perf stat -e page-faults,minor-faults,major-faults /home/ray/.cargo-target/release/onebrc data/measurements.txt
