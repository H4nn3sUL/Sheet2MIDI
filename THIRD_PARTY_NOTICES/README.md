# Third-party notices and source provenance

The MIT license in the repository root applies only to the original Sheet2MIDI wrapper, interface and documentation. Third-party components retain their own licenses. The portable package invokes Audiveris and MuseScore as separate processes.

See [Source access and redistribution](SOURCE_ACCESS.md) for versioned source
links, the WebView2 notice and unresolved provenance checks.

| Component | Bundled version | License | Original source / release |
| --- | --- | --- | --- |
| Audiveris | 5.11.0 | AGPL-3.0 | [Source](https://github.com/Audiveris/audiveris/tree/5.11.0) · [Release](https://github.com/Audiveris/audiveris/releases/tag/5.11.0) |
| MuseScore Studio | 4.7.8 | GPL-3.0 | [Source](https://github.com/musescore/MuseScore/tree/v4.7.8) · [Release](https://github.com/musescore/MuseScore/releases/tag/v4.7.8) |
| Azul Zulu OpenJDK CRaC CA | 25.0.3+9 LTS, Zulu25.34+17 | GPL-2.0 with Classpath Exception and component terms | [OpenJDK 25 updates](https://github.com/openjdk/jdk25u/tree/jdk-25.0.3%2B9) · [Azul OpenJDK terms](https://www.azul.com/products/core/openjdk-terms-of-use/) · [Azul source information](https://www.azul.com/downloads/) |
| Poppler | 26.11.0 | GPL-2.0 or later / component-specific terms | [Original source](https://gitlab.freedesktop.org/poppler/poppler) · [Releases](https://poppler.freedesktop.org/) |
| Microsoft Edge WebView2 Fixed Runtime | 159.0.4402.78 x64 | Microsoft proprietary terms | [Official downloads](https://developer.microsoft.com/en-us/microsoft-edge/webview2/) · [Distribution terms and guidance](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution). Microsoft does not publish the runtime's complete source. |
| MuseScore MS Basic sound resources | As shipped with MuseScore 4.7.8 | See accompanying notice | [MuseScore source](https://github.com/musescore/MuseScore/tree/v4.7.8) |
| Tauri | Versions pinned in Cargo.lock | MIT / Apache-2.0 | [Source](https://github.com/tauri-apps/tauri) |

The license texts in this directory cover the principal components. The WebView2 license text is a transcription from the [license reference](https://github.com/aboutcode-org/scancode-toolkit/blob/develop/src/licensedcode/data/licenses/ms-edge-webview2-fixed.LICENSE); Microsoft's terms govern. OpenJDK module notices remain in `engines/audiveris/runtime/legal/`. Poppler dependency notices remain in `engines/poppler/Library/share/licenses/`. MuseScore sound notices remain in `engines/musescore/sound/`.

The bundled Poppler executable was taken from the local development runtime. Its exact build recipe and full dependency source provenance have not been independently established. Before distributing a binary, verify the corresponding source and notices for that build and its dependencies. Upstream links alone may not satisfy every redistribution obligation.
