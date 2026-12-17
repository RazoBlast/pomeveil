set -eu
umask 077
bin=$1
conf=$2
mkdir -p "$(dirname "$conf")"
key="secret-tool lookup application pomeveil service drive"
if [ ! -s "$conf" ]; then
    if ! $key >/dev/null 2>&1; then
        openssl rand -hex 32 | tr -d '\n' | secret-tool store --label='Pomeveil Drive configuration' application pomeveil service drive
    fi
    $key >/dev/null
    "$bin" config touch --config "$conf"
    "$bin" config encryption set --config "$conf" --password-command "$key"
fi
grep -q '^RCLONE_ENCRYPT_V0:' "$conf" || { echo "Configuration encryption unavailable. Sign-in cancelled."; exit 1; }
echo 'Pomeveil · iCloud Drive'
echo 'Choose Drive (the default). Sign in directly with rclone using your Apple Account and two-factor authentication.'
echo 'Do not use the app-specific password for Calendar.'
if "$bin" listremotes --config "$conf" --password-command "$key" --type iclouddrive --exact | grep -qx 'drive:'; then
    "$bin" config reconnect drive: --config "$conf" --password-command "$key"
else
    "$bin" config create drive iclouddrive --all --no-output --config "$conf" --password-command "$key"
fi
echo 'Return to Pomeveil and select Connect.'
