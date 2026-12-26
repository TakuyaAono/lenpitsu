#!/bin/sh
# Add Lenpitsu to the applications menu (only for you; no administrator rights needed).
# 連筆をアプリの一覧に加えます（自分だけ。管理者の権限は要りません）。
#
#   ./add-to-menu.sh            add / 加える（フォルダーを動かしたときは、もう一度）
#   ./add-to-menu.sh --remove   remove / 外す
set -eu

here=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
data=${XDG_DATA_HOME:-"$HOME/.local/share"}
entry=$data/applications/lenpitsu.desktop
icon=$data/icons/hicolor/256x256/apps/lenpitsu.png

refresh() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database -q "$data/applications" || true
    fi
}

case "${1:-}" in
    "") ;;
    --remove)
        rm -f -- "$entry" "$icon"
        refresh
        echo "Removed: $entry"
        exit 0
        ;;
    *)
        echo "usage: $0 [--remove]" >&2
        exit 2
        ;;
esac

if [ ! -x "$here/lenpitsu" ]; then
    echo "lenpitsu is not in $here" >&2
    exit 1
fi
case $here in
    *'
'*)
        echo "The folder name contains a line break: $here" >&2
        exit 1
        ;;
esac
# Escape as the desktop entry specification asks: first for the quoted argument, then for the value
exec_path=$(printf '%s' "$here/lenpitsu" | sed -e 's/[\\"`$]/\\&/g' -e 's/\\/\\\\/g' -e 's/%/%%/g')
mkdir -p -- "$(dirname -- "$entry")" "$(dirname -- "$icon")"
cp -- "$here/lenpitsu.png" "$icon"
cat > "$entry" <<EOF
[Desktop Entry]
Type=Application
Name=Lenpitsu
Name[ja]=連筆
Name[zh_CN]=Lenpitsu (連筆)
GenericName=Word Processor
GenericName[ja]=ワープロ
GenericName[zh_CN]=文字处理
Exec="$exec_path" %f
Icon=lenpitsu
Terminal=false
Categories=Office;WordProcessor;
StartupNotify=false
StartupWMClass=lenpitsu
EOF
refresh
echo "Added: $entry"
