#!/usr/bin/env bash
# Builds a1pa-relay from a source tarball and installs it as a systemd service, on Debian
# (docs/MOBILE.md, section 8.9), with the phone's web app bundles the tarball carries (app/<id>/,
# section 2.1). deploy.ps1 copies the tarball and this script, then runs:
#   bash /tmp/a1pa-relay-install.sh /tmp/a1pa-relay-src.tgz <bundle id>
# Run as a user with sudo (the VM's `debian`). Safe to run again: it rebuilds and restarts.
set -euo pipefail

SRC_TGZ="${1:?usage: install.sh <source tarball> [bundle id]}"
# The bundle of this deploy, checked once the relay runs.
APP_ID="${2:-}"
# Static code, read-only for the service (A1PA_RELAY_APP_DIR in a1pa-relay.env).
APP_DIR=/usr/local/share/a1pa-relay/app
BUILD_DIR="${HOME}/a1pa-relay-build"
# Kept between deploys, so that a redeploy only rebuilds what changed.
export CARGO_TARGET_DIR="${HOME}/a1pa-relay-target"
SWAP_FILE=/var/tmp/a1pa-relay-build.swap

echo "== build tools"
sudo apt-get update -qq
sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq build-essential curl ca-certificates >/dev/null
if [ ! -x "${HOME}/.cargo/bin/rustup" ]; then
    # The toolchain itself comes from rust-toolchain.toml at the first cargo call.
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
        | sh -s -- -y --profile minimal --default-toolchain none
fi
# shellcheck disable=SC1091
source "${HOME}/.cargo/env"

echo "== sources"
rm -rf "${BUILD_DIR}"
mkdir -p "${BUILD_DIR}"
tar -xzf "${SRC_TGZ}" -C "${BUILD_DIR}"

# 1 GiB of RAM is short for the release link (thin LTO): add a temporary swap file.
remove_swap() {
    if sudo swapon --show=NAME --noheadings | grep -qx "${SWAP_FILE}"; then
        sudo swapoff "${SWAP_FILE}"
    fi
    sudo rm -f "${SWAP_FILE}"
}
# The sources and this script go, whatever happens; the swap file too.
cleanup() {
    remove_swap
    rm -f "${SRC_TGZ}" "$0"
}
trap cleanup EXIT
mem_kb=$(awk '/^MemTotal:/ {print $2}' /proc/meminfo)
swap_kb=$(awk '/^SwapTotal:/ {print $2}' /proc/meminfo)
if [ $((mem_kb + swap_kb)) -lt 3000000 ]; then
    echo "== temporary swap (2 GiB)"
    remove_swap
    sudo fallocate -l 2G "${SWAP_FILE}"
    sudo chmod 600 "${SWAP_FILE}"
    sudo mkswap "${SWAP_FILE}" >/dev/null
    sudo swapon "${SWAP_FILE}"
fi

echo "== build (release, one job)"
cd "${BUILD_DIR}"
# The server needs no TLS of its own (the proxy in front has it): no ring, no C code.
cargo build --release -j 1 -p relay --bin a1pa-relay --no-default-features

echo "== web app"
# Each bundle is added whole (copied aside, then moved in) and never changed: its folder's name
# is the hash of its content. The ones already there stay, for PCs of other versions.
sudo install -d -m 0755 "${APP_DIR}"
if [ -d "${BUILD_DIR}/app" ]; then
    for src in "${BUILD_DIR}"/app/*/; do
        [ -d "${src}" ] || continue
        id=$(basename "${src}")
        if ! [[ "${id}" =~ ^[A-Za-z0-9_-]{22}$ ]]; then
            continue
        fi
        # The same id is the same bytes: a folder that differs was damaged, and is replaced.
        if [ -d "${APP_DIR}/${id}" ] && diff -rq "${src}" "${APP_DIR}/${id}" >/dev/null; then
            echo "   ${id} already there"
            continue
        fi
        sudo rm -rf "${APP_DIR}/.${id}.part" "${APP_DIR}/.${id}.old"
        sudo cp -r "${src}" "${APP_DIR}/.${id}.part"
        sudo chown -R root:root "${APP_DIR}/.${id}.part"
        sudo chmod -R u=rwX,go=rX "${APP_DIR}/.${id}.part"
        if [ -d "${APP_DIR}/${id}" ]; then
            sudo mv "${APP_DIR}/${id}" "${APP_DIR}/.${id}.old"
            echo "   ${id} was damaged: replaced"
        fi
        sudo mv "${APP_DIR}/.${id}.part" "${APP_DIR}/${id}"
        sudo rm -rf "${APP_DIR}/.${id}.old"
        echo "   ${id} added"
    done
fi
echo "   bundles: $(find "${APP_DIR}" -mindepth 1 -maxdepth 1 -type d ! -name '.*' | wc -l)"

echo "== install"
stamp=$(date +%Y%m%d-%H%M%S)
if [ -x /usr/local/bin/a1pa-relay ]; then
    sudo cp /usr/local/bin/a1pa-relay /usr/local/bin/a1pa-relay.prev
fi
sudo install -m 0755 "${CARGO_TARGET_DIR}/release/a1pa-relay" /usr/local/bin/a1pa-relay
sudo install -m 0644 crates/relay/deploy/a1pa-relay.service /etc/systemd/system/a1pa-relay.service
# The repository's settings are installed; local edits are kept aside, dated.
if [ -f /etc/a1pa-relay.env ] && ! cmp -s crates/relay/deploy/a1pa-relay.env /etc/a1pa-relay.env; then
    sudo cp /etc/a1pa-relay.env "/etc/a1pa-relay.env.${stamp}"
    echo "   previous settings kept in /etc/a1pa-relay.env.${stamp}"
fi
sudo install -m 0644 crates/relay/deploy/a1pa-relay.env /etc/a1pa-relay.env
sudo systemctl daemon-reload
sudo systemctl enable a1pa-relay >/dev/null
sudo systemctl restart a1pa-relay

echo "== health"
port=$(sed -n 's/^A1PA_RELAY_LISTEN=.*:\([0-9][0-9]*\)$/\1/p' /etc/a1pa-relay.env)
port="${port:-8787}"
healthy() {
    for _ in $(seq 1 20); do
        if curl -fsS "http://127.0.0.1:${port}/health"; then
            echo
            return 0
        fi
        sleep 0.5
    done
    return 1
}
if healthy; then
    /usr/local/bin/a1pa-relay --version
    # The toolchain and the build directory stay for a fast next deploy.
    rm -rf "${BUILD_DIR}"
    if [ -n "${APP_ID}" ]; then
        # The relay checks a bundle whole before serving it: a 200 here is the bundle as built.
        if curl -fsS -o /dev/null "http://127.0.0.1:${port}/app/${APP_ID}/bundle.txt"; then
            echo "== web app: /app/${APP_ID}/ served"
        else
            echo "the relay runs but does not serve /app/${APP_ID}/; last logs:" >&2
            sudo journalctl -u a1pa-relay -n 30 --no-pager >&2
            exit 1
        fi
    fi
    exit 0
fi
echo "a1pa-relay does not answer on port ${port}; last logs:" >&2
sudo journalctl -u a1pa-relay -n 30 --no-pager >&2
if [ -x /usr/local/bin/a1pa-relay.prev ]; then
    echo "== back to the previous binary" >&2
    sudo cp /usr/local/bin/a1pa-relay.prev /usr/local/bin/a1pa-relay
    sudo systemctl restart a1pa-relay
    healthy >&2 || true
fi
exit 1
