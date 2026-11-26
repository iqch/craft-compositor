@echo off
setlocal EnableExtensions DisableDelayedExpansion
set "MODE=%~1"
if not defined MODE set "MODE=release"
if not "%~2"=="" goto USAGE
if /i "%MODE%"=="release" goto INIT
if /i "%MODE%"=="debug" goto INIT
if /i "%MODE%"=="check" goto INIT
if /i "%MODE%"=="test" goto INIT
goto USAGE

:INIT
pushd "%~dp0..\.." >nul
if errorlevel 1 exit /b 1
if not exist "Cargo.toml" goto NO_MANIFEST
where cargo.exe >nul 2>&1
if errorlevel 1 goto NO_CARGO
if not defined CARGO_BUILD_JOBS set "CARGO_BUILD_JOBS=8"
echo [Craft Compositor] %MODE% ^| jobs=%CARGO_BUILD_JOBS%
echo [Workspace] "%CD%"
echo [Started] %DATE% %TIME%
if /i "%MODE%"=="release" goto RELEASE
if /i "%MODE%"=="debug" goto DEBUG
if /i "%MODE%"=="check" goto CHECK
goto TEST

:RELEASE
cargo build --workspace --release --jobs "%CARGO_BUILD_JOBS%"
goto RESULT

:DEBUG
cargo build --workspace --jobs "%CARGO_BUILD_JOBS%"
goto RESULT

:CHECK
cargo check --workspace --all-targets --jobs "%CARGO_BUILD_JOBS%"
goto RESULT

:TEST
cargo test --workspace --jobs "%CARGO_BUILD_JOBS%"
goto RESULT

:RESULT
set "RESULT=%ERRORLEVEL%"
echo [Finished] %DATE% %TIME%
if "%RESULT%"=="0" (
    echo [Craft Compositor] SUCCESS: %MODE%
) else (
    echo [Craft Compositor] FAILED: %MODE% ^| exit code %RESULT%
)
popd
exit /b %RESULT%

:NO_MANIFEST
echo ERROR: Cargo.toml not found in "%CD%".
popd
exit /b 1

:NO_CARGO
echo ERROR: cargo.exe not found in PATH. Install Rust with rustup.
popd
exit /b 1

:USAGE
echo Usage: scripts\build\build.cmd [release^|debug^|check^|test]
exit /b 2
