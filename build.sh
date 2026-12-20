#!/bin/sh
# Builds the Cookie Cutter exporter plug-in (.wasm).
# Needs: rustup target add wasm32-unknown-unknown
set -eu
cd "$(dirname "$0")"
RUSTFLAGS= cargo build --release --target wasm32-unknown-unknown
out=target/wasm32-unknown-unknown/release/vc_cookiecutter.wasm
echo "built $out ($(wc -c < "$out") bytes)"
