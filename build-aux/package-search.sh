#!/usr/bin/env bash
set -euo pipefail
# Keep OCR's transitive libraries isolated from GTK's DLL search path.
cp /ucrt64/bin/tesseract.exe search-bin/
ldd /ucrt64/bin/tesseract.exe > search-bin/dependencies.txt
if grep -q 'not found' search-bin/dependencies.txt; then cat search-bin/dependencies.txt; exit 1; fi
awk '$3 ~ /^\/ucrt64\/bin\/.*\.dll$/ {print $3}' search-bin/dependencies.txt |
while read -r lib; do
    cp "$lib" search-bin/
    pkg=$(pacman -Qqo "$lib")
    name=$(echo "$pkg" | sed 's/^mingw-w64-ucrt-x86_64-//')
    if [[ -d "/ucrt64/share/licenses/$name" ]]; then
        mkdir -p "search-bin/licenses/$name"
        cp -r "/ucrt64/share/licenses/$name/." "search-bin/licenses/$name/"
    fi
done
rm search-bin/dependencies.txt
search-bin/tesseract.exe --tessdata-dir search-bin/tessdata --list-langs
