@echo off
rem Build NimbleBar and pack a release: dist\NimbleBar-<version>.zip and,
rem beside it, NimbleBar-<version>-SHA256.txt with the checksums of the zip
rem and of the two programs in it. <version> is the package's version in
rem Cargo.toml. The zip holds one folder, NimbleBar, with the programs, the
rem documents their README links to, the licence texts and the examples. The
rem README's pictures stay out: they are a third of the download.
rem Run from Command Prompt, in a clean checkout of the commit to release
rem (RELEASING.md). It starts nothing and changes nothing outside dist\.
setlocal
cd /d "%~dp0.."

rem The first "version = " line in Cargo.toml is the package's own.
set VER=
for /f "tokens=3 delims= " %%v in ('findstr /b /c:"version = " Cargo.toml') do if not defined VER set VER=%%~v
if not defined VER (
    echo Couldn't find the version in Cargo.toml.
    exit /b 1
)

cargo build --release --locked || exit /b 1

set STAGE=dist\stage
set OUT=%STAGE%\NimbleBar
set ZIP=dist\NimbleBar-%VER%.zip
set SUMS=dist\NimbleBar-%VER%-SHA256.txt
if exist "%STAGE%" rmdir /s /q "%STAGE%"
if exist "%ZIP%" del "%ZIP%"
if exist "%SUMS%" del "%SUMS%"
mkdir "%OUT%" || exit /b 1

copy /y target\release\nimblebar.exe "%OUT%\" >nul || exit /b 1
copy /y target\release\nimblebar-guard.exe "%OUT%\" >nul || exit /b 1
rem The documents keep the repository's folders, so the links between them work.
for %%F in (README.md CONTRIBUTING.md LICENSE) do (
    copy /y "%%F" "%OUT%\" >nul || exit /b 1
)
for %%D in (docs licenses) do (
    xcopy /e /i /q /y "%%D" "%OUT%\%%D" >nul || exit /b 1
)
rmdir /s /q "%OUT%\docs\images" || exit /b 1
rem So the README in the zip goes without its pictures, and without the words
rem between "<!-- picture -->" and "<!-- /picture -->", which are only about
rem them. Stops if a link to a picture is left.
powershell -NoProfile -Command "$ErrorActionPreference='Stop'; $f = '%CD%\%OUT%\README.md'; $t = [IO.File]::ReadAllText($f); $t = $t -replace '(?s)<!-- picture -->.*?<!-- /picture -->', '' -replace '(?m)^.\[[^\]]*\]\(docs/images/[^)]*\)\r?\n(\r?\n)?', '' -replace '(?m)^<img src=.docs/images/[^>]*>\r?\n(\r?\n)?', ''; if ($t.Contains('docs/images') -or $t.Contains('picture -->') -or -not $t.Contains('### Live icons')) { throw 'The README still links to a picture, or lost more than its pictures.' }; [IO.File]::WriteAllText($f, $t)" || exit /b 1
copy /y .github\SECURITY.md "%OUT%\docs\" >nul || exit /b 1
mkdir "%OUT%\examples"
for %%F in (nimblebar.example.ini nimblebar-devices.example.txt) do (
    copy /y "examples\%%F" "%OUT%\examples\" >nul || exit /b 1
)
mkdir "%OUT%\battery-scripts"
copy /y examples\battery-scripts\*.ps1 "%OUT%\battery-scripts\" >nul || exit /b 1
mkdir "%OUT%\phone"
copy /y examples\phone\*.ps1 "%OUT%\phone\" >nul || exit /b 1
mkdir "%OUT%\settings\icons"
copy /y "examples\icons\Put your icons here.txt" "%OUT%\settings\icons\" >nul || exit /b 1

rem The Rust standard library's own notices, from the toolchain that built
rem the programs (THIRD-PARTY-LICENSES.txt says where this comes from).
for /f "delims=" %%S in ('rustc --print sysroot') do set SYSROOT=%%S
if exist "%SYSROOT%\share\doc\rust\COPYRIGHT-library.html" (
    copy /y "%SYSROOT%\share\doc\rust\COPYRIGHT-library.html" "%OUT%\licenses\Rust-standard-library-COPYRIGHT.html" >nul
) else (
    echo Note: this Rust toolchain has no share\doc\rust\COPYRIGHT-library.html; the zip goes without it.
)

rem Windows' own tar writes a zip with the NimbleBar folder at its top.
"%SystemRoot%\System32\tar.exe" -a -c -f "%ZIP%" -C "%STAGE%" NimbleBar || exit /b 1

powershell -NoProfile -Command "$ErrorActionPreference='Stop'; $lines = foreach ($f in '%ZIP%','%OUT%\nimblebar.exe','%OUT%\nimblebar-guard.exe') { (Get-FileHash -Algorithm SHA256 $f).Hash.ToLower() + '  ' + (Split-Path $f -Leaf) }; [IO.File]::WriteAllText('%SUMS%', ($lines -join [char]10) + [char]10)" || exit /b 1

rmdir /s /q "%STAGE%"
echo Made %ZIP%
echo Made %SUMS%
type "%SUMS%"
endlocal
