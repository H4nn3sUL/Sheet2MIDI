# Sheet2MIDI 0.4.0

## What changed

- Updated desktop layout with a simpler default view and an advanced diagnostics view.
- Added per-file progress, approximate remaining time and a clear-finished queue action.
- Added file and folder pickers for engine paths, broader MuseScore discovery and clearer fallback guidance.
- MuseScore overrides now accept either the executable or its installation folder.
- OMR retries use distinct staff-spacing targets. Low-resolution messaging now requires a specific low interline report instead of generic resolution-related log text.
- Preserved the 18 interface languages.

## Portable Windows build

Extract the ZIP to a writable folder and run Sheet2MIDI.exe. Audiveris, MuseScore Studio and the required runtimes are included in the portable package.

## Notes

Remaining-time values are estimates and can shift with page count, scan quality and machine speed. Some engine logs and rare operating-system errors may remain in English. MuseScore remains the bundled fallback for notation outside the Rust MIDI exporter's supported subset.

Review the third-party source and redistribution notes before sharing the bundle.
