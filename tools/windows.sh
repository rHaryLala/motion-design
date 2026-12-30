#!/bin/sh
# Fabrique le programme Windows depuis Linux, son installateur, et de quoi le mettre à jour, dans dist/.
# Outils : rustup target add x86_64-pc-windows-gnu ; apt install g++-mingw-w64-x86-64-posix nsis zip
set -eu
cd "$(dirname "$0")/.."
t=x86_64-pc-windows-gnu
cxx=x86_64-w64-mingw32-g++-posix
export CC_x86_64_pc_windows_gnu="$PWD/tools/gcc-windows.sh" CXX_x86_64_pc_windows_gnu=$cxx
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$cxx
# L'encodeur AAC définit deux fois une fonction avec ce compilateur ; ses types « LP64 » l'évitent.
export CFLAGS_x86_64_pc_windows_gnu=-D__LP64__
# La bibliothèque C++ est intégrée : aucun Windows ne la fournit.
export CXXSTDLIB_x86_64_pc_windows_gnu=static=stdc++
libs=$(dirname "$($cxx -print-file-name=libstdc++.a)")
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-L native=$libs -C link-arg=-static"
# Toujours dans ce dossier, avec les réglages du projet : sinon on emballerait un ancien .exe.
export CARGO_TARGET_DIR="$PWD/target"
unset $(env | sed -n 's/^\(CARGO_PROFILE_[A-Z0-9_]*\)=.*/\1/p') CARGO_INCREMENTAL 2>/dev/null || true
cargo build --release --target $t -p motion-app
# « sh tools/windows.sh essais » : aussi les essais de la carte graphique et de la mise à jour, pour un vrai Windows.
if [ "${1:-}" = essais ]; then
    mkdir -p dist
    for e in motion-core:essais motion-update:essais-maj; do
        essai=$(cargo test --release --no-run --target $t -p "${e%:*}" --lib 2>&1 | tee /dev/stderr | sed -n 's/.*(\(.*\.exe\)).*/\1/p')
        cp "$essai" "dist/${e#*:}.exe"
    done
fi
exe=target/$t/release/Hetsika.exe
# Une DLL absente de Windows empêcherait le démarrage : on refuse de livrer.
if x86_64-w64-mingw32-objdump -p "$exe" | grep -iE 'DLL Name: (lib|.*pthread)'; then
    echo "DLL étrangère à Windows, voir ci-dessus" >&2
    exit 1
fi
mkdir -p dist
cp "$exe" dist/
cp LISEZMOI.txt dist/
# Le Bloc-notes a besoin de la marque d'encodage et des fins de ligne de Windows.
{ printf '\357\273\277'; sed 's/$/\r/' LICENCES.txt; } > dist/LICENCES.txt
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
# Un seul fichier dans l'archive : on l'ouvre, puis on ouvre l'installateur, sans rien extraire.
setup="Installer Hetsika.exe"
rm -f dist/*-windows.maj dist/Hetsika-Windows.zip "dist/$setup"
makensis -V2 -INPUTCHARSET UTF8 -DVERSION="$version" -DSORTIE="../dist/$setup" tools/installateur.nsi
(cd dist && zip -q -1 Hetsika-Windows.zip "$setup")
# De quoi mettre à jour un programme déjà installé.
cargo run --release -q -p motion-update --bin paquet -- faire "$version" dist/Hetsika.exe Hetsika.exe "dist/Hetsika-$version-windows.maj"
ls -l dist
