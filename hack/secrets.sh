#!/usr/bin/env bash
# SPDX-FileCopyrightText: Copyright (C) Nicolas Lamirault <nicolas.lamirault@gmail.com>
# SPDX-License-Identifier: Apache-2.0

# Reads the map keys of the site from Infisical and exports them in the shell that sources it,
# for `make run`:
#
#   export INFISICAL_PROJECT_ID=<project id>
#   . hack/secrets.sh
#   make run
#
# CARTO_KEY is the secret UBAC_API_KEY of the folder /carto, and MAPTILER_KEY the secret
# UBAC_API_KEY of the folder /maptiler, in the Infisical environment INFISICAL_ENVIRONMENT, prod
# when it is not set. `infisical login` must have been run.
#
# The script is sourced, not run: a process cannot export into the shell that started it. It
# works in bash and in zsh, sets no option of that shell, and never prints a value.

# Writes a line on stderr in the ANSI color $1, plain when stderr is not a terminal or NO_COLOR
# is set (https://no-color.org).
ubac_secrets_say() {
  local color="$1"
  shift
  if [ -t 2 ] && [ -z "${NO_COLOR:-}" ]; then
    printf '\033[%sm%s\033[0m\n' "${color}" "$*" >&2
  else
    printf '%s\n' "$*" >&2
  fi
}

ubac_secrets_step() {
  ubac_secrets_say 36 "🔵 [secrets] $*"
}

ubac_secrets_key() {
  ubac_secrets_say 32 "🔑 [secrets] $*"
}

ubac_secrets_done() {
  ubac_secrets_say 32 "🚀 [secrets] $*"
}

ubac_secrets_error() {
  ubac_secrets_say 31 "🔴 [secrets] $*"
}

# Run instead of sourced, the keys would be lost with the process: say so and stop.
if [ -n "${BASH_VERSION:-}" ] && [ "${BASH_SOURCE[0]}" = "$0" ]; then
  ubac_secrets_error "source this script instead of running it: . hack/secrets.sh"
  exit 1
fi

# Exports the variable $3 with the value of the secret $1 of the Infisical folder $2.
ubac_secrets_get() {
  local name="$1"
  local folder="$2"
  local variable="$3"
  local environment="${INFISICAL_ENVIRONMENT:-prod}"
  local value
  if ! value=$(infisical secrets get "${name}" --projectId="${INFISICAL_PROJECT_ID}" \
    --env="${environment}" --path="${folder}" --plain --silent); then
    ubac_secrets_error "cannot read ${folder}/${name} in ${environment}: run 'infisical login'"
    return 1
  fi
  # With --plain, a secret that does not exist prints nothing and the command still succeeds.
  if [ -z "${value}" ]; then
    ubac_secrets_error "${folder}/${name} is missing or empty in ${environment}"
    return 1
  fi
  export "${variable}=${value}"
  ubac_secrets_key "${variable} set from ${folder}/${name}"
}

ubac_secrets_main() {
  if [ -z "${INFISICAL_PROJECT_ID:-}" ]; then
    ubac_secrets_error "set INFISICAL_PROJECT_ID to the Infisical project that holds the keys"
    return 1
  fi
  if ! command -v infisical >/dev/null 2>&1; then
    ubac_secrets_error "the Infisical CLI is missing: https://infisical.com/docs/cli/overview"
    return 1
  fi
  ubac_secrets_step "Infisical, environment ${INFISICAL_ENVIRONMENT:-prod}"
  ubac_secrets_get UBAC_API_KEY /carto CARTO_KEY || return 1
  ubac_secrets_get UBAC_API_KEY /maptiler MAPTILER_KEY || return 1
  ubac_secrets_done "map keys ready: make run"
}

# The status of the last command is the one of the script: `. hack/secrets.sh && make run`.
ubac_secrets_main
