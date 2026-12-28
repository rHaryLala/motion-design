#!/bin/sh
# Compilateur C de `windows.sh` : le réglage voulu par l'encodeur AAC casse la bibliothèque de chiffrement, qui s'en passe.
case "$*" in
*aws-lc*) for a; do shift; [ "$a" = -D__LP64__ ] || set -- "$@" "$a"; done ;;
esac
exec x86_64-w64-mingw32-gcc-posix "$@"
