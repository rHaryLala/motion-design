#!/bin/sh
# Fabrique le .exe Windows depuis Linux et son archive dans dist/.
# Outils : rustup target add x86_64-pc-windows-gnu ; apt install g++-mingw-w64-x86-64-posix zip
set -eu
cd "$(dirname "$0")/.."
t=x86_64-pc-windows-gnu
cxx=x86_64-w64-mingw32-g++-posix
export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc-posix CXX_x86_64_pc_windows_gnu=$cxx
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=$cxx
# La bibliothèque C++ est intégrée : aucun Windows ne la fournit.
export CXXSTDLIB_x86_64_pc_windows_gnu=static=stdc++
libs=$(dirname "$($cxx -print-file-name=libstdc++.a)")
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-L native=$libs -C link-arg=-static"
cargo build --release --target $t -p motion-app
exe=target/$t/release/MotionDesign.exe
# Une DLL absente de Windows empêcherait le démarrage : on refuse de livrer.
if x86_64-w64-mingw32-objdump -p "$exe" | grep -iE 'DLL Name: (lib|.*pthread)'; then
    echo "DLL étrangère à Windows, voir ci-dessus" >&2
    exit 1
fi
mkdir -p dist
cp "$exe" dist/
cp LISEZMOI.txt dist/ 2>/dev/null || true
(cd dist && rm -f MotionDesign-Windows.zip && zip -q -9 MotionDesign-Windows.zip MotionDesign.exe $(ls LISEZMOI.txt 2>/dev/null))
ls -l dist
