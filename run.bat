@echo off
rem Build and start TabWheel (needs Rust: https://rustup.rs)
cd /d "%~dp0"
cargo run --release
