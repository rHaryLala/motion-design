#!/bin/sh
# Écrit les nouveautés d'une version, prises dans NOUVEAUTES.md. Échoue s'il n'y en a pas.
# Pendant une publication, ne rien changer dans .github/workflows : GitHub refuse de publier un commit dont les
# automatismes ne sont plus ceux de la branche (erreur 403 à la toute dernière étape).
set -eu
cd "$(dirname "$0")/.."
notes=$(awk -v v="## $1" '$0 == v { on = 1; next } /^## / { on = 0 } on && NF' NOUVEAUTES.md)
[ -n "$notes" ] || { echo "NOUVEAUTES.md ne dit rien de la version $1" >&2; exit 1; }
printf '%s\n' "$notes"
