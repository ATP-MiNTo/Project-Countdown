@echo off
rem Builds Project Countdown from source and runs it. Cargo rebuilds only what changed.
rem Paths stay out of parenthesised blocks: "Program Files (x86)" would break them.
setlocal

cd /d "%~dp0.." || goto no_folder

where cargo >nul 2>&1 && goto have_cargo
if exist "%USERPROFILE%\.cargo\bin\cargo.exe" set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
where cargo >nul 2>&1 || goto no_cargo

:have_cargo
set "RUST_MAJOR="
set "RUST_MINOR="
for /f "tokens=2" %%v in ('rustc --version 2^>nul') do for /f "tokens=1,2 delims=.-" %%a in ("%%v") do (set "RUST_MAJOR=%%a" & set "RUST_MINOR=%%b")
if not defined RUST_MINOR goto old_rust
if %RUST_MAJOR% GTR 1 goto have_rust
if %RUST_MINOR% LSS 92 goto old_rust

:have_rust
rem Run vswhere from its own folder, so that no quoted path goes through "for /f".
set "VCTOOLS="
pushd "%ProgramFiles(x86)%\Microsoft Visual Studio\Installer" 2>nul || goto no_build_tools
for /f "usebackq delims=" %%i in (`.\vswhere.exe -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2^>nul`) do set "VCTOOLS=%%i"
popd
if not defined VCTOOLS goto no_build_tools

set "CARGO_TARGET_DIR=%CD%\target"
echo Building Project Countdown...
cargo build --release --locked --package countdown --features custom-protocol
if errorlevel 1 goto build_failed

"%CD%\target\release\countdown.exe" %*
exit /b %ERRORLEVEL%

:no_folder
echo Could not open the project folder. 1>&2
exit /b 1

:no_cargo
echo Rust is not installed. Install it from https://rustup.rs and start again. 1>&2
exit /b 1

:old_rust
echo Rust 1.92 or newer is needed. Run "rustup update stable" and start again. 1>&2
exit /b 1

:no_build_tools
echo Microsoft C++ Build Tools are missing. Install "Desktop development with C++" from https://visualstudio.microsoft.com/visual-cpp-build-tools/ and start again. 1>&2
exit /b 1

:build_failed
echo The build failed. See the messages above. 1>&2
exit /b 1
