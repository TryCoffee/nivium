#!/bin/bash
# Builds Ladybird's engine for the packages: packaging/ladybird/build.sh [OUTDIR] (default target-pkg/ladybird/out).
# Needs docker and the network (the fork, Qt, and what vcpkg fetches).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$here/../..
# The one of the fork's commits that goes into this version of the browser.
commit=78b5f06562d4265497fe6e224ab940825fa70788
work=$(mkdir -p "$root/target-pkg/ladybird/work" && cd "$root/target-pkg/ladybird/work" && pwd)
out=$(mkdir -p "${1:-$root/target-pkg/ladybird/out}" && cd "${1:-$root/target-pkg/ladybird/out}" && pwd)
docker build -q --network host -t the-browser-ladybird "$here" > /dev/null
docker run --rm --network host --user "$(id -u):$(id -g)" -e CMAKE_BUILD_PARALLEL_LEVEL="${JOBS:-16}" \
    -v "$here:/scripts:ro" -v "$work:/work" -v "$out:/out" \
    the-browser-ladybird bash /scripts/build-in-container.sh "$commit"
