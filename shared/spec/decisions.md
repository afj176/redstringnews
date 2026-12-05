# Parity decisions

> **Windows status (4 December 2026):** these changes are in the Windows app: English dates and en-US numbers, the three checksum commands, finding files again after a restore (`Desk.LocalFile`), empty `REDSTRING_HOME` treated as unset, and `FAIL <name>` from the check runner.

These answer the open questions the spec raised. Where an item says "Windows changes too", the Windows app is updated in the same pull request that brings it to macOS and Linux.

## Kept exactly as Windows does it

- **Bytes on disk:** line endings, byte-order marks, GraphML with no XML declaration, and JSON escaping (`json-encoding.md`) all follow Windows byte for byte. The rule is the same everywhere: write CRLF wherever Windows writes a line with a line-writing call, and LF wherever the text has a literal `\n`. Hashes and exact-text comparisons depend on this.
- **Lengths** count UTF-16 code units: passage size, previews, slugs and caps. Swift: `utf16.count`. Rust: `encode_utf16().count()`. Case-insensitive matching must not change the length.
- **Rounding** is half to even where Windows rounds.
- **Small quirks:** queries with no defined order and harmless leftovers (vector rows after a delete) are copied, not fixed in only one app. Changing them later is a decision for all three apps.
- **Timeouts:** a timeout does not fall back to another service (Brave → DuckDuckGo, page → Wayback). This is current Windows behaviour and is kept.

## Decided

| Topic | Decision |
|---|---|
| Model advice on Apple Silicon | Memory is shared but the graphics chip runs models. macOS sizes picks from `MTLDevice.recommendedMaxWorkingSetSize` on the graphics path, not half of RAM on the CPU path. This is a deliberate difference, recorded here. |
| macOS runtime | llama.cpp `b12716` macOS arm64 build with the `metal` backend, install folder `b12716-metal`. Intel Macs use the x64 build on the CPU. |
| Linux CUDA | llama.cpp `b12716` Linux CUDA 12.8 build (needs driver 12080 or later); otherwise Vulkan, then CPU. |
| Dates in exports | Always English month names ("4 December 2026") on every OS. Windows changes too. |
| Checksum instructions in the evidence-pack README | The README lists all three commands: `certutil -hashfile <file> SHA256` (Windows), `shasum -a 256 <file>` (macOS), `sha256sum <file>` (Linux). Windows changes too. |
| Windows-specific wording | Text that names Windows (OCR, encryption, Windows Hello, `vec0.dll`) gets a key per platform in `strings/en.json`: `.windows`, `.macos` and `.linux`. |
| Paths after restore on another machine | A stored absolute path that does not exist is looked up again by its path relative to the data folder (media/…, snapshots/…) under the new data folder. Windows changes too. Without this, pictures and kept copies are lost when moving between computers. |
| Empty `REDSTRING_HOME` | Treated as unset on every OS. Windows changes too. |
| Hidden files when bringing in a folder | Windows: the hidden attribute. macOS: dot-files and the hidden flag. Linux: dot-files. |
| PDF text | Each OS uses its own reader (PdfPig on Windows, PDFKit on macOS, poppler on Linux). Text can differ slightly, so quote checks on PDFs normalise whitespace the same way on all three. This difference cannot be avoided. |
| Check runner failure output | All three print `FAIL <name>` to stderr and exit 1. Windows changes too. |
| Test story fixture | `fixtures/test-story.json` is the one source; the checks use it too. |

## Interface

| Topic | Decision |
|---|---|
| Cork board texture | `design/cork.png` (1480×1000) was rendered once from the Windows algorithm (`Board.cs`, `new Random(207)`) with .NET itself, so it is pixel-identical. macOS and Linux draw this image. |
| Fonts | Bahnschrift and Ink Free cannot be redistributed. macOS and Linux bundle OFL-licensed stand-ins: Barlow Semi Condensed (for Bahnschrift), Caveat (for Ink Free) and Cascadia Mono. Georgia and Courier New come from the system, falling back to the families listed in `tokens.json`. |
| Confirmation dialogs | Same as Windows: the highlighted default button is the safe choice ("Keep"), and the destructive action is the plain button. |
| Locale | Dates in the title bar and number grouping use English names and en-US grouping on every OS. Windows changes too. |
| WinUI default colours (disabled, pressed, toggle accent, warning toast, tooltip) | Use the values in `tokens.json`. Check them against Windows screenshots during review. |
| Platform wording | `.macos` and `.linux` variants in `strings/en.json` use each system's own terms: menu bar or tray, Touch ID or the system password, Finder or Files. |

## Linux

Choices made while porting the data layer (`linux/newsroom`). Each follows the spec above unless it says otherwise.

| Topic | Decision |
|---|---|
| PDF text | The pure-Rust `pdf-extract` crate (0.7, with its re-exported `lopdf` for the title and creation date), not poppler. This avoids a system library; text can differ slightly from PdfPig, as the "PDF text" decision above already allows. Scanned pages go through the readers: `pdftoppm` (poppler-utils) renders a page at 202 dpi (2.8 pixels per point) for Tesseract, only when both are installed. |
| Text in scans and photos | The `tesseract` command when installed (`imports::Tesseract`), otherwise no picture reader. Lines are joined with `\n` and blank lines dropped, like Windows OCR lines. The picture note reads `Text read by Tesseract text recognition; check it against the picture.` |
| Audio conversion | `ffmpeg` converts to 16 kHz mono 16-bit PCM. The pieces, silence threshold and `[mm:ss]` lines are as on Windows (`imports::transcribe`). If it fails: `This computer cannot read the sound in this file ({reason}).` |
| File encryption | The newsroom encrypts its own files (`protection`). **Key:** 32 random bytes made on the first encrypt and kept only in the login keyring through the Secret Service (GNOME Keyring, KWallet…), attributes `application=redstringnews`, `purpose=newsroom-key`, `root=<absolute data folder>`, created in the `default` collection (never the session one). It is never written to disk or a log; a locked keyring is unlocked through the system prompt. **Memory:** `desk.sqlite3` becomes a SQLCipher 4 database keyed with the raw key (`PRAGMA key = "x'…'"`); at start `apply_pending` folds the WAL in, copies the database with `sqlcipher_export` into `desk.sqlite3.rsne-new`, checks it (`quick_check`, same schema count) and renames it over the old file; turning off does the reverse. FTS5 and sqlite-vec work unchanged. `encrypted` = `desk.sqlite3` does not start with the SQLite header. **Files:** everything under `media/`, `snapshots/` and `before-restore-*`, and `*.json`/`*.txt` in the root, is sealed per file with AES-256-GCM: `RSNE1`, a 12-byte nonce, ciphertext and tag (the magic is the associated data), written to a temp file and renamed, keeping permissions and modification time. All reads and writes of those files go through `protection::read_file`/`write_file` (`Desk::read_file`/`write_file`): new files are sealed while the memory is encrypted; plain files always read as they are. Files opened in another app get a decrypted copy in `$XDG_RUNTIME_DIR/redstringnews-open` (0700/0600), removed at the next start. **Markers, order and counts** are as on Windows (data.md 16). Messages: `The newsroom's files are encrypted for this Linux account ({n} files and folders).`, `Encryption is off for the newsroom's files ({n} files and folders).`, `This computer could not encrypt the newsroom's files: {reason} File encryption keeps its key in the login keyring (Secret Service), which must be running and unlocked. Full-disk encryption (LUKS) protects the whole drive instead.` and `This computer could not turn encryption off: {reason}`. `available()` = a Secret Service answers and has a default collection. If the key cannot be read at start the desk does not open (`Red String News could not open the encrypted memory: {reason} Unlock the login keyring (Secret Service) and start Red String News again.`, shown as the Encryption warning) and nothing is changed. **Backups and exports stay plain** in the shared format (the memory is copied out with `sqlcipher_export` to a plain file); restoring onto an encrypted newsroom encrypts the restored files again, and waits for the next start if the key is not at hand. Tests: `cargo test -p newsroom protection`; the real-keyring test runs with `RSN_KEYRING_TESTS=1` under `dbus-run-session` with `gnome-keyring-daemon --start --components=secrets` and a throwaway HOME holding an unencrypted test `login` keyring. |
| `Machine` in `backup.json` | `Linux`. |
| Evidence-pack README checksum line | `checksums.sha256 — SHA-256 of every file here. Check with: certutil -hashfile <file> SHA256 (Windows), shasum -a 256 <file> (macOS) or sha256sum <file> (Linux)` followed by `\n`. This is the exact text the three apps should share. |
| Missing sqlite-vec | The `PrepareVectors` error reads `The vector search component (sqlite-vec) is missing from the app.` sqlite-vec is compiled in, so this should not happen. |
| Restored paths | `Desk::local_file` looks a missing `…/media/<name>` or `…/snapshots/<name>` path up again under the current data folder, following "Paths after restore" above. Figures, snapshots and exports use it. |
| Data root | `$REDSTRING_HOME` when it is set and not empty, else `$XDG_DATA_HOME/RedStringNews`, else `~/.local/share/RedStringNews`. |
| Shared files | `$REDSTRING_SHARED`, else `../share/redstringnews` next to the binary, else the repository's `shared/` folder. |
| URLs | Parsed and normalised with the `url` crate (WHATWG). It matches .NET `AbsoluteUri` for ordinary http(s) URLs. IDN hosts become punycode in the stored URL, where .NET may keep Unicode; see data.md 19.5. |
| Email date parsing | RFC 2822, then RFC 3339, via chrono. .NET also accepts some looser forms. Unparseable dates give `""`, as on Windows. |
| Check runner | Checks that need modules not ported yet print `TODO <name>` on standard error, in order, and never `PASS`. Their effects on the shared desk are copied from the fixtures so later checks see the Windows data. |

### Linux: models and hardware

- **Graphics card ID:** Linux has no adapter LUIDs. `luid` is the card's PCI address packed as `1<<32 | domain<<16 | bus<<8 | dev<<3 | fn`. A value of 0 means no readings.
- **Child processes** (llama-server) are started from one long-lived spawner thread, each with `PR_SET_PDEATHSIG(SIGKILL)` and its own process group. On Linux the death signal follows the thread that forked the child, not the process. `stop()` kills the group and waits up to 5 s. The runtime folder is put first on `LD_LIBRARY_PATH`. This matches the Windows rule that the server dies with the app.
- **Installed RAM** is the number of online memory blocks × the block size, falling back to `MemTotal` capped by the cgroup limit.
  - A discrete card's memory is its largest device-local Vulkan heap; AMD sysfs values are used first when present.
  - Integrated graphics report shared memory.
  - The driver text comes from `/sys/module/<driver>/version`. Cards that Vulkan does not list get their names from `pci.ids`.
- **Messages:** "Not enough space" names the mount point (for example `/home`) where Windows shows `C:\`. The no-build message reads `llama.cpp has no build for Linux {arch}.`
- **Download lock:** `.part` files are locked with `flock`, as Windows opens them with `FileShare.None`.
- **Number display** uses a .NET-style fixed format (15 significant digits, rounding half away from zero) and en-US `N0`.
- **Stalled downloads:** a 60 s socket timeout per read detects them. It also limits the wait for response headers, which .NET does not limit.
- **HTTP client:** `reqwest` (blocking) for everything. Research, records and the wire use their guarded clients. Models use three: the web (GitHub, Hugging Face; calls set their own timeouts), downloads (a 60-second stall timeout on each read, no decompression so byte ranges stay exact), and the local llama-server (no proxy, no redirects, no timeout). The User-Agent and timeouts are as on Windows.

## macOS

Choices made while porting the data layer (`macos/Sources/NewsroomKit`, Swift 6). Each follows the spec above unless it says otherwise.

| Topic | Decision |
|---|---|
| File encryption | Data protection classes (`FileProtectionType`). Turning it on sets `completeUntilFirstUserAuthentication` on every covered path, and turning it off sets `none`. Covered paths, their order, the markers and the count are as on Windows (data.md 16). `encrypted` reads the class of `desk.sqlite3`. Messages: `The newsroom's files are encrypted for this Mac account ({n} files and folders).`, `Encryption is off for the newsroom's files ({n} files and folders).`, `macOS could not encrypt the newsroom's files: {reason} File encryption needs a Mac with Apple silicon or the Apple T2 chip. FileVault protects the whole drive instead.` and `macOS could not turn encryption off: {reason}`. Builds for other systems fail the change with a `could not` message. |
| PDF text | PDFKit (`#if canImport(PDFKit)`). Text can differ slightly from PdfPig, as "PDF text" above allows. Scanned pages are rendered at 2.8 times their size (1200–4096 pixels wide) for Vision. |
| Text in scans and photos | Vision `VNRecognizeTextRequest` (accurate, with language correction). Lines are joined with `\n`. The picture note reads `Text read by macOS text recognition; check it against the picture.` |
| Audio conversion | AVFoundation (`AVAssetReader`) converts to 16 kHz mono 16-bit PCM. The pieces, silence threshold and `[mm:ss]` lines are as on Windows (`Transcription`). If it fails: `macOS cannot read the sound in this file ({reason}).` |
| Readers, embedder and page fetch | These are seams, not modules. `Readers` holds optional closures for pictures, PDF pages and speech (`Readers.none` reads none). `Embedder` is a protocol that the models code implements. `Snapshots.keep` takes a `Fetch` closure from the research code. |
| `Machine` in `backup.json` | `macOS`. |
| Evidence-pack README checksum line | The same text as Windows and Linux (see "Linux" above). |
| Missing sqlite-vec | `The vector search component (sqlite-vec) is missing from the app.` SQLite, FTS5 and sqlite-vec are compiled in (the `CSQLite` target). |
| Hidden files | When a folder is brought in, names starting with `.` and files with the macOS hidden flag are skipped. |
| Regular expressions | `NSRegularExpression` always uses `useUnixLineSeparators`, so `.` and `$` treat only `\n` as a line end, as .NET does. |
| Type names | `Collection`, `Bundle` and `XmlNode` would clash with Swift and Foundation, so they are named `KeptCollection`, `ExportBundle` and `XElement`. All other public names are the C# names in lowerCamelCase. |
| Zip and deflate | Written in Swift with no system library. Compression levels follow Windows: the files in a backup use fastest, while its checksums and `backup.json` use optimal, as do evidence packs. |
| Check runner | As on Linux, checks that need modules not ported yet print `TODO <name>` on standard error and never `PASS`. The runner exits with 2 when any check is TODO, 1 when a check fails, and 0 only when every check passes. |
