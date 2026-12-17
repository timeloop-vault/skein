#!/usr/bin/env bash
# Packages the standalone skeind host (#993) as a tar.gz:
#   skeind-<ver>-<label>/{skeind, harness-config/, units/}
# Linux and macOS only. Works with GNU and BSD tar/cp. No signing here.
set -euo pipefail

usage() {
	echo "usage: $0 --version <ver> --label <linux-x86_64|macos-aarch64> --binary <path to skeind> --out <dir>" >&2
	exit 2
}

version=""
label=""
binary=""
out=""
while [ $# -gt 0 ]; do
	case "$1" in
	--version | --label | --binary | --out)
		[ $# -ge 2 ] || usage
		case "$1" in
		--version) version="$2" ;;
		--label) label="$2" ;;
		--binary) binary="$2" ;;
		--out) out="$2" ;;
		esac
		shift 2
		;;
	*) usage ;;
	esac
done

[ -n "$version" ] && [ -n "$label" ] && [ -n "$binary" ] && [ -n "$out" ] || usage
case "$label" in
linux-x86_64 | macos-aarch64) ;;
*) usage ;;
esac

if [ ! -f "$binary" ] || [ ! -s "$binary" ]; then
	echo "error: binary '$binary' is missing or empty (a zero-byte placeholder must never be packaged)" >&2
	exit 2
fi

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
config_src="$repo_root/app/src-tauri/harness-config"
units_src="$repo_root/packaging/skeind-host"

name="skeind-${version}-${label}"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

mkdir -p "$stage/$name/harness-config" "$stage/$name/units" "$out"
cp "$binary" "$stage/$name/skeind"
chmod 0755 "$stage/$name/skeind"
cp -R "$config_src/." "$stage/$name/harness-config/"
cp "$units_src/skeind.service" "$units_src/com.timeloop-vault.skeind.plist" "$stage/$name/units/"

out_abs="$(cd "$out" && pwd)"
archive="$out_abs/$name.tar.gz"
export COPYFILE_DISABLE=1
tar -czf "$archive" -C "$stage" "$name"
echo "$archive"
