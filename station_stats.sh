#!/bin/bash
# station_stats.sh

cut -d';' -f1 data/measurements.txt | sort -u | awk '
  {
      len = length($0)
      sum += len
      if (NR == 1) {
          min = max = len
      }
      if (len < min) min = len
      if (len > max) max = len
  }
  END {
      printf "Station name length statistics (unique names: %d):\n", NR
      printf "  Min:  %d\n", min
      printf "  Max:  %d\n", max
      printf "  Mean: %.2f\n", sum/NR
  }'
