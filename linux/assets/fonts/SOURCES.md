# Bundled fonts

All four are licensed under the SIL Open Font License 1.1 (licence texts beside them). They stand in for
Windows fonts that cannot be redistributed (`shared/spec/decisions.md`, Interface → Fonts). The app
registers them at launch with `CTFontManagerRegisterFontsForURL` (process scope).

| File | Family / use | Upstream URL | SHA-256 |
|---|---|---|---|
| `BarlowSemiCondensed-SemiBold.ttf` | Barlow Semi Condensed SemiBold (Head, for Bahnschrift) | https://github.com/google/fonts/raw/main/ofl/barlowsemicondensed/BarlowSemiCondensed-SemiBold.ttf | `bd299f4bc5b44d30be8d42e9bad3a5df7d66af1cd55d0ed72a8b8916360a1424` |
| `BarlowCondensed-Bold.ttf` | Barlow Condensed Bold (Display, for Bahnschrift Condensed Bold) | https://github.com/google/fonts/raw/main/ofl/barlowcondensed/BarlowCondensed-Bold.ttf | `e476562ec9c1e16cf16475895b511f08c804f438cc9a9f80a44ea50a0eeb5b65` |
| `Caveat-wght.ttf` | Caveat variable (drawn at weight 700; for Ink Free) | https://github.com/google/fonts/raw/main/ofl/caveat/Caveat%5Bwght%5D.ttf (saved as `Caveat-wght.ttf`) | `0bdb6b660482d31531b3945849fba5916b3ef8695da7024a9e6b9ee3c4157988` |
| `CascadiaMono-Regular.ttf` | Cascadia Mono Regular (Labels, chips, mono text) | `ttf/static/CascadiaMono-Regular.ttf` inside https://github.com/microsoft/cascadia-code/releases/download/v2407.24/CascadiaCode-2407.24.zip (zip SHA-256 `e67a68ee3386db63f48b9054bd196ea752bc6a4ebb4df35adce6733da50c8474`) | `06520d032ec274fa5040b22c6f4a1d829081b24ba40b2da56dae89bf10c7b481` |

Licence files:

| File | Upstream URL |
|---|---|
| `OFL-BarlowSemiCondensed.txt` | https://github.com/google/fonts/raw/main/ofl/barlowsemicondensed/OFL.txt |
| `OFL-BarlowCondensed.txt` | https://github.com/google/fonts/raw/main/ofl/barlowcondensed/OFL.txt |
| `OFL-Caveat.txt` | https://github.com/google/fonts/raw/main/ofl/caveat/OFL.txt |
| `OFL-Cascadia.txt` | https://raw.githubusercontent.com/microsoft/cascadia-code/v2407.24/LICENSE |

Downloaded 4 December 2026.

## Added for parity with Windows (4 December 2026)

| File | Stands in for (Windows) | Source | SHA-256 |
|---|---|---|---|
| Inter.ttf | Segoe UI Variable (interface text) | https://github.com/google/fonts/blob/main/ofl/inter/Inter%5Bopsz,wght%5D.ttf | 29160a80ff49ddcab2c97711247e08b1fab27a484a329ce8b813d820dc559031 |
| Gelasio.ttf | Georgia (same metrics) | https://github.com/google/fonts/blob/main/ofl/gelasio/Gelasio%5Bwght%5D.ttf | 4daecea457258c9ebeb8bc99ed3fd24353618bfad3ea4b93fa0b5d0468fc04e4 |
| Gelasio-Italic.ttf | Georgia Italic | https://github.com/google/fonts/blob/main/ofl/gelasio/Gelasio-Italic%5Bwght%5D.ttf | 52559e845a4d33514e5f93bb9ae7dbeae1894a53f2c565a15f18af40cd337c09 |
| LiberationMono-Regular.ttf, LiberationMono-Bold.ttf | Courier New (same metrics) | https://github.com/liberationfonts/liberation-fonts/files/7261482/liberation-fonts-ttf-2.1.5.tar.gz (archive SHA-256 7191c669bf38899f73a2094ed00f7b800553364f90e2637010a69c0e268f25d0) | f2b83c76…22c1 (Regular), bd62a067…67bb (Bold) |

Licences: OFL-Inter.txt, OFL-Gelasio.txt and OFL-LiberationMono.txt, all SIL Open Font License 1.1.
