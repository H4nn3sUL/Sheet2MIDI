# Source access and redistribution

Sheet2MIDI's MIT license covers the original wrapper only. The bundled
programs are separate executables and retain their own licenses. The following
links identify upstream source and release locations. Match these against the
actual binaries before distributing a new build.

| Component | Source and build information |
| --- | --- |
| Audiveris 5.11.0 | [Release](https://github.com/Audiveris/audiveris/releases/tag/5.11.0) · [Tagged source](https://github.com/Audiveris/audiveris/tree/5.11.0) · [Source archive](https://github.com/Audiveris/audiveris/archive/refs/tags/5.11.0.tar.gz) |
| MuseScore Studio 4.7.8 | [Release](https://github.com/musescore/MuseScore/releases/tag/v4.7.8) · [Tagged source](https://github.com/musescore/MuseScore/tree/v4.7.8) · [Source archive](https://github.com/musescore/MuseScore/archive/refs/tags/v4.7.8.tar.gz) |
| Azul Zulu OpenJDK 25.0.3+9 | [OpenJDK source tag](https://github.com/openjdk/jdk25u/tree/jdk-25.0.3%2B9) · [Azul source information and terms](https://www.azul.com/products/core/openjdk-terms-of-use/) · [Azul downloads](https://www.azul.com/downloads/) |
| Poppler 26.11.0 | [Upstream source](https://gitlab.freedesktop.org/poppler/poppler) · [Releases](https://poppler.freedesktop.org/) · [Conda-forge packaging recipes](https://github.com/conda-forge/poppler-feedstock) |
| WebView2 Fixed Runtime 159.0.4402.78 | [Microsoft distribution guidance](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution) · [Official downloads](https://developer.microsoft.com/en-us/microsoft-edge/webview2/). Proprietary software, with no public complete source. See the accompanying Microsoft terms. |
| MuseScore MS Basic | [MuseScore source](https://github.com/musescore/MuseScore/tree/v4.7.8) and the license in the bundled sound directory. |

The package builder also records Audiveris JAR hashes and embedded Maven
coordinates in `audiveris-jar-inventory.csv` and copies embedded license and
notice files into `audiveris-jar-notices/`. Coordinates are identification
evidence, not proof that all corresponding sources have been supplied. The
inventory includes candidate Maven Central source archives where coordinates
are available. Verify that each archive exists and matches the distributed
artifact, including native classifiers and any patches.

The bundled Audiveris installation includes iText PDF 5.5.13.2.
The [iText 5 licensing information](https://itextpdf.com/how-buy/AGPLv3-license)
describes AGPLv3 and commercial licensing. The [iText 5.5.13.2 source](https://github.com/itext/itextpdf/tree/5.5.13.2)
and the license obligations of the actual Audiveris distribution must also be
checked. Preserve all applicable notices.
Preserve the original notices in each runtime and the MuseScore sound folder.

## Distribution checks

For GPLv3/AGPLv3 network distribution, provide equivalent access to the
corresponding source and clear directions next to the binary. Include required
build scripts, patches and covered dependencies. If source is hosted elsewhere,
the distributor remains responsible for its availability. See
[GPLv3 section 6](https://gcc.gnu.org/onlinedocs/libstdc%2B%2B/manual/appendix_gpl.html)
and [AGPLv3](https://www.gnu.org/licenses/agpl-3.0.html).
For GPLv2, consult [section 3](https://www.gnu.org/licenses/old-licenses/gpl-2.0.html)
for the applicable source delivery alternatives.

The Poppler files in the original portable build came from a local runtime.
Their exact build recipe and all dependency versions have not been verified.
The conda-forge link is a possible lead, not proof of provenance. Before
claiming full compliance, establish the exact source and build inputs for each
covered library, or replace these files with a reproducible, documented build.
The same check applies to third-party JARs and Azul-specific runtime changes.

## Microsoft notice

The bundled Microsoft Edge WebView2 Runtime includes Microsoft Defender
SmartScreen. When enabled, it collects and sends end-user information to
Microsoft as described in the [Microsoft Privacy Statement](https://aka.ms/privacy)
and [Edge Privacy Whitepaper](https://learn.microsoft.com/en-us/microsoft-edge/privacy-whitepaper#smartscreen).
See the accompanying WebView2 terms for distribution requirements, including
protective terms for external users and distributors. Review these terms before
redistribution. Microsoft does not endorse Sheet2MIDI.
