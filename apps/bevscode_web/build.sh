#!/bin/sh
# Build the embeddable editor into web/pkg: `apps/bevscode_web/build.sh
# [webgl2|webgpu]` (default webgl2; see the crate's features). Needs
# `rustup target add wasm32-unknown-unknown` and the wasm-bindgen CLI
# matching Cargo.lock (`cargo install wasm-bindgen-cli --version <it>`).
set -e
cd "$(dirname "$0")"
backend="${1:-webgl2}"
cargo build --profile web --target wasm32-unknown-unknown -p bevscode_web \
    --no-default-features --features "$backend"
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section \
    --out-dir web/pkg ../../target/wasm32-unknown-unknown/web/bevscode_web.wasm
