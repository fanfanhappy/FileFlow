@echo off
call "%~dp0releases\FileFlow-1.0.0-windows-x64\FileFlow-CLI.cmd" %*
exit /b %errorlevel%
