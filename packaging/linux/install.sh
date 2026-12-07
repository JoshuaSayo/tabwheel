#!/bin/sh
# Installs TabWheel for the current user (no sudo): the binary in ~/.local/bin, plus a menu entry
# and icon. Run it from the folder you unpacked. Uninstall with: ./install.sh --uninstall
set -e
here=$(cd "$(dirname "$0")" && pwd)
bin="$HOME/.local/bin"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
icons="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps"

if [ "$1" = "--uninstall" ]; then
  "$bin/tabwheel" --quit 2>/dev/null || true
  rm -f "$bin/tabwheel" "$apps/tabwheel.desktop" "$icons/tabwheel.png" "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/tabwheel.desktop"
  echo "TabWheel removed. Your settings are in ${XDG_CONFIG_HOME:-$HOME/.config}/tabwheel (delete that folder to remove them too)."
  exit 0
fi

mkdir -p "$bin" "$apps" "$icons"
"$bin/tabwheel" --quit 2>/dev/null || true
install -m 755 "$here/tabwheel" "$bin/tabwheel"
install -m 644 "$here/tabwheel.png" "$icons/tabwheel.png"
sed "s|^Exec=.*|Exec=$bin/tabwheel|" "$here/tabwheel.desktop" > "$apps/tabwheel.desktop"
echo "Installed to $bin/tabwheel. Starting it now; it's also in your app menu as TabWheel."
nohup "$bin/tabwheel" >/dev/null 2>&1 &
