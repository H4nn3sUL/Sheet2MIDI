# Sheet2MIDI 1.0.0

## What's included

- Portable Windows desktop app with 18 interface languages.
- Five selectable themes. Midnight is the default.
- Batch queue, page selection, progress estimates, BPM controls and transposition.
- Local OMR diagnostics and retained run logs.
- Automatic image scaling with retries that stay below Audiveris' 20-million-pixel limit.
- Failed or blank PDF pages no longer cancel usable pages. Compatible score pages are merged before MIDI export.
- MuseScore discovery accepts the executable or installation folder. CLI exports use factory settings and tolerate recoverable score warnings.
- Rust MIDI export for supported notation and bundled MuseScore fallback for complex notation.

## Portable Windows build

Extract the ZIP to a writable folder and run `Sheet2MIDI.exe`. The package includes the application engines and notices. This release draft does not publish automatically.

## Verification

The three PDFs in the local `pdf tests` folder and the two reported example PDFs were converted successfully on the maintainer's Windows machine. Results can vary with source scans. Review MIDI output for OMR mistakes before use.

## Licenses

The wrapper license and third-party notices are included in the repository and portable package. See `THIRD_PARTY.md` and `THIRD_PARTY_NOTICES/`.
