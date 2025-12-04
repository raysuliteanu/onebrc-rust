#!/bin/bash
# station_lookup_fast.sh

if [ $# -eq 0 ]; then
    echo "Usage: $0 <station_name>"
    exit 1
fi

STATION="$1"

rg "^${STATION};" data/measurements.txt | cut -d';' -f2 | awk '
  BEGIN { count = 0; sum = 0 }
  {
      temp = $1
      sum += temp
      count++
      if (count == 1) { min = max = temp }
      if (temp < min) min = temp
      if (temp > max) max = temp
  }
  END {
      if (count > 0) {
          printf "Station: %s\n  Count: %d\n  Min: %.1f\n  Mean: %.1f\n  Max: %.1f\n", "'"${STATION}"'", count, min, sum/count, max
      } else {
          printf "Station not found: %s\n", "'"${STATION}"'"
      }
  }'
