#!/usr/bin/env bash
# Livraison locale : contrôles, .exe Windows dans dist/, puis nettoyage.
#   scripts/build.sh          tout, puis efface target/ (jusqu'à 20 Go)
#   scripts/build.sh --keep   garde target/, pour recompiler vite pendant une mise au point
set -euo pipefail
cd "$(dirname "$0")/.."

keep=
case "${1:-}" in
  "") ;;
  --keep) keep=1 ;;
  *) sed -n '2,4s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac

target=x86_64-pc-windows-gnu
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release -p tmo-app --target "$target"
scripts/check-exe.py "target/$target/release/tarkov-raidbook.exe"

mkdir -p dist
exe="dist/tarkov-raidbook-$version.exe"
cp "target/$target/release/tarkov-raidbook.exe" "$exe"

# Les deux dernières versions suffisent : la nouvelle et celle d'avant, pour revenir en arrière.
ls -t dist/tarkov-*.exe | tail -n +3 | xargs -r rm --

[ -n "$keep" ] || cargo clean

echo
echo "Prêt : $exe"
sha256sum "$exe" | cut -d' ' -f1
if [ -n "$(git status --porcelain)" ]; then
  echo "Pas encore commité :"
  git status --short
fi
