@echo off
rem Build and start TabWheel (needs the .NET 10 SDK: https://dotnet.microsoft.com/download/dotnet/10.0)
cd /d "%~dp0"
dotnet run --project src\TabWheel.csproj -c Release
