#!/usr/bin/env bash
# Compress a folder into the parts <folder>.tar.zst/NNN and delete the folder, or restore the
# folder from the parts and delete <folder>.tar.zst. Each part is at most part-size (default 10M),
# below the GitHub file size limit. The same content always gives the same parts. New files
# at the end of the sorted folder change only the last part, so git stores little again.
#
# Usage:
#   scripts/archive.sh compress <folder> [part-size]
#   scripts/archive.sh decompress <folder>
#
# Examples:
#   scripts/archive.sh compress fuzz-reports/0.7.2/traces
#   scripts/archive.sh compress fuzz-reports/0.7.2/traces 20M
#   scripts/archive.sh decompress fuzz-reports/0.7.2/traces
#
# compress requires GNU tar, GNU coreutils and zstd. decompress requires tar and zstd.

set -euo pipefail

usage() {
    echo "usage: $0 compress <folder> [part-size] | decompress <folder>" >&2
    exit 1
}

fail() {
    echo "error: $*" >&2
    exit 1
}

tar_folder() {
    tar -C "$parent" -cf - --format=gnu --sort=name --mtime=@0 \
        --owner=0 --group=0 --numeric-owner --mode=u=rwX,go=rX "$name"
}

compress() {
    local part_size=$1
    [ -d "$folder" ] || fail "$folder is not a folder"
    [ ! -e "$archive" ] || fail "$archive already exists"
    tmp=$(mktemp -d "$parent/.compress.XXXXXX")
    trap 'rm -rf "$tmp"' EXIT
    mkdir "$tmp/parts"

    echo "compressing $folder ($(du -sh --apparent-size "$folder" | cut -f1)) into $part_size parts"
    tar_folder | zstd -19 --long=27 -T0 "$zstd_display" \
        | split -b "$part_size" -d -a 3 - "$tmp/parts/"

    echo "checking the parts"
    # The folder is deleted below, so check that the parts give back the exact archive.
    [ "$(tar_folder | sha256sum)" = "$(cat "$tmp/parts"/* | zstd -dq | sha256sum)" ] \
        || fail "the parts do not match $folder"

    mv "$tmp/parts" "$archive"
    rm -rf "$folder"
    ls -l "$archive"
}

decompress() {
    [ ${#parts[@]} -gt 0 ] || fail "no parts in $archive"
    [ -z "$(find "$archive" -mindepth 1 -not -name '[0-9][0-9][0-9]')" ] \
        || fail "$archive holds files that are not parts"
    [ ! -e "$folder" ] || fail "$folder already exists"
    tmp=$(mktemp -d "$parent/.decompress.XXXXXX")
    trap 'rm -rf "$tmp"' EXIT

    echo "decompressing ${#parts[@]} parts into $folder"
    cat "${parts[@]}" | zstd -d "$zstd_display" | tar -C "$tmp" -xmf -
    mv "$tmp/$name" "$folder"
    rm -r "$archive"
    echo "restored $folder"
}

[ $# -ge 2 ] || usage
command=$1
parent=$(dirname "$2")
name=$(basename "$2")
folder=$parent/$name
archive=$folder.tar.zst
shopt -s nullglob
parts=("$archive"/[0-9][0-9][0-9])
shopt -u nullglob
# The progress counter is only for a terminal: in a log file it is noise.
zstd_display=-q
[ -t 2 ] && zstd_display=--progress

case $command in
    compress)
        [ $# -le 3 ] || usage
        compress "${3:-10M}"
        ;;
    decompress)
        [ $# -eq 2 ] || usage
        decompress
        ;;
    *)
        usage
        ;;
esac
