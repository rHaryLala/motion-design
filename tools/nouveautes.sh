#!/bin/sh
# Écrit les nouveautés d'une version, prises dans NOUVEAUTES.md. Échoue s'il n'y en a pas.
set -eu
cd "$(dirname "$0")/.."
notes=$(awk -v v="## $1" '$0 == v { on = 1; next } /^## / { on = 0 } on && NF' NOUVEAUTES.md)
[ -n "$notes" ] || { echo "NOUVEAUTES.md ne dit rien de la version $1" >&2; exit 1; }
printf '%s\n' "$notes"
