#!/usr/bin/env bash
set -euo pipefail

repo="abdullah-binmadhi/sportui"
channel="stable"

usage() {
  echo "Usage: $0 [--channel stable|rolling]"
}

while (($#)); do
  case "$1" in
    --channel)
      (($# >= 2)) || { usage >&2; exit 2; }
      channel="$2"
      shift 2
      ;;
    --help|-h)
      usage
      exit 0
      ;;
    *)
      usage >&2
      exit 2
      ;;
  esac
done

[[ "$channel" == stable || "$channel" == rolling ]] || {
  echo "Channel must be stable or rolling." >&2
  exit 2
}
[[ "$(uname -s)" == Darwin && "$(uname -m)" == arm64 ]] || {
  echo "This installer supports macOS Apple Silicon only." >&2
  exit 1
}
command -v curl >/dev/null && command -v python3 >/dev/null && command -v shasum >/dev/null || {
  echo "Install curl, Python 3, and shasum (provided by macOS), then retry." >&2
  exit 1
}

base_dir="${HOME}/.local/opt/sportui"
bin_dir="${HOME}/.local/bin"
launcher="${bin_dir}/sportui"
asset="sportui-macos-aarch64"
script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ -L "$(dirname "$base_dir")" || -L "$base_dir" || -L "$bin_dir" ||
      -L "${base_dir}/${asset}" || -L "${base_dir}/.sportui-installed" ]]; then
  echo "Refusing to use a symlinked SportUI install path." >&2
  exit 1
fi
if [[ "$channel" == stable ]]; then
  tag="$(curl --fail --location --silent --show-error \
    "https://api.github.com/repos/${repo}/releases/latest" |
    python3 -c 'import json,sys; print(json.load(sys.stdin)["tag_name"])')"
  [[ "$tag" =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] || {
    echo "GitHub returned an invalid stable release tag." >&2
    exit 1
  }
else
  tag="rolling"
fi

if [[ -e "$launcher" || -L "$launcher" ]]; then
  if [[ ! -L "$launcher" || "$(readlink "$launcher")" != "${base_dir}/${asset}" ||
        ! -f "${base_dir}/.sportui-installed" ]]; then
    echo "Refusing to overwrite an existing sportui command: $launcher" >&2
    echo "Remove or update the package that owns it first." >&2
    exit 1
  fi
fi
if command -v sportui >/dev/null 2>&1; then
  resolved="$(command -v sportui)"
  if [[ "$resolved" != "$launcher" && "$resolved" != "${base_dir}/${asset}" ]]; then
    echo "Refusing to replace existing sportui at $resolved (possibly package-managed)." >&2
    exit 1
  fi
fi
if [[ -e "$base_dir" && ! -f "${base_dir}/.sportui-installed" ]]; then
  echo "Refusing to install over a directory not marked as SportUI-owned: $base_dir" >&2
  exit 1
fi
if [[ -e "$base_dir" ]] &&
   ! python3 "${script_dir}/install_marker.py" "${base_dir}/.sportui-installed"; then
  exit 1
fi
if [[ -e "${base_dir}/${asset}" && ! -f "${base_dir}/${asset}" ]]; then
  echo "Refusing to overwrite a non-file at ${base_dir}/${asset}." >&2
  exit 1
fi

mkdir -p "$(dirname "$base_dir")" "$bin_dir"
stage="$(dirname "$base_dir")/.sportui-download-$$"
[[ ! -e "$stage" ]] || { echo "Staging path already exists: $stage" >&2; exit 1; }
mkdir "$stage"
backup_dir="$(dirname "$base_dir")/.sportui-backup-$$"
moved_existing=0
moved_new=0
created_launcher=0
committed=0
cleanup() {
  status=$?
  if [[ "$committed" != 1 ]]; then
    [[ "$created_launcher" != 1 ]] || rm -f -- "$launcher"
    if [[ "$moved_new" == 1 ]]; then
      rm -rf -- "$base_dir" ||
        echo "Could not remove the failed install at $base_dir" >&2
    fi
    if [[ "$moved_existing" == 1 && -d "$backup_dir" ]]; then
      if [[ -e "$base_dir" ]]; then
        echo "Previous install backup remains at $backup_dir" >&2
      elif ! mv "$backup_dir" "$base_dir"; then
        echo "Could not restore the previous install; backup remains at $backup_dir" >&2
      fi
    fi
  fi
  rm -rf -- "$stage"
  if [[ "$committed" == 1 && "$moved_existing" == 1 ]]; then
    rm -rf -- "$backup_dir" ||
      echo "Previous install backup remains at $backup_dir" >&2
  fi
  exit "$status"
}
trap cleanup EXIT

release_url="https://github.com/${repo}/releases/download/${tag}"
curl --fail --location --silent --show-error \
  "${release_url}/${asset}" --output "${stage}/${asset}"
curl --fail --location --silent --show-error \
  "${release_url}/SHA256SUMS.txt" --output "${stage}/SHA256SUMS.txt"
expected="$(awk -v name="$asset" '$2 == name { print $1 }' "${stage}/SHA256SUMS.txt")"
[[ "$expected" =~ ^[[:xdigit:]]{64}$ ]] || {
  echo "Release checksum manifest has no valid entry for $asset." >&2
  exit 1
}
actual="$(shasum -a 256 "${stage}/${asset}" | awk '{print $1}')"
[[ "$(printf '%s' "$actual" | tr '[:upper:]' '[:lower:]')" == \
   "$(printf '%s' "$expected" | tr '[:upper:]' '[:lower:]')" ]] || {
  echo "SHA-256 verification failed; nothing was installed." >&2
  exit 1
}
chmod 755 "${stage}/${asset}"

payload="${stage}/install"
mkdir "$payload"
install -m 755 "${stage}/${asset}" "${payload}/${asset}"
printf '%s\n' "$tag" > "${payload}/.sportui-installed"
[[ ! -e "$backup_dir" ]] || {
  echo "Backup path already exists: $backup_dir" >&2
  exit 1
}
if [[ -e "$base_dir" ]]; then
  moved_existing=1
  if ! mv "$base_dir" "$backup_dir"; then
    moved_existing=0
    echo "Could not move the existing SportUI install to its backup." >&2
    exit 1
  fi
fi
moved_new=1
if ! mv "$payload" "$base_dir"; then
  moved_new=0
  echo "Could not stage the new SportUI install." >&2
  exit 1
fi
if [[ ! -e "$launcher" && ! -L "$launcher" ]]; then
  ln -s "${base_dir}/${asset}" "${stage}/sportui"
  created_launcher=1
  mv "${stage}/sportui" "$launcher"
fi
committed=1
echo "Installed verified SportUI ${tag} (${channel}) at ${base_dir}/${asset}"
echo "Run: sportui"
[[ ":$PATH:" == *":${bin_dir}:"* ]] || echo "Add ${bin_dir} to PATH to use the sportui command."
echo "SportUI release binaries are not signed/notarized; do not bypass macOS security warnings."
