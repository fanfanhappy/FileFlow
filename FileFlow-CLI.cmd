@echo off
call "%~dp0releases\FileFlow-1.8.0-windows-x64\FileFlow-CLI.cmd" %*
exit /b %errorlevel%
