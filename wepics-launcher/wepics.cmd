@echo off
rem Thin wrapper for the Wepics launcher. It keeps the command usable from
rem shells that resolve only .cmd files and from `wepics` on PATH.
setlocal
"%~dp0wepics.exe" %*
exit /b %ERRORLEVEL%