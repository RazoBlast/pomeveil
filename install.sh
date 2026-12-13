#!/bin/sh
set -eu
cd "$(dirname "$0")"
python3 -m venv .sync-env
.sync-env/bin/python -m pip install -r sync-requirements.txt
sh fetch-products.sh
cargo build --release --locked --target-dir target
bin="$HOME/.local/bin"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
app=io.orchard.Desktop
install -Dm755 target/release/orchard "$bin/orchard"
install -Dm644 assets/orchard.svg "$data/icons/hicolor/scalable/apps/$app.svg"
mkdir -p "$data/applications"
cat > "$data/applications/$app.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Orchard
Comment=Check Apple device connections on Linux
Exec="$bin/orchard"
Icon=$app
Terminal=false
Categories=Utility;GTK;
StartupWMClass=$app
Keywords=AirPods;iPhone;Notes;Clipboard;
EOF
if command -v update-desktop-database >/dev/null; then
    update-desktop-database "$data/applications"
fi
