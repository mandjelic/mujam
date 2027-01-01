#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Starts an installed Mujam without a screen and takes a picture of its window: try.sh PROGRAM PICTURE
# It fails when the program ends by itself or shows an empty window.
set -euo pipefail
program=$1
picture=$2

"$program" --version
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
export MUJAM_DATA_DIR=$folder/data MUJAM_CONFIG_DIR=$folder/config
# There is no graphics card.
export LIBGL_ALWAYS_SOFTWARE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1

# shellcheck disable=SC2016 # The inner shell reads these variables.
xvfb-run --auto-servernum --server-args='-screen 0 1000x900x24' dbus-run-session -- bash -c '
    "$1" "ذهب الطلاب إلى المكتبة" &
    sleep 15
    kill -0 $!
    import -window root "$2"
    kill $!
' try "$program" "$picture"

colors=$(identify -format '%k' "$picture")
echo "$picture has $colors colors."
[[ $colors -gt 50 ]]
