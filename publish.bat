@echo off
rem Builds a single TabWheel.exe in .\dist that runs without installing .NET.
cd /d "%~dp0"
dotnet publish src\TabWheel.csproj -c Release -r win-x64 --self-contained true -p:PublishSingleFile=true -p:IncludeNativeLibrariesForSelfExtract=true -o dist
echo.
echo Done: %~dp0dist\TabWheel.exe
pause
