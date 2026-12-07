@echo off
rem Builds a standalone TabWheel.exe in .\dist (needs Rust: https://rustup.rs). Nothing to install to run it.
cd /d "%~dp0"
cargo build --release || exit /b 1
if not exist dist mkdir dist
copy /Y target\release\tabwheel.exe dist\TabWheel.exe >nul
echo.
echo Done: %~dp0dist\TabWheel.exe
pause
