#!/usr/bin/env bash
set -euo pipefail

cargo build --release -p client      # build once, optimized
CLIENT=./target/release/client       # run the binary directly, not via cargo

for conns in 1 2 4 8 16 32 64; do
  for mix in "get:10;set:90" "get:50;set:50" "get:80;set:20"; do
    for rep in 1 2 3; do
      echo "conns=$conns mix=$mix rep=$rep"
      "$CLIENT" --connections "$conns" --requests 1000 --command-mix "$mix" --warmup 2
    done
  done
done
echo "all clients completed"
