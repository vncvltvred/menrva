#!/bin/bash
# Sourced by disposable native packaging tests; calls only the compiled verifier.
verify_installed_release() {
  local executable="$1" version="$2" status
  shift 2
  if [[ "$executable" != /* || -z "$version" || "$#" -ne 0 ]]; then
    echo 'invalid installed release verification inputs' >&2
    return 1
  fi
  "$executable" --verify-release "$version" || return 1
  reject_release_arguments() {
    local status=0
    "$executable" --verify-release "$@" || status=$?
    if [[ "$status" != 78 ]]; then
      printf 'expected release verifier exit 78 at %s; got %s\n' "$executable" "$status" >&2
      return 1
    fi
  }
  reject_release_arguments || return 1
  reject_release_arguments '' || return 1
  reject_release_arguments "$version.invalid" || return 1
  reject_release_arguments "$version" extra || return 1
  reject_release_arguments "$version" '' || return 1
}
