#!/usr/bin/env bash
# 在 macOS 上构建 Crab（Intel + Apple Silicon 通用包）
set -euo pipefail
cd "$(dirname "$0")/.."

if ! command -v cargo >/dev/null 2>&1; then
  echo "未找到 Rust，请先安装：https://rustup.rs"
  exit 1
fi
if ! xcode-select -p >/dev/null 2>&1; then
  echo "未找到 Xcode Command Line Tools，请执行：xcode-select --install"
  exit 1
fi

npm install
rustup target add aarch64-apple-darwin x86_64-apple-darwin
npm run tauri build -- --target universal-apple-darwin

echo
echo "构建完成："
echo "  src-tauri/target/universal-apple-darwin/release/bundle/macos/Crab.app"
echo "  src-tauri/target/universal-apple-darwin/release/bundle/dmg/*.dmg"
