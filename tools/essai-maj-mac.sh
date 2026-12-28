#!/bin/sh
# Sur un Mac, après `mac.sh` et une fois l'application installée : une fausse version 9.9.9 sort, l'application la prend
# seule, redémarre d'un clic, puis s'ouvre directement dessus.
set -eu
cd "$(dirname "$0")/.."
site=$(mktemp -d)
mkdir -p "$site/latest/download" "$site/download/v9.9.9"
paquet() { cargo run --release -q --target "$(rustc -vV | sed -n 's/^host: //p')" -p motion-update --bin paquet -- "$@"; }
inner="Motion Design.app/Contents/MacOS/MotionDesign"
paquet faire 9.9.9 "dist/mac/Motion Design.app" "$inner" "$site/download/v9.9.9/essai.maj"
echo "Une nouveauté d'essai" > "$site/notes"
paquet annonce 9.9.9 "$site/notes" "mac=$site/download/v9.9.9/essai.maj" > "$site/latest/download/mise-a-jour.json"
python3 -I tools/site.py "$site" 8765 &
trap "kill $! 2>/dev/null" EXIT
running() { ps -axo pid=,comm= | grep "MotionDesign$" || true; }
photo() {
    screencapture -x "$1.png"
    sips -s format jpeg -s formatOptions 60 --resampleWidth 900 "$1.png" --out "$1.jpg" >/dev/null
    echo "=== $1"; base64 -b 120 -i "$1.jpg"; echo "=== fin $1"
}
pkill -x MotionDesign || true
sleep 2
launchctl setenv MOTION_DESIGN_ESSAI http://127.0.0.1:8765
open "/Applications/Motion Design.app"
card=
for i in $(seq 60); do
    card=$(find "$HOME/Library/Application Support" -path '*versions/9.9.9.json' 2>/dev/null | head -1)
    [ -z "$card" ] || break
    sleep 2
done
[ -n "$card" ] || { echo "rien ne s'est téléchargé"; photo maj-rien; exit 1; }
echo "prête : $card"; cat "$card"; echo
codesign --verify --strict "$(dirname "$card")/9.9.9/Motion Design.app"
sleep 3
photo maj-prete
running
# Le bouton est en haut à droite de la fenêtre, sous sa barre de titre.
where=$(osascript -e 'tell application "System Events" to tell (first process whose name contains "Motion") to get {position, size} of window 1' | tr -d ' ')
echo "fenêtre : $where"
x=$(echo "$where" | awk -F, '{print $1 + $3 - 304}')
y=$(echo "$where" | awk -F, '{print $2 + 28 + 56}')
cliclick "m:$x,$y" w:500 "c:$x,$y"
sleep 12
photo maj-relancee
running
running | grep -q "versions/9.9.9/$inner" || { echo "le bouton n'a pas relancé la nouvelle version"; exit 1; }
[ "$(running | wc -l)" -eq 1 ]
cat "$card"; echo
grep -q '"works":true' "$card"
# Fermée puis rouverte comme d'habitude, avec un projet.
pkill -x MotionDesign
sleep 3
open "/Applications/Motion Design.app"
sleep 8
running
running | grep -q "versions/9.9.9/$inner"
launchctl unsetenv MOTION_DESIGN_ESSAI
echo "mise à jour réussie"
