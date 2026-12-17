# epub-multi

Reads and writes several renditions (OPF) in one EPUB 3 container.
It handles the selection attributes of container.xml (`rendition:layout`, `rendition:label` and so on) and `META-INF/metadata.xml`
of [EPUB Multiple-Rendition Publications](https://www.w3.org/TR/epub-multi-rend-11/).

- Writing: puts an uncompressed `mimetype` first, adds any files and OPFs, and writes container.xml last
- Reading: checks the mimetype and returns the rootfile and OPF of every rendition
- Readers without multiple-rendition support open the first rootfile, so put the version you want as the default first

Renpitsu uses it to put two versions, the author's layout (fixed layout) and the reflowable text (manuscript), in one file. MIT license.
