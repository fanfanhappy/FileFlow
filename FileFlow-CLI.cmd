@echo off
setlocal
"%~dp0FileFlow.exe" %*
exit /b %errorlevel%
