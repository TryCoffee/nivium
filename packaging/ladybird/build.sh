#!/bin/bash
# Builds Ladybird's engine for the packages: packaging/ladybird/build.sh [OUTDIR] (default target-pkg/ladybird/out).
# Needs docker and the network (the fork, Qt, and what vcpkg fetches).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$here/../..
# The one of the fork's commits that goes into this version of the browser.
commit=ce4655c5737374e92cd2a9bbb095fde6f0e6fe64
work=$(mkdir -p "$root/target-pkg/ladybird/work" && cd "$root/target-pkg/ladybird/work" && pwd)
out=$(mkdir -p "${1:-$root/target-pkg/ladybird/out}" && cd "${1:-$root/target-pkg/ladybird/out}" && pwd)
docker build -q --network host -t nivium-ladybird "$here" > /dev/null
docker run --rm --network host --user "$(id -u):$(id -g)" -e CMAKE_BUILD_PARALLEL_LEVEL="${JOBS:-16}" \
    -v "$here:/scripts:ro" -v "$work:/work" -v "$out:/out" \
    nivium-ladybird bash /scripts/build-in-container.sh "$commit"
