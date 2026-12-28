#!/bin/sh
# Fabrique l'application Mac et son image disque dans dist/. Se lance sur un Mac, voir .github/workflows/mac.yml.
# Outils : rustup target add aarch64-apple-darwin x86_64-apple-darwin ; brew install nasm
set -eu
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=11.0
export CARGO_TARGET_DIR="$PWD/target"
# Les Mac récents (puce Apple) et les anciens (Intel) : le même fichier convient aux deux.
bins=
for t in aarch64-apple-darwin x86_64-apple-darwin; do
    cargo build --release --target $t -p motion-app
    bins="$bins target/$t/release/Hetsika"
done
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
box=dist/mac
app="$box/Hetsika.app"
rm -rf "$box" dist/Hetsika-Mac.dmg dist/*-mac.maj
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create $bins -output "$app/Contents/MacOS/Hetsika"
cp crates/motion-voice/pieces/voix-*.bin crates/motion-core/models/*.bin "$app/Contents/Resources/"
# L'icône, dans toutes les tailles que demande le Finder.
icons=$(mktemp -d)/icone.iconset
mkdir "$icons"
for n in 16 32 128; do
    sips -z $n $n crates/motion-app/assets/icone-mac.png --out "$icons/icon_${n}x$n.png" >/dev/null
    sips -z $((n * 2)) $((n * 2)) crates/motion-app/assets/icone-mac.png --out "$icons/icon_${n}x$n@2x.png" >/dev/null
done
sips -z 256 256 crates/motion-app/assets/icone-mac.png --out "$icons/icon_256x256.png" >/dev/null
sips -z 512 512 crates/motion-app/assets/icone-mac.png --out "$icons/icon_256x256@2x.png" >/dev/null
sips -z 512 512 crates/motion-app/assets/icone-mac.png --out "$icons/icon_512x512.png" >/dev/null
cp crates/motion-app/assets/icone-mac.png "$icons/icon_512x512@2x.png"
iconutil -c icns "$icons" -o "$app/Contents/Resources/icone.icns"
cat > "$app/Contents/Info.plist" <<FIN
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Hetsika</string>
    <key>CFBundleDisplayName</key><string>Hetsika</string>
    <key>CFBundleIdentifier</key><string>local.hetsika</string>
    <key>CFBundleExecutable</key><string>Hetsika</string>
    <key>CFBundleIconFile</key><string>icone</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>CFBundleDevelopmentRegion</key><string>fr</string>
    <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.video</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
FIN
plutil -lint "$app/Contents/Info.plist"
# Signature locale : sans elle, une puce Apple refuse de lancer le programme. Celle d'Apple demande un compte payant.
codesign --force --sign - "$app"
codesign --verify --strict "$app"
# Une bibliothèque absente d'un Mac tout neuf empêcherait le démarrage : on refuse de livrer.
if otool -L "$app/Contents/MacOS/Hetsika" | grep '^	' | grep -vE '/usr/lib/|/System/Library/'; then
    echo "bibliothèque étrangère à macOS, voir ci-dessus" >&2
    exit 1
fi
cp LISEZMOI.txt LICENCES.txt "$box/"
ln -s /Applications "$box/Applications"
hdiutil create -quiet -volname "Hetsika" -srcfolder "$box" -format UDZO -ov dist/Hetsika-Mac.dmg
# De quoi mettre à jour une application déjà installée.
cargo run --release --target "$(rustc -vV | sed -n 's/^host: //p')" -p motion-update --bin paquet -- \
    faire "$version" "$app" "Hetsika.app/Contents/MacOS/Hetsika" "dist/Hetsika-$version-mac.maj"
ls -l dist
