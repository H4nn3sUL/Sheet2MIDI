# Third-party software

Sheet2MIDI 2.0 ships **no third-party binaries**. The release archive contains
only the Sheet2MIDI executable, this documentation and the MIT license.
Everything else is fetched on demand or is already part of Windows.

## Audiveris 5.11.0 — AGPL-3.0

Optical music recognition. Sheet2MIDI downloads the official Windows installer
from the Audiveris GitHub release on request, verifies it against a pinned
SHA-256 checksum, and unpacks it into the per-user application data folder
with the Windows Installer administrative mode (no administrator rights
required). It is never bundled with Sheet2MIDI.

- Project: https://github.com/Audiveris/audiveris
- License: GNU Affero General Public License v3.0
- Download: https://github.com/Audiveris/audiveris/releases/download/5.11.0/Audiveris-5.11.0-windows-x86_64.msi
- SHA-256: `ac221b0d39a90e32b7f43dbf9f5d5a45ff8b5424076af21b65278955688dac71`

The unpacked engine includes its own Java runtime, which is distributed by the
Audiveris project under its own license terms.

## MuseScore — GPL-3.0 (optional)

Used only for MP3 and OGG export. Sheet2MIDI never downloads or bundles
MuseScore; it uses an installation you provide yourself.

- Project: https://musescore.org
- License: GNU General Public License v3.0

## Windows components

PDF pages are rendered with the built-in `Windows.Data.Pdf` API. Downloads use
the `curl.exe` shipped with Windows. No extra PDF library or downloader is
bundled.

## Rust crates

The executable is built from open-source crates (egui/eframe, image, rfd,
roxmltree, zip, sha2, serde, windows, and their dependencies). Their licenses
are permissive (MIT, Apache-2.0, BSD) and are listed in `Cargo.lock`.
