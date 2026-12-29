@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0Switch-Smooth.ps1" -Version Custom
if errorlevel 1 pause
