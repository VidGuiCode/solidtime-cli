@echo off
setlocal DisableDelayedExpansion
node "%~dp0.backend\dist\cli.js" %*
