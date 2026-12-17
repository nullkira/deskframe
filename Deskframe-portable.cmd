@echo off
set "DESKFRAME_CONFIG=%~dp0Deskframe-data\config.json"
start "" "%~dp0deskframe.exe" %*
