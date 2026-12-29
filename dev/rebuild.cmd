@echo off
rem Rebuild NimbleBar while it runs and switch the running bar to the new
rem build, from Command Prompt (dev/rebuild.sh does the same from bash).
rem cargo can't overwrite a running exe, but Windows lets it be renamed, so
rem the running pair is moved aside first; the bar then restarts itself.
setlocal
cd /d "%~dp0.."
set REL=target\release
set STAMP=%RANDOM%%RANDOM%
for %%E in (nimblebar nimblebar-guard) do if exist "%REL%\%%E.exe" move /y "%REL%\%%E.exe" "%REL%\old-%%E-%STAMP%.exe" >nul
cargo build --release
if not exist "%REL%\nimblebar.exe" (
    echo Build failed; putting the previous exes back.
    for %%E in (nimblebar nimblebar-guard) do if exist "%REL%\old-%%E-%STAMP%.exe" move /y "%REL%\old-%%E-%STAMP%.exe" "%REL%\%%E.exe" >nul
    exit /b 1
)
"%REL%\nimblebar.exe" --restart || explorer.exe "%CD%\%REL%\nimblebar.exe"
timeout /t 3 /nobreak >nul
del /q "%REL%\old-nimblebar*.exe" 2>nul
endlocal
