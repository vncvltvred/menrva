#!/bin/bash
# Check both the exact installed header text and the query's own exit status.
rpm_identity_matches() {
  local package="$1" expected="$2" format="$3" actual
  actual="$(rpm -q --qf "$format" "$package")" || return 1
  [[ "$actual" == "$expected" ]]
}
