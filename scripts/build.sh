#!/usr/bin/env bash
# Livraison locale : contrôles, .exe Windows dans dist/, puis nettoyage.
#   scripts/build.sh           tout, puis efface target/ s'il dépasse 15 Go
#   scripts/build.sh --keep    garde target/ quelle que soit sa taille
#   scripts/build.sh --clean   efface target/ dans tous les cas
set -euo pipefail
cd "$(dirname "$0")/.."

# Gardé d'une livraison à l'autre, target/ évite de recompiler les bibliothèques.
most=15 # Go
case "${1:-}" in
  "") ;;
  --keep) most= ;;
  --clean) most=0 ;;
  *) sed -n '2,5s/^# \{0,1\}//p' "$0"; exit 2 ;;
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

size=$(du -s --block-size=1M target | cut -f1)
if [ -n "$most" ] && [ "$size" -ge $((most * 1024)) ]; then
  cargo clean
else
  echo "target/ gardé : $size Mo"
fi

echo
echo "Prêt : $exe ($version)"
sha256sum "$exe" | cut -d' ' -f1
if [ -n "$(git status --porcelain)" ]; then
  echo "Pas encore commité :"
  git status --short
fi
