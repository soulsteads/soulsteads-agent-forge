#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Keep this top-level block intact: a truncated stream cannot start the installer.
{
set -euo pipefail
die() { printf 'install: %s\n' "$*" >&2; exit 1; }
product='forge'
base='https://github.com/soulsteads/soulsteads-agent-forge'
executables='soulsteads-forge'
setup='https://github.com/soulsteads/soulsteads-agent-forge/blob/main/docs/install.md'
min_glibc='2.39'
source_verify='scripts/verify-platform.sh'
version= source=0 dry_run=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --help|-h)
      [[ $# -eq 1 && -z $version && $source == 0 && $dry_run == 0 ]] || die 'Use --help by itself.'
      printf 'Usage: install.sh [--version vX.Y.Z | --source] [--dry-run]\nDefault: install the latest stable GitHub release. --source builds official main locally.\nThis adapter accepts numeric vX.Y.Z tags, including explicitly selected published numeric-tag prereleases.\nAn incomplete prerelease requires jq; only its verified available platform archive can be installed.\nVerified releases upgrade a different safe executable only in the default user product location; source/custom locations are no-clobber.\nThe product wrapper may restart an already running matching Linux user service; stopped services are never started.\n'
      exit 0;;
    --version)
      [[ $# -ge 2 && -z $version && $source == 0 ]] || die 'Use one --version vX.Y.Z or --source.'
      version=$2
      [[ $version =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ && ${#version} -le 40 ]] || die 'Expected a numeric --version vX.Y.Z release supported by this product.'
      shift;;
    --source)
      [[ $source == 0 && -z $version ]] || die 'Use one --version vX.Y.Z or --source.'
      source=1;;
    --dry-run)
      [[ $dry_run == 0 ]] || die 'Use --dry-run once.'
      dry_run=1;;
    *) die 'Unknown option. Use --help.';;
  esac
  shift
done
case "$(uname -s):$(uname -m)" in
  Linux:x86_64) platform=linux-x86_64;;
  Linux:aarch64|Linux:arm64) platform=linux-aarch64;;
  Darwin:x86_64) platform=macos-x86_64;;
  Darwin:arm64) platform=macos-arm64;;
  *) die "Unsupported operating system or architecture. See $setup";;
esac
require() { command -v "$1" >/dev/null || die "Missing $1. Setup guide: $setup"; }
[[ ${HOME:-} == /* ]] || die 'HOME must be an absolute path.'
bin_dir=${SOULSTEADS_BIN_DIR:-$HOME/.soulsteads/bin}
bin_dir=${bin_dir%/}
[[ $bin_dir == /* && $bin_dir != / ]] || die 'SOULSTEADS_BIN_DIR must be absolute and user-owned.'
[[ $EUID != 0 ]] || die 'Run as your normal user, not root or sudo.'
require stat
if stat -c '%u %a %d:%i' / >/dev/null 2>&1; then
  stat_args=(-c '%u %a %d:%i')
else
  stat_args=(-f '%u %Lp %d:%i')
fi
install_directory() {
  local path=$1 action=${2:-check} rest part next parent=/ owner=0 mode metadata identity
  local error="Unsafe install directory: $path. Use an absolute user-owned path without symlink or group/world-writable components."
  if [[ $action == temp ]]; then
    error="Unsafe temporary directory: $path. Set TMPDIR to a private directory you own or use the system temporary directory."
  fi
  [[ $path == /* && $path != */ && $path != *//* && $path != *$'\n'* && $path != *$'\r'* ]] || die "$error"
  rest=${path#/}
  while [[ -n $rest ]]; do
    part=${rest%%/*}
    if [[ $rest == */* ]]; then rest=${rest#*/}; else rest=; fi
    [[ $part != . && $part != .. ]] || die "$error"
    next=${parent%/}/$part
    [[ ! -L $next ]] || die "$error"
    if [[ ! -e $next ]]; then
      [[ $owner == "$EUID" && $action != existing && $action != temp ]] || die "$error"
      if [[ $action == create ]]; then
        # Concurrent installs may have made the same directory. Check it below.
        mkdir -m 700 -- "$next" 2>/dev/null || [[ -d $next ]] || die "Cannot create install directory: $next"
      else
        parent=$next
        continue
      fi
    fi
    [[ -d $next && ! -L $next ]] || die "$error"
    metadata=$(stat "${stat_args[@]}" "$next") || die "$error"
    read -r owner mode identity <<< "$metadata"
    [[ $mode =~ ^[0-7]{1,4}$ && ( $owner == 0 || $owner == "$EUID" ) ]] || die "$error"
    # Only the download scratch parent may be a root-owned sticky directory.
    if [[ $action == temp && -z $rest && $owner == 0 ]] && (( (8#$mode & 01000) != 0 )); then return; fi
    (( (8#$mode & 0022) == 0 )) || die "$error"
    parent=$next
  done
  [[ $owner == "$EUID" ]] || die "$error"
  if [[ $action == create || $action == existing ]]; then printf '%s\n' "$identity"; fi
}
publish_file() (
  source=$1 directory=$2 mode=$3
  name=${source##*/}
  destination=$directory/$name
  identity=$(install_directory "$directory" create)
  cd -P -- "$directory"
  [[ $(stat "${stat_args[@]}" .) == *" $identity" ]] || die "Install directory changed: $directory"
  stage=$(mktemp -d ./.soulsteads-install.XXXXXXXX)
  trap 'rm -rf -- "$stage"' EXIT
  install -m "$mode" -- "$source" "$stage/$name"
  [[ $(install_directory "$directory" existing) == "$identity" ]] || die "Install directory changed: $directory"
  if ln -- "$stage/$name" . 2>/dev/null; then
    [[ ! -L $name && $name -ef $stage/$name && $(install_directory "$directory" existing) == "$identity" ]] \
      || die "Could not verify publication: $destination"
    return
  fi
  if [[ -f $name && ! -L $name && ( $mode != 0755 || -x $name ) ]] &&
    cmp -s -- "$source" "./$name" && [[ $(install_directory "$directory" existing) == "$identity" ]]; then
    return
  fi
  if [[ -e $name || -L $name ]]; then
    die "Refusing to overwrite $destination. Move the existing entry aside and retry if you want this release."
  fi
  die "Could not publish $destination. Check the destination permissions and filesystem."
)
# SPDX-License-Identifier: Apache-2.0
# Requires installer-common.sh's install_directory and caller's die/stat_args.
# Call ONLY after the selected official release, manifest, archive, platform
# and exact staged executable version have been verified. Never run the
# incumbent. Distinct-byte replacement is restricted to the canonical
# user-owned product pathname, not arbitrary custom installation directories.
# This validates the reserved location/metadata, not historic provenance.
verified_release_identity() {
  local file=$1 metadata owner bits links identity
  [[ -f $file && ! -L $file && -O $file && -x $file ]] || return 1
  metadata=$(stat -c '%u %a %h %d:%i' -- "$file" 2>/dev/null ||
             stat -f '%u %Lp %l %d:%i' "$file") || return 1
  read -r owner bits links identity <<< "$metadata"
  [[ $owner == "$EUID" && $bits =~ ^[0-7]{1,4}$ && $links == 1 &&
     $identity =~ ^[0-9]+:[0-9]+$ ]] || return 1
  (( (8#$bits & 07022) == 0 && (8#$bits & 0100) != 0 )) || return 1
  [[ -f $file && ! -L $file && -O $file ]] || return 1
  printf '%s\n' "$identity"
}

# stdout: exactly installed, unchanged, or replaced. An optional explicitly
# supplied before function runs only before distinct canonical replacement
# (destination, old identity, private source directory), stdout to stderr.
# An optional after function runs under the same lock for all successful
# publication outcomes (destination, status, private source directory).
# Its stdout becomes private .platform-release-guidance for the caller to
# print after success. Hooks may save private state in the source directory.
# No service is managed by default; adapters explicitly supply reviewed hooks.
publish_verified_release() (
  set -euo pipefail
  umask 077
  local source=$1 directory=$2 mode=$3 expected=$4 hook=${5:-} after=${6:-}
  local name=${source##*/} destination="$directory/$expected" source_dir="${source%/*}"
  local identity former current staged_identity result lock stage= source_mode
  local publication_attempted=0 published=0 callback code guidance
  [[ ( $expected =~ ^soulsteads-[a-z0-9][a-z0-9-]*$ || $expected == agent-computer ) && $name == "$expected" &&
     ( $mode == 0700 || $mode == 0755 ) && $source == /* &&
     -f $source && ! -L $source && -O $source && -s $source ]] ||
    die 'Expected the exact verified staged product executable.'
  [[ -d $source_dir && ! -L $source_dir && -O $source_dir &&
     $(cd -P -- "$source_dir" && pwd -P) == "$source_dir" ]] ||
    die 'The verified release staging directory must be private.'
  source_mode=$(stat -c '%a' -- "$source_dir" 2>/dev/null || stat -f '%Lp' "$source_dir") ||
    die 'Could not inspect the verified release staging directory.'
  [[ $source_mode =~ ^[0-7]{1,4}$ ]] && (( (8#$source_mode & 0077) == 0 )) ||
    die 'The verified release staging directory must be private.'
  for callback in "$hook" "$after"; do
    if [[ -n $callback ]]; then
      [[ $callback =~ ^[a-zA-Z_][a-zA-Z0-9_]*$ ]] && declare -F "$callback" >/dev/null ||
        die 'Configured verified release hook is unavailable.'
    fi
  done
  identity=$(install_directory "$directory" create)
  cd -P -- "$directory"
  [[ $(stat "${stat_args[@]}" .) == *" $identity" ]] ||
    die "Install directory changed: $directory"
  lock="./.${expected}.upgrade.lock"
  mkdir -m 700 -- "$lock" 2>/dev/null ||
    die "Another install may be in progress: $directory/${lock#./}"
  cleanup_verified_publication() {
    local exit_code=$?
    if [[ $exit_code != 0 && $published == 1 ]]; then
      printf 'Publication completed at %s before later checks failed; no rollback was attempted.\n' "$destination" >&2
    elif [[ $exit_code != 0 && $publication_attempted == 1 ]]; then
      printf 'Publication was attempted at %s; verify the installed CLI before continuing. No rollback was attempted.\n' "$destination" >&2
    fi
    [[ -z $stage ]] || rm -rf -- "$stage"
    rmdir -- "$lock"
  }
  trap cleanup_verified_publication EXIT
  trap 'exit 129' HUP
  trap 'exit 130' INT
  trap 'exit 143' TERM
  [[ $(install_directory "$directory" existing) == "$identity" ]] ||
    die "Install directory changed: $directory"

  finish_publication() {
    local state=$1 expected_identity=$2
    if [[ -n $after ]]; then
      guidance="$source_dir/.platform-release-guidance"
      [[ ! -e $guidance && ! -L $guidance ]] || die 'Private release guidance already exists.'
      (set -o noclobber; "$after" "$destination" "$state" "$source_dir" > "$guidance")
      code=$?
      [[ $code == 0 ]] || die 'Product completion failed.'
      [[ -f $guidance && ! -L $guidance && -O $guidance ]] || die 'Invalid release guidance file.'
    fi
    current=$(verified_release_identity "./$expected") || die "Could not verify installed executable: $destination"
    [[ $current == "$expected_identity" && $(install_directory "$directory" existing) == "$identity" ]] &&
      cmp -s -- "$source" "./$expected" || die "Selected executable changed before completion: $destination"
    printf '%s\n' "$state"
  }
  if [[ -e $expected || -L $expected ]]; then
    former=$(verified_release_identity "./$expected") ||
      die "Refusing unsafe existing executable: $destination"
    if cmp -s -- "$source" "./$expected"; then
      current=$(verified_release_identity "./$expected") ||
        die "Existing executable changed: $destination"
      [[ $former == "$current" && $(install_directory "$directory" existing) == "$identity" ]] ||
        die "Install location changed: $destination"
      finish_publication unchanged "$former"
      return
    fi
    [[ $directory == "$HOME/.soulsteads/bin" ]] ||
      die "Refusing to overwrite $destination outside the default product location."
    result=replaced
  else
    result=installed
  fi

  stage=$(mktemp -d ./.soulsteads-install.XXXXXXXX)
  install -m "$mode" -- "$source" "$stage/$expected"
  staged_identity=$(verified_release_identity "$stage/$expected") ||
    die "Could not verify staged executable: $destination"
  [[ $(install_directory "$directory" existing) == "$identity" ]] ||
    die "Install directory changed: $directory"
  if [[ $result == replaced ]]; then
    if [[ -n $hook ]]; then
      "$hook" "$destination" "$former" "$source_dir" >&2
      code=$?
      [[ $code == 0 ]] || die "Could not prepare verified replacement: $destination"
    fi
    current=$(verified_release_identity "./$expected") ||
      die "Existing executable changed: $destination"
    [[ $current == "$former" && "$directory" -ef . &&
       $(install_directory "$directory" existing) == "$identity" ]] ||
      die "Install location or executable changed: $destination"
    [[ $(verified_release_identity "$stage/$expected") == "$staged_identity" ]] &&
      cmp -s -- "$source" "$stage/$expected" || die "Verified release staging changed before replacement: $destination"
    # Same-directory rename: no unlink gap, no extra backup or old link.
    publication_attempted=1
    mv -f -- "$stage/$expected" "./$expected" ||
      die "Could not replace $destination"
    published=1
  else
    # No-clobber even if another actor creates the destination after the check.
    [[ $(verified_release_identity "$stage/$expected") == "$staged_identity" ]] &&
      cmp -s -- "$source" "$stage/$expected" || die "Verified release staging changed before installation: $destination"
    publication_attempted=1
    mv -n -- "$stage/$expected" "./$expected" && [[ ! -e $stage/$expected ]] ||
      die "Could not install $destination without overwriting an existing file."
    published=1
  fi
  current=$(verified_release_identity "./$expected") ||
    die "Could not verify published executable: $destination"
  [[ $current == "$staged_identity" &&
     $(install_directory "$directory" existing) == "$identity" ]] &&
     cmp -s -- "$source" "./$expected" ||
    die "Could not verify selected executable at $destination"
  finish_publication "$result" "$staged_identity"
)
# BEGIN Platform linux-user-service-upgrade (09b3be7a08c2f7624a92e8a3aad141b46aefbeaf)
# SPDX-License-Identifier: Apache-2.0
# Opt-in product adapter helpers only. A product chooses its own fixed unit
# and whether a verified canonical release replacement may restart it.
# These helpers never start a stopped service and never manage macOS.
platform_running_generation() {
  local unit=$1 binary=$2 state line pid= invocation= id= load= active= sub= reload= start=
  [[ $(uname -s) == Linux && ( $unit =~ ^soulsteads-[a-z0-9-]+\.service$ || $unit == agent-forge.service ) &&
     $binary == "$HOME/.soulsteads/bin/${binary##*/}" && ${binary##*/} =~ ^soulsteads-[a-z0-9-]+$ ]] || return 1
  type -P systemctl >/dev/null || return 1
  state=$(command systemctl --user show --no-pager -p Id -p LoadState -p ActiveState -p SubState \
    -p MainPID -p InvocationID -p NeedDaemonReload -p ExecStart "$unit" 2>/dev/null) || return 1
  while IFS= read -r line; do
    case "$line" in
      Id=*) id=${line#*=} ;;
      LoadState=*) load=${line#*=} ;;
      ActiveState=*) active=${line#*=} ;;
      SubState=*) sub=${line#*=} ;;
      MainPID=*) pid=${line#*=} ;;
      InvocationID=*) invocation=${line#*=} ;;
      NeedDaemonReload=*) reload=${line#*=} ;;
      ExecStart=*) start=${line#*=} ;;
    esac
  done <<< "$state"
  [[ $id == "$unit" && $load == loaded && $active == active && $sub == running && $reload == no &&
     $start == "{ path=$binary ; argv[]="* && $pid =~ ^[1-9][0-9]*$ &&
     $invocation =~ ^[a-f0-9]{32}$ ]] || return 1
  printf '%s %s\n' "$pid" "$invocation"
}

platform_running_installed_cli() {
  local binary=$1 pid=$2 executable
  [[ $(uname -s) == Linux && $pid =~ ^[1-9][0-9]*$ &&
     $binary == "$HOME/.soulsteads/bin/${binary##*/}" && ${binary##*/} =~ ^soulsteads-[a-z0-9-]+$ ]] || return 1
  executable=/proc/$pid/exe
  [[ -O $executable && $executable -ef $binary ]] && return 0
  # A previous explicit preparation may leave its old generation running.
  # The kernel's deleted suffix and link count bind it to this exact name.
  [[ -O $executable && $(readlink -- "$executable" 2>/dev/null) == "$binary (deleted)" &&
     $(stat -Lc '%h' -- "$executable" 2>/dev/null) == 0 ]]
}

platform_restart_upgraded_service() {
  local unit=$1 binary=$2 previous=$3 current pid attempt
  local recovery="Inspect with systemctl --user status $unit. The selected CLI remains installed."
  [[ $previous =~ ^[1-9][0-9]*\ [a-f0-9]{32}$ ]] || return 1
  if ! current=$(platform_running_generation "$unit" "$binary"); then
    printf 'CLI upgraded, but %s changed or stopped before restart. %s\n' "$unit" "$recovery" >&2
    return 1
  fi
  if [[ -O /proc/${current%% *}/exe && /proc/${current%% *}/exe -ef $binary ]]; then
    printf '%s is already running the upgraded CLI.\n' "$unit"
    return 0
  fi
  if [[ $current != "$previous" ]] || ! platform_running_installed_cli "$binary" "${current%% *}"; then
    printf 'CLI upgraded, but %s changed before restart. %s\n' "$unit" "$recovery" >&2
    return 1
  fi
  # try-restart does not start a service that stopped after the last read.
  if ! command systemctl --user try-restart "$unit" >/dev/null 2>&1; then
    printf 'CLI upgraded but could not restart %s. %s\n' "$unit" "$recovery" >&2
    return 1
  fi
  for (( attempt=0; attempt<25; attempt++ )); do
    if current=$(platform_running_generation "$unit" "$binary") && [[ $current != "$previous" ]]; then
      pid=${current%% *}
      if [[ -O /proc/$pid/exe && /proc/$pid/exe -ef $binary ]]; then
        printf 'Restarted %s on the upgraded CLI.\n' "$unit"
        return 0
      fi
    fi
    sleep 0.2
  done
  printf 'CLI upgraded, but could not verify %s running the new CLI after restart. %s\n' "$unit" "$recovery" >&2
  return 1
}
# END Platform linux-user-service-upgrade

# Forge-specific service and completion hooks.
forge_next_step() {
  local binary=$1 help desktop_mode
  help=$("$binary" --help 2>/dev/null) || help=
  desktop_mode=$(grep '^Desktop mode:' <<< "$help" || :)
  if [[ $desktop_mode == 'Desktop mode: integrated' ]]; then
    printf 'Native desktop (once Forge is running): %q app\n' "$binary"
  fi
  printf 'Browser: open your configured Forge URL (default: http://127.0.0.1:8110/).\n'
  printf 'If Forge is not configured or running, follow the setup guide: %s\n' "$setup"
  printf 'For a configured foreground home, use %q serve with your existing home and database settings.\n' "$binary"
}

forge_before_replace() {
  local binary=$1 previous
  if previous=$(platform_running_generation agent-forge.service "$binary") &&
    platform_running_installed_cli "$binary" "${previous%% *}"; then
    printf '%s\n' "$previous" > "$3/forge-service-generation"
  fi
  return 0
}

forge_after_release() {
  local binary=$1 result=$2 private=$3 previous current
  if [[ -f $private/forge-service-generation ]]; then
    read -r previous < "$private/forge-service-generation"
    platform_restart_upgraded_service agent-forge.service "$binary" "$previous" || return 1
  elif [[ $result == unchanged ]] &&
    current=$(platform_running_generation agent-forge.service "$binary") &&
    [[ ! /proc/${current%% *}/exe -ef $binary ]] &&
    platform_running_installed_cli "$binary" "${current%% *}"; then
    printf 'An older Forge executable is still running. No service was restarted. When ready, run: systemctl --user try-restart agent-forge.service\n'
  else
    printf 'No service was started or restarted.\n'
  fi
  forge_next_step "$binary"
}

install_directory "$bin_dir"
umask 077
temp_dir=${TMPDIR:-/tmp}
[[ $temp_dir == /* ]] || die 'TMPDIR must be an absolute path.'
temp_dir=$(cd -P -- "$temp_dir" && pwd -P) || die 'Could not resolve TMPDIR.'
install_directory "$temp_dir" temp
work=$(mktemp -d "$temp_dir/soulsteads-install.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# SPDX-License-Identifier: Apache-2.0
# The published release is the authority for dynamic installs. No user-supplied
# host, metadata endpoint, shell interpolation, arbitrary asset, or fallback.
resolve_tag() {
  local endpoint response effective code
  explicit_release_tag=${version:-}
  if [[ -n $version ]]; then
    endpoint="$base/releases/tag/$version"
  else
    endpoint="$base/releases/latest"
  fi
  response=$(curl -q --fail --silent --show-error --head --location --max-redirs 5 \
    --proto '=https' --proto-redir '=https' --connect-timeout 15 --max-time 30 \
    --output /dev/null --write-out '%{http_code}\t%{url_effective}' "$endpoint") \
    || die 'Could not resolve the official published GitHub release.'
  IFS=$'\t' read -r code effective <<< "$response"
  [[ $code == 200 && $effective == "$base/releases/tag/"* ]] || die 'Unexpected published release location.'
  tag=${effective#"$base/releases/tag/"}
  [[ $tag =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ && ${#tag} -le 40 \
    && $response == "$code"$'\t'"$base/releases/tag/$tag" ]] || die 'Expected a concrete numeric release tag.'
  [[ -z $version || $version == "$tag" ]] || die 'Published tag differs from the requested version.'
}

fetch() {
  local output=$1 limit=$2 duration=$3 url=$4 response code effective host
  response=$(curl -q --fail --silent --show-error --location --max-redirs 5 \
    --proto '=https' --proto-redir '=https' --connect-timeout 15 --max-time "$duration" \
    --max-filesize "$limit" --output "$output" --write-out '%{http_code}\t%{url_effective}' "$url") \
    || die 'GitHub download failed; no artifact was installed.'
  IFS=$'\t' read -r code effective <<< "$response"
  [[ $code == 200 && $effective == https://* ]] || die 'GitHub did not return a successful download.'
  host=${effective#https://}
  host=${host%%/*}
  case "$host" in
    github.com|release-assets.githubusercontent.com|objects.githubusercontent.com) ;;
    *) die 'Unexpected GitHub release attachment location.';;
  esac
  [[ $(wc -c < "$output" | tr -d ' ') -le $limit ]] || die 'Release download exceeds the approved size.'
}

# Only an explicitly selected, officially published prerelease can have an
# incomplete matrix. The public API is authoritative for channel and the
# selected asset's uploaded digest; an older stable tag is not a prerelease.
verify_partial_prerelease() {
  local metadata="$1.release.json" endpoint response
  [[ -n ${explicit_release_tag:-} && $explicit_release_tag == "$tag" ]] || die 'SHA256SUMS is missing the required release payloads.'
  command -v jq >/dev/null || die 'An incomplete prerelease requires jq to verify official GitHub metadata. Install jq or wait for the complete release.'
  [[ $base =~ ^https://github\.com/soulsteads/[a-z0-9-]+$ ]] || die 'Unexpected official release repository.'
  endpoint="https://api.github.com/repos/${base#https://github.com/}/releases/tags/$tag"
  # Do not redirect, authenticate, or parse metadata using text patterns.
  response=$(curl -q --fail --silent --show-error --proto '=https' \
    --connect-timeout 15 --max-time 30 --max-filesize 1048576 \
    --header 'Accept: application/vnd.github+json' --output "$metadata" \
    --write-out '%{http_code}\t%{url_effective}' "$endpoint") \
    || die 'Could not verify official prerelease metadata.'
  [[ $response == 200$'\t'"$endpoint" && $(wc -c < "$metadata" | tr -d ' ') -le 1048576 ]] \
    || die 'Unexpected official prerelease metadata response.'
  jq -e -s --arg tag "$tag" --arg asset "$asset" --arg digest "sha256:$digest" '
    length == 1 and (.[0] |
      type == "object" and .tag_name == $tag and .draft == false and .prerelease == true
      and (.assets | type == "array" and
        ([.[] | select(.name == $asset)] | length == 1 and
          .[0].state == "uploaded" and .[0].digest == $digest)))
  ' "$metadata" >/dev/null 2>&1 || die 'Incomplete release is not a verified published prerelease with the selected asset.'
}

verify_checksum_manifest() {
  local manifest=$1 row name sum count=0 seen=$'\n'
  local pattern='^([a-f0-9]{64})  ([A-Za-z0-9_+.-]+)$'
  digest=
  # Product adapter supplies exact full payload names (never globs or guesses).
  # Reject malformed lines, duplicates, unknown names, incomplete final
  # lines and a missing selected digest. Only verified explicit prereleases
  # may omit other payloads.
  while true; do
    row=
    if ! IFS= read -r row; then
      [[ -z $row ]] || die 'Incomplete SHA256SUMS line.'
      break
    fi
    [[ $row =~ $pattern ]] || die 'Malformed SHA256SUMS line.'
    sum=${BASH_REMATCH[1]} name=${BASH_REMATCH[2]}
    [[ $expected_names == *$'\n'"$name"$'\n'* ]] || die 'Unexpected SHA256SUMS payload.'
    [[ $seen != *$'\n'"$name"$'\n'* ]] || die 'Duplicate SHA256SUMS payload.'
    seen="$seen$name"$'\n'
    count=$((count+1))
    if [[ $name == "$asset" ]]; then digest=$sum; fi
  done < "$manifest"
  [[ -n $digest && $count -le $expected_count ]] || die 'SHA256SUMS is missing the required release payloads.'
  if [[ -n ${required_manifest_name:-} ]]; then
    [[ $seen == *$'\n'"$required_manifest_name"$'\n'* ]] || die 'SHA256SUMS is missing a required product metadata payload.'
  fi
  if [[ $count != "$expected_count" ]]; then
    verify_partial_prerelease "$manifest"
  fi
}

# SPDX-License-Identifier: Apache-2.0
# Private staged executable probe. identity is a fixed reviewed adapter
# literal. No publication or product initialization; caller owns diagnostics.
probe_version() {
  local executable=$1 expected=${2-} identity=${3:-$executables} reported probe_dir
  version_probe_error=
  verified_version=
  probe_dir=$(mktemp -d "$work/version-home.XXXXXXXX") || {
    version_probe_error='Could not prepare the private version check.'
    return 1
  }
  # A checksum proves bytes, not compatibility. Run only --version with an
  # isolated HOME and no inherited configuration, credentials or product env.
  chmod 700 "$executable" || {
    version_probe_error='Could not prepare the staged executable.'
    return 1
  }
  reported=$(cd "$probe_dir" && env -i PATH="$PATH" HOME="$probe_dir" TMPDIR="$work" \
    XDG_CONFIG_HOME="$probe_dir/.config" XDG_DATA_HOME="$probe_dir/.local/share" \
    "$executable" --version 2>/dev/null) || {
    version_probe_error='The verified executable cannot run on this system.'
    return 1
  }
  if [[ -n $expected ]]; then
    [[ $reported == "$identity $expected" ]] || {
      version_probe_error='Executable version differs from the selected release.'
      return 1
    }
  else
    [[ $reported == "$identity "* && ${#reported} -le 128 && $reported != *$'\n'* ]] || {
      version_probe_error='Source executable did not report the expected product identity.'
      return 1
    }
  fi
  verified_version=$reported
}

# SPDX-License-Identifier: Apache-2.0
# Source acquisition only. A generated product installer supplies fixed base,
# source_verify, private work, die and require. The caller owns its lock,
# build output, publication and any separately authorized setup.
git_safe() { git -c credential.helper= -c submodule.recurse=false -c http.followRedirects=false "$@"; }

resolve_source() {
  local inherited_git ref branch
  require git
  # Discard inherited Git configuration/identity. A caller may be inside a
  # checkout whose local URL rewrites differ from official source, or set
  # TMPDIR inside that checkout.
  for inherited_git in ${!GIT_@}; do unset "$inherited_git"; done
  export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
  export GIT_TERMINAL_PROMPT=0 GIT_ALLOW_PROTOCOL=https GIT_ASKPASS=/bin/false
  export GIT_CEILING_DIRECTORIES="$work"
  git_safe init -q --bare --template= "$work/lookup"
  ref=$(git_safe -C "$work/lookup" ls-remote --refs "$base.git" refs/heads/main) || die 'Could not resolve official source.'
  IFS=$'\t' read -r revision branch <<< "$ref"
  [[ $revision =~ ^[a-f0-9]{40}$ && $branch == refs/heads/main && $ref == "$revision"$'\t'"$branch" ]] || die 'Invalid source revision.'
}

checkout_source() {
  source_dir="$work/source"
  [[ ${revision:-} =~ ^[a-f0-9]{40}$ && ! -e $source_dir && ! -L $source_dir ]] || die 'Invalid or already prepared source checkout.'
  git_safe init -q --template= "$source_dir"
  git_safe -C "$source_dir" remote add origin "$base.git"
  git_safe -C "$source_dir" fetch --no-tags --depth=1 origin "$revision" || die 'Could not fetch the exact source revision.'
  git_safe -C "$source_dir" checkout -q --detach "$revision" || die 'Could not check out official source.'
  (
    cd "$source_dir"
    [[ $(git rev-parse HEAD) == "$revision" ]] || die 'Source revision mismatch.'
    [[ -f build.sh && ! -L build.sh && -x build.sh ]] || die 'This source revision has no supported build.sh.'
    [[ $(git ls-tree HEAD -- build.sh) == 100755\ blob\ *$'\tbuild.sh' ]] || die 'Source build entrypoint is not tracked.'
  )
}

verify_source_checkout() (
  cd "$source_dir"
  [[ $(git rev-parse HEAD) == "$revision" ]] || die 'Source revision mismatch.'
  # Existing reviewed consumers have exactly one canonical Platform submodule.
  [[ $(git ls-tree -r HEAD | awk '$1 == "160000" {print $4}') == platform ]] || die 'Unexpected source submodules.'
  [[ -f .gitmodules && ! -L .gitmodules ]] || die 'Missing canonical Platform submodule declaration.'
  git config --no-includes --blob HEAD:.gitmodules -z --list |
    cmp -s - <(printf '%s\0' $'submodule.platform.path\nplatform' \
      $'submodule.platform.url\nhttps://github.com/soulsteads/soulsteads-platform') || die 'Unexpected source submodule URL.'
  case "$source_verify" in
    scripts/verify-platform.sh|scripts/verify-platform-source.sh|scripts/verify-platform-checkout.sh) ;;
    *) die 'Unknown product source verification hook.';;
  esac
  [[ -f "$source_verify" && ! -L "$source_verify" ]] || die 'Missing source verification hook.'
  entry=$(git ls-tree HEAD -- "$source_verify")
  [[ $entry == 100755\ blob\ *$'\t'"$source_verify" || $entry == 100644\ blob\ *$'\t'"$source_verify" ]] || die 'Source verification hook is not a tracked regular file.'
  bash "$source_verify"
)

if [[ $source == 1 ]]; then
  resolve_source
  if [[ $dry_run == 1 ]]; then
    printf '%s source (%s)\nCommit: %s\n' "$product" "$platform" "$revision"
    exit 0
  fi
  checkout_source
  (
    cd "$source_dir"
    [[ -f Cargo.lock && ! -L Cargo.lock && $(git ls-tree HEAD -- Cargo.lock) == 100644\ blob\ *$'\tCargo.lock' ]] || die 'This source revision has no supported tracked Cargo.lock.'
    verify_source_checkout
    mkdir -m 700 "$work/source-install"
    ./build.sh --install-dir "$work/source-install"
    [[ -z $(git status --porcelain --untracked-files=no) ]] || die 'Source build changed tracked files.'
  )
  [[ -f $work/source-install/$executables && ! -L $work/source-install/$executables && -x $work/source-install/$executables && -s $work/source-install/$executables ]] || die 'Source build did not produce the expected executable.'
  shopt -s nullglob dotglob
  source_entries=("$work/source-install"/*)
  [[ ${#source_entries[@]} == 1 ]] || die 'Source build produced unexpected install entries.'
  probe_version "$work/source-install/$executables" || die "$version_probe_error"
  publish_file "$work/source-install/$executables" "$bin_dir" 0755
  printf 'Installed %s source %s: %s/%s\n' "$product" "$revision" "$bin_dir" "$executables"
else
  require curl
  require tar
  if command -v sha256sum >/dev/null; then
    hash_command=(sha256sum)
  else
    require shasum
    hash_command=(shasum -a 256)
  fi
  if [[ $platform == linux-* && $dry_run == 0 ]]; then
    requirement="The selected $platform binary requires glibc $min_glibc or newer. Setup guide: $setup"
    glibc=$(getconf GNU_LIBC_VERSION 2>/dev/null) || die "$requirement"
    [[ $glibc =~ ^glibc\ ([0-9]{1,2})\.([0-9]{1,3})(\.[0-9]+)?$ ]] || die "$requirement"
    major=${BASH_REMATCH[1]} minor=${BASH_REMATCH[2]}
    required_major=${min_glibc%.*} required_minor=${min_glibc#*.}
    (( 10#$major > 10#$required_major || (10#$major == 10#$required_major && 10#$minor >= 10#$required_minor) )) || die "$requirement"
  fi
  resolve_tag
  stem="soulsteads-agent-forge-$platform"
asset="$stem.tar.gz"
member="$stem/$executables"
expected_names=$(printf '\n%s\n' "soulsteads-agent-forge-linux-x86_64.tar.gz" "soulsteads-agent-forge-linux-aarch64.tar.gz" "soulsteads-agent-forge-macos-x86_64.tar.gz" "soulsteads-agent-forge-macos-arm64.tar.gz" "soulsteads-agent-forge_${tag#v}-1_amd64.deb" "soulsteads-agent-forge_${tag#v}-1_arm64.deb")
expected_names="$expected_names"$'\n'
expected_count=6
  fetch "$work/SHA256SUMS" 65536 30 "$base/releases/download/$tag/SHA256SUMS"
  verify_checksum_manifest "$work/SHA256SUMS"
  url="$base/releases/download/$tag/$asset"
  if [[ $dry_run == 1 ]]; then
    printf '%s %s (%s)\nDownload: %s\nSHA-256: %s\n' "$product" "$tag" "$platform" "$url" "$digest"
    exit 0
  fi
  printf 'Downloading %s %s…\n' "$product" "$tag" >&2
  fetch "$work/$asset" 268435456 300 "$url"
  actual=$("${hash_command[@]}" < "$work/$asset")
  [[ ${actual%% *} == "$digest" ]] || die 'Release archive differs from the published SHA-256 digest.'
  (unset TAR_OPTIONS; tar -xOzf "$work/$asset" -- "$member") > "$work/$executables" || die 'Could not extract the expected executable.'
  [[ -s $work/$executables ]] || die 'Expected executable is missing or empty.'
  probe_version "$work/$executables" "${tag#v}" || die "$version_probe_error"
  publication=$(publish_verified_release "$work/$executables" "$bin_dir" 0755 "$executables" forge_before_replace forge_after_release)
  case "$publication" in
    installed) printf 'Installed %s %s: %s/%s\n' "$product" "$tag" "$bin_dir" "$executables";;
    replaced) printf 'Updated %s %s: %s/%s\n' "$product" "$tag" "$bin_dir" "$executables";;
    unchanged) printf 'Already installed %s %s: %s/%s\n' "$product" "$tag" "$bin_dir" "$executables";;
    *) die 'Unexpected verified release publication result.';;
  esac
fi
case ":$PATH:" in
  *":$bin_dir:"*) ;;
  *) printf 'For this terminal: export PATH=%q:"$PATH"\n' "$bin_dir";;
esac
if [[ $source == 1 ]]; then
  printf 'No service was started.\n'
  forge_next_step "$bin_dir/$executables"
else
  cat -- "$work/.platform-release-guidance"
fi
}
