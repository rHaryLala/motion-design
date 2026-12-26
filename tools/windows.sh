#!/bin/sh
# Fabrique le .exe Windows depuis Linux et son archive dans dist/.
# Outils : rustup target add x86_64-pc-windows-gnu ; apt install g++-mingw-w64-x86-64-posix zip
set -eu
cd "$(dirname "$0")/.."
t=x86_64-pc-windows-gnu
cxx=x86_64-w64-mingw32-g++-posix
export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc-posix CXX_x86_64_pc_windows_gnu=$cxx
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
exe=target/$t/release/MotionDesign.exe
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
(cd dist && rm -f MotionDesign-Windows.zip && zip -q -9 MotionDesign-Windows.zip MotionDesign.exe LISEZMOI.txt LICENCES.txt)
ls -l dist
