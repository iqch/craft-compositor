@echo off
setlocal EnableExtensions DisableDelayedExpansion
if not "%~2"=="" goto USAGE
if "%~1"=="" goto ALL
if /i "%~1"=="all" goto ALL
if /i "%~1"=="check" goto CHECK
if /i "%~1"=="test" goto TEST
goto USAGE

:ALL
call "%~dp0build.cmd" check
if errorlevel 1 exit /b %ERRORLEVEL%
call "%~dp0build.cmd" test
exit /b %ERRORLEVEL%

:CHECK
call "%~dp0build.cmd" check
exit /b %ERRORLEVEL%

:TEST
call "%~dp0build.cmd" test
exit /b %ERRORLEVEL%

:USAGE
echo Usage: scripts\build\check.cmd [all^|check^|test]
exit /b 2
