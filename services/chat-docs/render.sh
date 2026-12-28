#!/bin/sh
# Turns files into pictures with LibreOffice: render.sh OUTPUT_DIR FILE...
# Needs soffice and pdftoppm. Pages are named after the folder and the file.
set -eu
target=$1
shift
mkdir -p "$target"
# A profile of its own, so that a running LibreOffice is left alone.
profile=$(mktemp -d)
trap 'rm -rf "$profile"' EXIT
for file; do
    name=$(basename "$(dirname "$file")")-$(basename "$file" | tr . -)
    soffice "-env:UserInstallation=file://$profile" --headless --convert-to pdf \
        --outdir "$profile/pdf" "$file" >/dev/null 2>&1 || true
    pdf=$profile/pdf/$(basename "${file%.*}").pdf
    if [ ! -f "$pdf" ]; then
        echo "LibreOffice cannot open $file" >&2
        continue
    fi
    pdftoppm -r 60 -png "$pdf" "$target/$name"
    rm "$pdf"
done
ls "$target"
