#!/bin/sh
set -eu
cd "$(dirname "$0")"
mkdir -p .apple-art
check_image() {
    printf '%s  %s\n' "$1" "$2" | sha256sum --check --status
}
while read -r model hash url; do
    file=".apple-art/$model"
    if check_image "$hash" "$file" 2>/dev/null; then continue; fi
    temp=$(mktemp .apple-art/download.XXXXXXXX)
    if curl -q -fsS --proto '=https' --max-time 15 --max-filesize 2000000 "$url" -o "$temp" && check_image "$hash" "$temp"; then
        mv "$temp" "$file"
    else
        printf 'Apple artwork unavailable for %s. Using the bundled fallback.\n' "$model" >&2
        rm -f "$temp"
    fi
done < assets/apple-products.txt
