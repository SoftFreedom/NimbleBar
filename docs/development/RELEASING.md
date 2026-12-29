# Releasing NimbleBar

How a release is made, step by step. It is written so that someone other
than the author could do it, for this project or for a changed version of
their own.

A release is a zip of the two programs with their documents, an installer
holding the same files, and a list of checksums, attached to a tagged commit
on the project's Releases page.

## 1. Choose the version

The version is `version` in `Cargo.toml`, and nowhere else. Change it, run
`cargo build --release` once so `Cargo.lock` follows, and commit both.

Which number goes up decides who hears of it. The daily check shows its
button on the bar only when the first or second number went up:

- `1.0.1` after `1.0.0`: small fixes, as often as you like. Only someone who
  presses **Check for updates** sees it.
- `1.1.0` after `1.0.1`: something people would want to know about, or a fix
  they shouldn't go without.

Text on the project page needs no release at all.

If `Cargo.lock` changed since the last release in any other way (a crate
added, removed or updated), write the licence texts again and commit the
result:

```
powershell -NoProfile -ExecutionPolicy Bypass -File dev\licenses.ps1
```

It rewrites `licenses\THIRD-PARTY-LICENSES.txt` from the crates' own licence files.
Check that the table in `licenses\THIRD-PARTY-NOTICES.md` still matches it.

## 2. Check the commit you mean to release

On Windows, in the repository folder:

```
cargo test --release --locked
cargo clippy --release --locked
cargo build --release --locked
```

All tests pass, and the build and clippy print no warnings. Then run the
build (see "Trying a build" in [DEVELOPING.md](DEVELOPING.md)) and do the one
check that matters most: end `nimblebar.exe` in Task Manager and see Windows'
taskbar come back.

Read the README's "What it doesn't do yet" and "Tested on" once more. If
this release changes either, change the words in the same commit.

## 3. Tag it

```
git tag v1.0.0
git push origin v1.0.0
```

The tag is what ties the download to its source. NimbleBar's log names the
commit a build came from, so build from the tagged commit and from nothing
else: no uncommitted changes, no other branch.

The tag must be `v` and the version in `Cargo.toml`. The updater
(`src/update.rs`) reads the version from the tag and refuses a program that
says it is another one.

## 4. Build the zip and the installer

In Command Prompt, from a clean checkout of the tag:

```
dev\release.cmd
```

It builds both programs with `--locked` and makes two files in `dist\`:

- `NimbleBar-<version>.zip`, holding one folder, `NimbleBar`, with the two
  programs, the documents the README links to, the licence texts and the
  examples. The README's pictures are left out, to keep the download small;
- `NimbleBar-<version>-SHA256.txt`, the SHA-256 checksums of the zip and of
  the two programs in it.

`<version>` is the package's version from `Cargo.toml`. The programs carry
Microsoft's C runtime inside them (`.cargo\config.toml`), so they need no
Visual C++ redistributable on the PC that runs them.

Then the installer, which needs [Inno Setup](https://jrsoftware.org/isinfo.php)
6.3 or later:

```
dev\installer.cmd
```

It compiles nothing: it packs what is in the zip into
`NimbleBar-<version>-Setup.exe` and adds that file's checksum to the same
list. If it can't find Inno Setup, give it the path first:
`set ISCC=C:\Tools\Inno Setup\ISCC.exe`.

Check that the updater can install what you made. This unpacks the zip into
a scratch folder and updates a pretend NimbleBar there:

```
set NIMBLEBAR_TEST_DIST=%CD%\dist
cargo test --lib a_packed_release -- --ignored
```

Never publish the `.pdb` files that the build leaves in `target\release`.
They hold the full paths of the PC they were built on.

## 5. Publish

Make a release for the tag on the project's Releases page and attach the
zip, the installer and the checksum file, under the names they were made
with: the updater looks for the zip and the checksum file by name. The page
then also offers the source of the same tag, which the licence asks for:
whoever gets the programs must be able to get the source of that exact
version from the same place.

README's Languages section links to a PDF of the screens in each language,
attached to the 1.0.0 release. Keep them there. If a later release brings
newer ones, attach those to it and change the links.

The updater offers whatever GitHub calls the latest release. Mark a version
that is only for trying out as a pre-release, and it won't be offered.

In the release notes say:

- what changed since the last release, in plain words;
- what is still missing or untested, or a link to the README section that
  says so;
- that the programs are not signed, so Windows warns the first time;
- the SHA-256 of the zip and of the installer, copied from the checksum file;
- the licence (GPL-3.0-or-later) and that there is no warranty.

Earlier releases stay on the page. Don't delete or replace a published zip:
if one is wrong, publish a new version.

## 6. Try the download

Download the zip from the Releases page with a browser, as a user would, on
a PC that doesn't have NimbleBar. Unzip it, start it, quit it, and check
that Windows' taskbar is back.

Then do the same with the installer, and uninstall it while NimbleBar runs:
Windows' taskbar comes back, `NimbleBar` is gone from the start-up apps, and
your settings are deleted only if you say so.

## Signing

Releases are not signed with a code-signing certificate. Windows SmartScreen
and some browsers warn about unsigned programs that few people have
downloaded yet; the README tells users what they will see.
