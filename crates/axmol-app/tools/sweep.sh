#!/bin/sh
crate_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd) || exit 1
cargo run --quiet --manifest-path "$crate_dir/Cargo.toml" -- --screenshot /tmp/axmol_probe.png \
  --run "select all" \
  --run "select protein" --run "select het" --run "select solvent" \
  --run "select organic" --run "select inorganic" --run "select ions" \
  --run "select polymer" --run "select polymer.nucleic" --run "select nonpolymer" \
  --run "select chain A" --run "select chain C" --run "select resi 5-15 and elem C" \
  --run "select byres elem S" --run "select water" --run "select not polymer" \
  --run "dist 0 1" 2>&1 | grep -E "^[0-9]+ atoms|atoms selected|dist 0" | head -30
