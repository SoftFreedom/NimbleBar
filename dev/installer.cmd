@echo off
rem Make the installer, dist\NimbleBar-<version>-Setup.exe, and add its
rem checksum to NimbleBar-<version>-SHA256.txt. Run dev\release.cmd first:
rem the installer holds what that release zip holds, and nothing is compiled
rem here. It needs Inno Setup 6.3 or later (https://jrsoftware.org/isinfo.php).
rem If ISCC.exe isn't on PATH or in Inno Setup's usual folder, give its full
rem path first:  set ISCC=C:\Tools\Inno Setup\ISCC.exe
rem It installs nothing.
setlocal
cd /d "%~dp0.."

rem The first "version = " line in Cargo.toml is the package's own.
set VER=
for /f "tokens=3 delims= " %%v in ('findstr /b /c:"version = " Cargo.toml') do if not defined VER set VER=%%~v
if not defined VER (
    echo Couldn't find the version in Cargo.toml.
    exit /b 1
)

if not defined ISCC for %%P in (ISCC.exe) do set "ISCC=%%~$PATH:P"
for %%V in (7 6) do (
    if not defined ISCC if exist "%ProgramFiles%\Inno Setup %%V\ISCC.exe" set "ISCC=%ProgramFiles%\Inno Setup %%V\ISCC.exe"
    if not defined ISCC if exist "%ProgramFiles(x86)%\Inno Setup %%V\ISCC.exe" set "ISCC=%ProgramFiles(x86)%\Inno Setup %%V\ISCC.exe"
    if not defined ISCC if exist "%LOCALAPPDATA%\Programs\Inno Setup %%V\ISCC.exe" set "ISCC=%LOCALAPPDATA%\Programs\Inno Setup %%V\ISCC.exe"
)
if not defined ISCC (
    echo Couldn't find Inno Setup's ISCC.exe. Install Inno Setup, or set ISCC to its path.
    exit /b 1
)

set ZIP=dist\NimbleBar-%VER%.zip
set SUMS=dist\NimbleBar-%VER%-SHA256.txt
set SETUP=dist\NimbleBar-%VER%-Setup.exe
set STAGE=dist\stage-setup
if not exist "%ZIP%" (
    echo There is no %ZIP%. Run dev\release.cmd first.
    exit /b 1
)
if not exist "%SUMS%" (
    echo There is no %SUMS%. Run dev\release.cmd first.
    exit /b 1
)
if exist "%STAGE%" rmdir /s /q "%STAGE%"
if exist "%SETUP%" del "%SETUP%"
mkdir "%STAGE%" || exit /b 1
"%SystemRoot%\System32\tar.exe" -x -f "%ZIP%" -C "%STAGE%" || exit /b 1

"%ISCC%" /Qp "/DVersion=%VER%" "/DFiles=%CD%\%STAGE%\NimbleBar" "/DOutput=%CD%\dist" dev\installer.iss || exit /b 1
rmdir /s /q "%STAGE%"

rem Its line replaces the one of an earlier run.
powershell -NoProfile -Command "$ErrorActionPreference='Stop'; $n = Split-Path '%SETUP%' -Leaf; $lines = @([IO.File]::ReadAllLines('%CD%\%SUMS%') | Where-Object { $_ -and -not $_.EndsWith('  ' + $n) }) + ((Get-FileHash -Algorithm SHA256 '%SETUP%').Hash.ToLower() + '  ' + $n); [IO.File]::WriteAllText('%CD%\%SUMS%', ($lines -join [char]10) + [char]10)" || exit /b 1

echo Made %SETUP%
type "%SUMS%"
endlocal
