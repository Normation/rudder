#!/bin/sh

# Build the rudder-mcp archive for SLES 15, in a SUSE BCI container (needs docker)
#
#   mcp/packaging/build-sles.sh [15.7]
#
# The binary runs on the given service pack and later ones, not on earlier ones (glibc 2.31,
# the system OpenSSL). Gives mcp/target/rudder-mcp-<version>-sles15sp<N>.tar.xz.
# The Rust toolchain and cargo cache are kept in $CACHE, reused between builds.

set -e

SLE_VERSION="${1:-15.7}"
CACHE="${CACHE:-${XDG_CACHE_HOME:-${HOME}/.cache}/rudder-mcp-build/sles${SLE_VERSION}}"
REPO="$(cd "$(dirname "$0")/../.." && pwd)"

mkdir -p "${CACHE}/cargo" "${CACHE}/rustup"

# Its own target directory: the host build is neither overwritten nor rebuilt from scratch
docker run --rm \
  -v "${REPO}:/src" -w /src/mcp \
  -v "${CACHE}/cargo:/root/.cargo" -v "${CACHE}/rustup:/root/.rustup" \
  -e CARGO_TARGET_DIR="/src/target/sles${SLE_VERSION}" \
  "registry.suse.com/bci/bci-base:${SLE_VERSION}" sh -ec "
    zypper -n -q in -y gcc make git-core tar xz libopenssl-devel pkg-config
    # The version comes from rust-toolchain.toml
    [ -x /root/.cargo/bin/rustup ] || curl -sSf https://sh.rustup.rs | sh -s -- -y -q --default-toolchain none
    . /root/.cargo/env
    git config --global --add safe.directory /src
    make archive
    # Built as root: give the files back
    chown -R $(id -u):$(id -g) /src/mcp/target \"\${CARGO_TARGET_DIR}\""
