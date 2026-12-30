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

# Pas de version dans le nom : la mise à jour garde le nom du fichier, il deviendrait faux.
# Celle d'avant reste dans dist/precedente/, pour revenir en arrière.
built="target/$target/release/tarkov-raidbook.exe"
exe=dist/tarkov-raidbook.exe
mkdir -p dist/precedente
if [ -f "$exe" ] && ! cmp -s "$built" "$exe"; then
  mv -f "$exe" dist/precedente/
fi
cp "$built" "$exe"

[ -n "$keep" ] || cargo clean

echo
echo "Prêt : $exe ($version)"
sha256sum "$exe" | cut -d' ' -f1
if [ -n "$(git status --porcelain)" ]; then
  echo "Pas encore commité :"
  git status --short
fi
