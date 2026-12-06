# Data layer and file formats

Source of truth for everything Red String News stores, reads and writes on disk. The
Windows app (C#, `windows/Newsroom/*.cs`) is the reference; every value below was read from
that code. macOS (Swift) and Linux (Rust + GTK 4) must reproduce it exactly.

Files this spec relies on:

| File | What it is |
|---|---|
| `shared/schema/desk.sql` | The full SQLite schema, migrations and creation order. |
| `shared/fixtures/sample-case.json` | The fictional Northbrook sample case, verbatim. |

Reference sources: `Desk.cs`, `Holdings.cs`, `Memory.cs`, `Semantic.cs`, `Backup.cs`,
`Exports.cs`, `Snapshots.cs`, `Protection.cs`, `Imports.cs`, `Sample.cs`, plus what they call
(`Wire.cs` for `Index.Terms`/`Wire.Plain`/`Wire.Readable`, `Facts.cs`, `Research.cs`,
`Models.cs`, `Runtimes.cs`, `Trial.cs`, `Discovery.cs`) and `windows/RedString/Readers.cs`,
`DeskWindow.cs`, `Safekeeping.cs`, `Library.cs`, `Pages.cs`, `Tray.cs`, `MemoryPage.cs`,
`CollectionsPage.cs`, `Cases.cs`, `Exhibits.cs`, `Subjects.cs`.

In this document, "**verbatim**" means copy the string character for character, including
typographic characters (`—`, `…`, `“`, `”`, `’`, `·`, `›`).

---

## 0. Conventions that apply everywhere

These are .NET behaviours that the Swift and Rust code must imitate, because they decide what
ends up in the database and in exported files.

### 0.1 String length and slicing

Every length, limit and substring in this spec counts **UTF-16 code units**, as .NET `string`
does: `Length`, `Substring`, `[..n]`. Examples: the 800-character passage size, the 320-char
`Lead`, the 1600-char embedding cap, the 3,000,000-char import cap and the 48-char slug.
Swift: use `String.utf16`. Rust: count `encode_utf16()` units. Where .NET slices through a
surrogate pair, it leaves a lone surrogate. Text that only contains BMP characters is
unaffected. For astral characters, do the cut on UTF-16 units and replace a lone surrogate
with U+FFFD when converting back to UTF-8. Note this in code, because the result can differ
from Windows in that one case.

### 0.2 Case-insensitive comparison ("OrdinalIgnoreCase")

`Contains(x, StringComparison.OrdinalIgnoreCase)` and `IndexOf(x, OrdinalIgnoreCase)` compare
UTF-16 code unit by code unit after mapping each unit to its **simple invariant upper case**
(one unit to one unit). This keeps lengths equal, so the matched text can be taken from the
original with `Substring(at, needle.Length)`. Do **not** use full Unicode case folding
(`ß`→`ss` changes lengths). Swift and Rust: implement a per-character simple uppercase
(`char::to_uppercase` only when it yields exactly one char, otherwise keep the char).

`ToLowerInvariant()` = per-character simple lowercase, invariant culture (no Turkish rules).

### 0.3 Regular expressions

.NET regex semantics: `\s` = Unicode whitespace, `\b` = Unicode word boundary (`\w` = letters,
digits, connector punctuation, plus non-spacing marks), `\p{L}`, `\p{N}`, `\p{Lu}`, `\p{Nd}`
= Unicode categories, matched per UTF-16 code unit (astral letters are not matched). Rust
`regex` and ICU (`NSRegularExpression`) agree for BMP text. Patterns are quoted exactly below.
C# verbatim strings (`@"..."`) double a quote as `""`. Where that happens, the effective
pattern is shown.

### 0.4 Timestamps

* **ISO "O"** = .NET round-trip format of a UTC `DateTime`: `yyyy-MM-ddTHH:mm:ss.fffffffZ`,
  always 7 fractional digits and a `Z`, e.g. `2026-12-04T09:15:02.1234567Z`. Used for
  `articles.date` (wire, manual add, sample), `runs.date`, `snapshots.taken`,
  `last-backup`, the `*.pending` marker contents, `backup.json` `Created`, and `exported` in
  `data.json`.
* `CURRENT_TIMESTAMP` (SQLite) = `YYYY-MM-DD HH:MM:SS` UTC. Used by column defaults
  (`cases.date`, `facts.created`, `links.created`, `source_info.added`, `collections.created`,
  `watches.created`).
* Local-time stamps: `before-restore-yyyyMMdd-HHmmss` folder names, `commission-day`,
  `looked:*` settings, `trial:*` results date, `crash.log` lines (`yyyy-MM-ddTHH:mm:ss`), and
  the "Prepared …" and "Exported …" lines in exports.

### 0.5 Line endings (Windows reference behaviour)

.NET `StringBuilder.AppendLine` and `StreamWriter.WriteLine` write `Environment.NewLine`,
which is **CRLF (`\r\n`) on Windows**. Literal `\n` inside strings stays LF. So Windows
output mixes the two (for example the dossier heading `"\n## Parties\n"` + CRLF). Indented JSON
(`System.Text.Json`, `WriteIndented = true`) uses `Environment.NewLine` too (CRLF on Windows).
`XDocument.ToString()` always uses CRLF.

**Parity rule:** macOS and Linux write the same bytes as Windows: CRLF wherever this spec
says `⏎`, LF wherever it says `\n`. (Open question, flagged at the end: the team may decide to
standardise on LF everywhere instead. Until then, match Windows.)

In the templates below, `⏎` = the line terminator from `AppendLine` (CRLF), `\n` = a literal LF.

### 0.6 Hex

`Convert.ToHexString` gives **UPPERCASE** hex. Where the code adds `.ToLowerInvariant()`, the
result is lowercase. Each place below says which.

### 0.7 JSON stored in the database

`System.Text.Json` defaults: compact (no whitespace), property names exactly as declared
(PascalCase), properties in declaration order, `null` written as `null`, numbers shortest
round-trip. Default escaping (`JavaScriptEncoder.Default`) applies:

* `"` → `\u0022`, `\` → `\\`, `\n` `\r` `\t` `\b` `\f` → short escapes, other controls
  → `\u00XX`;
* HTML-sensitive `<` `>` `&` `'` `+` `` ` `` → `\u003C` `\u003E` `\u0026` `\u0027` `\u002B` `\u0060`;
* every non-ASCII character → `\uXXXX` (uppercase hex; astral characters as two escaped
  surrogates).

Readers must accept any valid JSON. Writers should reproduce this escaping so the stored bytes
match. That matters because `Revise` compares the stored `draft` text for equality.

Deserialisation is **case-sensitive** on property names (System.Text.Json default). Missing
properties take their defaults.

### 0.8 URL normalisation (`Desk.WebUrl` and `AbsoluteUri`)

`Desk.WebUrl(value)` accepts only an absolute URI whose scheme is `http` or `https` and that has
**no user-info**. Otherwise it throws `ArgumentException("Enter an HTTP or HTTPS address.")`
(verbatim message). Stored URLs are `.NET Uri.AbsoluteUri`:

* scheme and host lower-cased;
* default port removed;
* an empty path becomes `/` (`https://a.org` → `https://a.org/`);
* dot-segments resolved;
* unsafe characters percent-encoded with uppercase hex;
* existing escapes kept.

`AddArticle`, `Keep` and the sample also **drop the fragment** (`UriBuilder { Fragment = "" }`).
`AddFeed` keeps the fragment. Implementers should use a WHATWG-style serialiser and check that
it matches these rules, since URLs are `UNIQUE` keys (see ambiguities).

`Article.Domain` (shown in UI and exports): a URL starting `file:` (case-insensitive) gives
`your files`. Otherwise it is `new Uri(url).IdnHost` (punycode host) with every occurrence of
`www.` removed.

---

## 1. Data root folder

### 1.1 Location

| OS | Default root | Override |
|---|---|---|
| Windows | `%LOCALAPPDATA%\RedStringNews` (`Environment.SpecialFolder.LocalApplicationData` + `RedStringNews`) | env `REDSTRING_HOME` (used as-is when set) |
| macOS (proposed) | `~/Library/Application Support/RedStringNews` | env `REDSTRING_HOME` |
| Linux (proposed) | `$XDG_DATA_HOME/RedStringNews`, default `~/.local/share/RedStringNews` | env `REDSTRING_HOME` |

`REDSTRING_HOME` replaces the whole path. On Windows the check is `GetEnvironmentVariable(...)
?? default`, so an empty-but-set variable is used as an empty path. Treat an empty value the
same way (or flag it). The root is created (`CreateDirectory`, recursive) at startup and by
the crash logger.

### 1.2 Layout under the root

| Path | Written by | Contents |
|---|---|---|
| `desk.sqlite3` | Desk | The database (schema: `shared/schema/desk.sql`). WAL mode. |
| `desk.sqlite3-wal`, `desk.sqlite3-shm` | SQLite | WAL companions. |
| `media/` | Pictures and exhibits | Content-addressed files (see 1.3). |
| `snapshots/` | Snapshots | `{articleId}-{yyyyMMddHHmmss}{ext}` copies of cited web pages (UTC time; see section 13). |
| `models/` | Model downloads | `models/{owner}_{repo}/{revision-sha}/{file}.gguf`. During download: `{target}.{first 12 chars of lfs sha256}.part`. |
| `models-found.json` | Model finder (models.md 2.6.8) | Places read, folder stamps, files found, GGUF headers and drive sweeps, so the Library shows at once and only what changed is read again. Written to `models-found.json.tmp`, then moved over. Not backed up. |
| `runtime/audio-v0.9.7-{cpu\|vulkan\|metal}/` | audio.cpp speech runtime (models.md 1.11) | `audiocpp_server[.exe]` beside its libraries and `model_specs/`. Archives go to `runtime/downloads/{asset}` while downloading; `runtime/audio-v0.9.7-{kind}-{guid}` while unpacking. |
| `runtime/` | llama.cpp runtime | `runtime/{build}-{backend}[-{toolkit}]/llama-server.exe` (Windows build `b12716`; folder e.g. `b12716-vulkan`, `b12716-cuda-12.4`; toolkit `13.5` gets no suffix). `runtime/downloads/{zip}` holds archives while downloading. A staging folder `runtime/{folder}-{guid}` exists while unpacking. macOS/Linux use their own build names (models spec), under the same `runtime/` folder. |
| `records/` | Sanctions lookups | `sdn.csv`, `alt.csv` (OFAC exports cached; refreshed when older than 7 days). |
| `before-restore-yyyyMMdd-HHmmss/` | Backup.ApplyPending | What was in the root before a restore (local time in the name). |
| `restore.pending` | Backup.Stage | Text: the **full path** of the staged backup zip. |
| `encrypt.pending` / `decrypt.pending` | Protection.Request | Text: UTC ISO "O" timestamp of the request. At most one exists. |
| `crash.log` | App (unhandled exceptions) | Appended: `{DateTime.Now:s}\n{exception.ToString()}\n\n` (LF only). |

Outside the data root:

* **App folder (read-only):**
  * `native/vec0.dll`: sqlite-vec 0.1.9 for Windows x64. Equivalents: `vec0.dylib` on macOS,
    `vec0.so` on Linux.
  * `runtime/llama-server.exe`: an optional bundled runtime, preferred over the installed one.
* **Hugging Face cache (read-only scan for GGUF files):**
  * `$HF_HUB_CACHE`, else `$HF_HOME/hub`, else `~/.cache/huggingface/hub`.
* **Temp folder:**
  * `rsn-backup-{guid:N}.sqlite3`: database copy while making a backup; deleted afterwards.
  * `rsn-{guid:N}.wav`: audio conversion while transcribing; deleted afterwards.

### 1.3 Media file naming

| Producer | Name | Notes |
|---|---|---|
| Picture downloaded for a subject (`Research.Download`) | `media/{SHA256 of bytes, UPPERCASE hex}{ext}` | `ext` from magic bytes: `FF D8` → `.jpg`; `89 50 4E 47` → `.png`; `GIF` → `.gif`; `RIFF....WEBP` (bytes 8–11) → `.webp`; fewer than 12 bytes or anything else is refused: `That address did not return a picture.` Not rewritten if it exists. |
| Picture chosen from disk for a subject | same rule | Refused with `That file is not a picture.` |
| Exhibit attached to an article | `media/{SHA256 UPPERCASE hex}{original extension lower-cased}` | Copied first to `media/{guid}.part`, hashed, then moved. The `.part` file is always deleted. Picker types `.png .jpg .jpeg .wav .mp4 .mov`. |

The database stores the **absolute path** of these files (`figures.file`, `exhibits.file`,
`snapshots.file`). See the cross-OS note in section 18.

---

## 2. Startup order

From `DeskWindow` constructor (Windows), which every app must follow:

1. Resolve the root (1.1). `CreateDirectory(root)`.
2. `Backup.ApplyPending(root)`. Restores a staged backup **before anything opens the
   database**, and returns the `before-restore-*` folder path or `""`.
3. `Protection.ApplyPending(root)`. Applies a pending encrypt/decrypt and returns a sentence or `""`.
4. `new Desk(root)`. Opens the database and runs the schema (order in `desk.sql` header):
   section 1 batch, migrations, `UPDATE runs SET state='Interrupted' WHERE state='Working'`,
   `RecheckPictures()`, `OpenMemory()` (section 3 + load sqlite-vec + back-fill passages),
   `OpenHoldings()` (section 4), `UpgradePictureReaders(onMac)` (section 3; true only on macOS), then
   feed seeding if `feeds-seeded` is empty, otherwise the one-time US swap (section 5.2) if `feeds-us` is empty.
5. Read settings `sec-contact`, `context` (int, default 8192), `gpu-layers` (int or null),
   `projector:{model}`.
6. After the window shows:
   * If step 2 returned a folder, notify title `Backup restored`, text
     `What was here before is kept in {folder name} in the newsroom folder.`
   * If step 3 returned text, notify title `Encryption` with that text. Severity is Warning
     when the text contains `could not`, otherwise Success.

---

## 3. Settings

Table `settings(name TEXT PRIMARY KEY, value TEXT)`.

* `Setting(name, fallback="")`: `SELECT value FROM settings WHERE name=?`. Returns the first
  value or `fallback` when there is no row. A row holding SQL NULL is not produced by the app.
* `Set(name, value)`:
  `INSERT INTO settings VALUES(?,?) ON CONFLICT(name) DO UPDATE SET value=excluded.value`.

"Default" below means the behaviour when the row is missing or empty.

| Key | Allowed values | Default / when missing | Meaning, where used |
|---|---|---|---|
| `feeds-seeded` | `yes` | missing → seed the 4 default feeds on next open, then set `yes` (and `feeds-us`) | Desk constructor. |
| `feeds-us` | `yes` | missing in a seeded newsroom → run the one-time US swap (section 5.2), then set `yes` | Desk constructor. |
| `model` | absolute path of a chat GGUF, or `""` | none selected | The investigation model. Every use checks `File.Exists`. A missing file means "no model": `Choose a model on the Models page first.` Set by Use/Import. Cleared when that model is removed, deleted or forgotten. |
| `embedding` | absolute path of an embedding GGUF, or `""` | `""` → the default embedding model is downloaded and installed on first use, and this key is set to its path | Search by meaning (section 10). `Turn off` sets `""`, which means auto-install again on the next use. The Investigator only offers the `semantic` tool when `File.Exists(embedding)`. |
| `vector-model` | `v3|{file name}|{file size in bytes}` | missing → vector tables are rebuilt on next embed | Stamp of the model the vector tables were built for (section 10). |
| `imports` | newline-separated (`\n`) list of absolute GGUF paths | `""` | Models the user imported from disk. Deduped case-insensitively on add; removed by "Remove from list". |
| `projector-format` | `""` or `2` | `""` | Set to `2` once picture reader settings are in the one form above. While it is empty, opening the desk runs `UpgradePictureReaders`. Before 0.12.1 a Mac stored automatic as `""` and off as `off`, while Windows and Linux stored off as `""`; the model path in each setting's name says which system wrote it. Every `projector:{path}` value `""` whose path was `WrittenOnMac` becomes `auto`; then every `projector:*` value `off` becomes `""`. `WrittenOnMac(path, onMac)`: false for a path whose second character is `:` or that starts with `\\`; true for a path starting `/Users/` or `/Volumes/` or containing `/Library/`; otherwise, only on macOS, true for any path starting `/` but not `/home/`, `/mnt/` or `/media/`. |
| `tuned:{model path}` | `""`, `recommended`, or `own` | `""` | Whether the editor took the recommended settings for that model (ui.md 11.3.1) or chose their own; `own` replaces the set-up banner with the custom-settings line. |
| `projector:{model path}` | `auto`, `""` (off), or an absolute path to an `mmproj` GGUF | `auto` (explicit fallback) | Multimodal projector for that model. `auto` = the first file in the model's folder whose name contains `mmproj` (case-insensitive), in ordinal sort order, or none. The key includes the full model path. |
| `context` | `4096`, `8192`, `16384`, `32768`, `65536`, `131072` (UI choices; any int parses) | `8192` | llama-server `--ctx-size` for chat models. (The embedder always uses 2048.) |
| `gpu-layers` | `""` (Automatic), `999` (All layers), `32`, `16`, `0` (None) | `""` → null → no `--n-gpu-layers` flag | GPU offload. Ignored when the backend is CPU. |
| `llama-build` / `llama-previous` | a llama.cpp build tag (`b12977`) or `""` | `""` → the pinned build | The llama.cpp build in use and the one before it (`updates.md` 5). |
| `audio-build` / `audio-previous` | an audio.cpp tag (`v0.9.8`) or `""` | `""` → the pinned build | Same for audio.cpp. |
| `updates-check` | `off` or `""` | on | `off` stops the daily look for updates (`updates.md` 3.8). |
| `updates-checked` | ISO 8601 UTC | never | When the last look for updates finished. |
| `updates-skip-app` / `updates-skip-llama` / `updates-skip-audio` | a version | `""` | A version the user chose to skip. |
| `automatic` | `yes` / `no` | off (anything but `yes`) | "Refresh every 30 minutes": a 30-minute timer refreshes feeds while idle. Turning it off also turns `commission` off. |
| `commission` | `yes` / `no` | off | "Grade leads and commission up to one case a day". Turning it on also turns `automatic` on. |
| `commission-day` | local date `yyyy-MM-dd` | missing | The day the automatic investigation last ran (one per day). |
| `lead-{HEX}` | the model's JSON grading response | missing | `HEX` = UPPERCASE hex SHA-256 of UTF-8 `string.Join(",", ids)`, where ids are the lead's article ids in ascending order. A lead with a row is never graded again. |
| `research-steps` | `6`, `12`, `20`, `30` (UI) | `12` (`Investigator.DefaultSteps`) | Research steps per investigation. Clamped to 3–40 when used. The UI shows index 0 (`6 · quick`) when the stored value is not one of the four. |
| `brave-key` | string | `""` → DuckDuckGo | Brave Search API key. |
| `data-gov-key` | string | `""` → shared demo key | api.data.gov key. |
| `sec-contact` | string (name and email) | `""` | Added to the SEC User-Agent: `RedStringNews/1.0 {contact}`. Re-read into `Research.SecContact` at startup and on save. |
| `keep-cited` | `on` / `off` | on (anything but `off`) | Keep dated copies of every page a draft cites (section 13). |
| `auto-index` | `off` | on (anything but `off`) | Background embedding from the Memory page. **No UI writes this key.** It can only be set by hand. |
| `lock` | `on` / `off` | off (only `on` enables it) | Ask for Windows Hello at open and when restored from the tray. Set to `off` automatically when Hello is unavailable at unlock. |
| `last-backup` | UTC ISO "O" | missing → `No backup made yet.` | Set after a successful backup. |
| `tray-minimize` | `on` / `off` | on (anything but `off`) | Minimising hides to the tray. |
| `tray-close` | `on` / `off` | off (only `on`) | Closing hides to the tray. |
| `tray-hint` | `shown` | missing → show the tray hint once | |
| `trial:{model file name}` | `Found|Total|Invented|Facts|ExactQuotes|Seconds|When` | missing | Model trial result. `Seconds` is formatted `0.0` (invariant). `When` is the local date `yyyy-MM-dd`. The key uses only the file name, not the full path. Parsed back with `Split('|')`, requiring ≥7 parts and an int first part. |
| `looked:{tool}:{partyId}` | local date `yyyy-MM-dd` | missing | A register was looked up from the party page. `tool` ∈ `spending`, `donations`, `lobbying`, `companies`, `nonprofits`, `filings`, `sanctions`, `offshore`. |

The Checks runner also writes `embedding`.

Settings are part of the database, so they travel with a backup. Path-valued settings
(`model`, `embedding`, `imports`, `projector:*`) can point at files missing on the new machine.
Every reader must treat a missing file as "not set", as Windows does.

---

## 4. Records stored in the database

### 4.1 Column semantics

| Table | Notes |
|---|---|
| `articles` | A source. `url` is unique. Web sources hold a normalised http(s) URL (0.8). Imported files hold a `file:` URI (section 14). `date` is free text: ISO "O" for wire/manual/sample/imports, `YYYY-MM-DD`/`YYYY-MM` for papers, or whatever research found. |
| `feeds` | `enabled` 0/1, `status` text shown in UI (default `Ready`); `kind`, `name`, `meta`, `added`, `seen` added on open when missing (`sources.md` 1.1). Refresh writes `{DateTime.Now:t} · {n} new` (local short time) or the error message. |
| `cases` | `draft` JSON (4.2). `status` ∈ `Review`, `Published`, `Shelved`. `checks` = checklist bitmask. `model` = model file name or `Fictional sample`. `meta` JSON (4.3). |
| `runs` | Investigation log. `state` ∈ `Working`, `Interrupted`, `Graded`, plus whatever the investigator writes. `trace` = lines each ending in `char(10)`. `date` = UTC ISO "O". |
| `exhibits` | Media attached to a source: absolute `file`, model `description`, model file name. |
| `figures` | Subjects pinned to a case board, with picture `file` (absolute path or `""`), attribution and `confirmed` 0/1. `kind` ∈ `person`, `organization`, `place`, `thing`, `event`. |
| `passages` | Chunks of a source (section 8). `n` = 0-based piece number. `embedded` 0/1. |
| `actors` | Parties. `key` = `NameKey(name)`, unique (or `{alias}#{6 hex}` after a split). `wikidata` = `Q\d+` or `''`. `fine` = the finer kind, `kind` or `kind/sub-kind` from `shared/ontology/kinds.json` (`Ontology.Fine`), or `''`. |
| `aliases` | `alias` (a NameKey, an acronym key, or `~`+initials / `~`+key for acronym candidates) → actor. |
| `facts` | `relation` = a key of `shared/ontology/relations.json`. `object` = actor id or 0. `value` = text when there is no object party. `status` ∈ `found`, `record`, `accepted`, `rejected`. `origin` ∈ `model`, `record`, `editor`. `phrase` = the source's own wording of the relation (model facts), `modality` ∈ `stated`, `alleged`, `disputed`, `planned`, `reported`, `not`; `amount`, `role`, `place` as the source writes them; `ends` = when it ended (as `Day`). |
| `mentions` | Identifiers a source contains (`Identifiers.Read`): `kind` ∈ `company number`, `crypto wallet`, `email`, `iban`, `lei`, `phone`, `tax number`, `vessel imo`, `web domain`. |
| `mentions_read` | Sources whose identifiers have been read. |
| `misspellings` | Known misspellings a source contains (`Ontology.Misspelt`, `patterns.md` §7.2), one row per source and word. |
| `misspellings_read` | Sources whose misspellings have been read. |
| `facts_read` | Source already read for facts: `digest` = first 24 chars of UPPERCASE hex SHA-256 of UTF-8 `title + "\n" + body`, plus the model file name. |
| `case_sources` | Sources a case drew on. |
| `links` | Connection-finder findings per case. `facts` = JSON array of fact ids (`[1,2,3]`). `status` ∈ `new`, `accepted`, `dismissed`. `pattern` the pattern id; `strength`, `confidence` 0–1; `support` and `against` the lines for and against, joined by `\n` (against lines are `{breaker id}\t{text}`); `reason` a dismissal reason key or `''` (`breakers.md`). |
| `followups` | `status` ∈ `open`, `done`. |
| `packs` | Domain packs the newsroom imported (`packs.md` §6). `id` the pack's id; `name`, `version`, `author`, `about` from its `pack.json`; `sources` a JSON array of texts. The pack's files are in the memory folder under `packs/<id>/`. |
| `harvests` | Schemes read from the public record (`harvest.md` §5). `source` the source, unique; `template` the template as compact JSON, or `''` when the source gave none; `key` its shape key or `''`. |
| `learned_patterns` | Patterns learned from accepted links (`learn.md` §2). `name` the pattern's id (`learned.{slug}`), unique; `shape` its match and tests, unique; `pattern` its JSON; `link` the link it was learned from. |
| `ideas` | A case's brainstormed ideas (`learn.md` §4.3). `idea` the idea as compact JSON. |
| `hypotheses` | Per case and hypothesis key (`stories.md` §6): `watched` and `doubted` 0/1, `score` the score last told. Unique on `(case_id, key)`. |
| `named_patterns` | Patterns editors named (`generate.md` §3). `name` the pattern's name (`named.{slug}`), unique; `pattern` its JSON; `link` the link it was made from. |
| `source_info` | `confidential` 0/1, `origin` (absolute import path), `sha256` (lowercase hex of the imported file). |
| `collections`, `collection_items` | Item `kind` ∈ `source`, `passage`, `fact`, `party`, `link`. `ref` = id. |
| `watches` | Watched searches. `seen` = the highest `articles.id` when last looked at. |
| `snapshots` | Kept copies: `taken` UTC ISO "O", `sha256` lowercase hex, `file` absolute path, `archive` (always `''` today). |

### 4.2 `cases.draft` JSON (`Draft` record)

Property order: `Title`, `Summary`, `Claims`, `OpenQuestion`, `Subjects`.

```json
{"Title":"…","Summary":"…","Claims":[{"Text":"…","Source":12,"Quote":"…"}],"OpenQuestion":"…","Subjects":null}
```

`Subjects` is `null` or `[{"Name":"…","Kind":"…","Role":"…"}]`. `Source` = `articles.id`.

### 4.3 `cases.meta` JSON (`CaseMeta`)

Property order: `States`, `People`, `Layout`.

```json
{"States":["verified","unverified","disputed"],"People":[{"Name":"…","Role":"…","Legal":"pending"}],"Layout":{"<board key>":{"X":12.5,"Y":40}}}
```

* `States[i]` is the ruling for claim *i*. A missing index means `unverified`. Values used:
  `verified`, `unverified`, `disputed`.
* `People[].Legal` ∈ `pending`, `cleared`, `flagged`.
* `Layout` keys are board node identifiers (interface spec). `X` and `Y` are doubles.
* When reading: SQL NULL → `{}`. A JSON `null` → an empty meta.
* **FactCheck %** = `0` if no claims, else `100 * verifiedCount / claimsCount` (integer division).
* **LegalClear** = every `People[].Legal == "cleared"`. True when there are no people.

### 4.4 Review checklist (`cases.checks` bitmask)

Bit *i* is set when item *i* is done. `ChecklistDone` = `(1<<7)-1` = **127**. Items, verbatim
and in order:

0. `Quotations checked against the original sources`
1. `Claims, attribution and uncertainty reviewed`
2. `Legal review signed off`
3. `Identifying information redacted where required`
4. `Second source for every person named as a suspect`
5. `Right of reply attempted for all named parties`
6. `Speculation labeled as speculation, not fact`

---

## 5. Operations: `Desk.cs`

All SQL below is exact. `?` stands for the C# parameters `$p0`, `$p1`, … in order. "Rechunk"
means run the chunker (section 8) for that article.

### 5.1 Infrastructure

* `Batch(work)`: runs `work` in one transaction. Nested calls join the outer transaction.
  On an exception it rolls back and rethrows.
* `Insert(sql, …)` appends ` RETURNING id` and returns the id.

### 5.2 Feeds

| Operation | Behaviour |
|---|---|
| `AddFeed(url)` | `INSERT OR IGNORE INTO feeds(url) VALUES(?)` with `WebUrl(url.Trim()).AbsoluteUri` (fragment kept). |
| `FeedEnabled(id, on)` | `UPDATE feeds SET enabled=? WHERE id=?` (bool → 1/0). |
| `FeedStatus(id, s)` | `UPDATE feeds SET status=? WHERE id=?`. |
| `Feeds()` | `SELECT * FROM feeds ORDER BY id`. |
| `AddSource`, `WatchSeen`, `SourceName`, `IsYours`, `FollowsHost`, `RecentTitles(n)` | `sources.md` 1.3 (`RecentTitles`: `SELECT title,url FROM articles ORDER BY date DESC,id DESC LIMIT n`). |
| `RemoveFeed(id)` | `DELETE FROM feeds WHERE id=?`. |

Default feeds, inserted in this order when `feeds-seeded` is empty:

1. `https://feeds.npr.org/1001/rss.xml`
2. `https://www.pbs.org/newshour/feeds/rss/headlines`
3. `https://www.propublica.org/feeds/propublica/main`
4. `https://www.icij.org/feed/`

Fresh seeding also sets `feeds-us` = `yes`. In a newsroom where `feeds-seeded` is set and `feeds-us`
is empty (seeded when the defaults were UK world feeds), on open, once: for each pair below in order,
`DELETE FROM feeds WHERE url=?` with the old URL, and when a row was deleted, `AddFeed` the new one.
Then set `feeds-us` = `yes`. An old default the person had removed is not replaced; stored articles
are untouched.

| Old (UK) | New (US) |
|---|---|
| `https://feeds.bbci.co.uk/news/world/rss.xml` | `https://feeds.npr.org/1001/rss.xml` |
| `https://www.theguardian.com/world/rss` | `https://www.pbs.org/newshour/feeds/rss/headlines` |

### 5.3 Articles

| Operation | Behaviour |
|---|---|
| `AddArticle(title, url, body, date) → bool` | URL = `WebUrl(url)` with the fragment removed, `AbsoluteUri`. Runs `INSERT OR IGNORE INTO articles(title,url,body,date) VALUES(?,?,?,?)`. If a row was inserted, rechunk it (id looked up by url) and return true. The title and body are stored as given (no trimming). |
| `Keep(title, url, body, date) → Article` | URL as above. `INSERT INTO articles(title,url,body,date) VALUES(?,?,?,?) ON CONFLICT(url) DO UPDATE SET body=excluded.body WHERE length(excluded.body)>length(articles.body)`. The title is `title.Trim()`, or the URL itself when that is empty. Rechunk when the statement changed a row. A longer reading replaces a shorter one, and the title is never updated. Returns the stored row. |
| `KeepFile(title, path, body, date) → Article` | URL = `file:` URI of the full path (section 14). `INSERT … ON CONFLICT(url) DO UPDATE SET title=excluded.title,body=excluded.body,date=excluded.date WHERE excluded.body<>articles.body`. Rechunk when changed. |
| `Body(id, body)` | `UPDATE articles SET body=? WHERE id=?`, then rechunk with the stored title. |
| `Articles()` | `SELECT * FROM articles ORDER BY date DESC,id DESC` (text order on `date`). |
| `ArticleById(id)` | `SELECT * FROM articles WHERE id=?`. |

### 5.4 Cases

| Operation | Behaviour |
|---|---|
| `Cases()` | `SELECT id,draft,status,notes,checks,model,date,meta FROM cases ORDER BY id DESC`. |
| `SaveDraft(draft, model, evidence) → id` | Validates (5.4.1), then `INSERT INTO cases(draft,model) VALUES(?,?)` with the draft JSON. Returns the id. |
| `SaveMeta(id, meta)` | `UPDATE cases SET meta=? WHERE id=?`. |
| `Review(id, notes, checks)` | `UPDATE cases SET notes=?,checks=? WHERE id=? AND status='Review'`. |
| `Revise(original, title, summary, question, claims[])` | See 5.4.2. |
| `Transition(id, status)` | See 5.4.3. |
| `RemoveSample(model, urlLike)` | Removes everything the sample brought and everything done in it (`guide.md` 4). In order: `DELETE FROM learned_patterns` and `named_patterns` `WHERE link IN (SELECT id FROM links WHERE case_id IN (SELECT id FROM cases WHERE model=?))`; `DELETE FROM figures`, `links`, `followups`, `case_sources`, `hypotheses`, `ideas` `WHERE case_id IN (SELECT id FROM cases WHERE model=?)`; `parties` = the subjects, and the objects that are not 0, of the facts whose source is an article with `url LIKE ?`; `DELETE FROM facts` of those sources; each of `parties` that no fact names any more (as subject or object) is deleted with its aliases; `DELETE FROM passages`, `facts_read`, `mentions`, `mentions_read`, `misspellings`, `misspellings_read`, `source_info`, `snapshots`, `vectors` for those articles, and their `collection_items` of kind `source`; `DELETE FROM cases WHERE model=?`; `DELETE FROM exhibits` of those articles; `DELETE FROM articles WHERE url LIKE ?`. Not in a transaction. Rows of `passage_vectors` and `fact_vectors` are left; searches skip them because their passage or fact is gone. |

#### 5.4.1 `SaveDraft` validation

Rejected when any of these hold:

* the title or summary is null or whitespace;
* there are fewer than 1 or more than 12 claims.

Message: `The draft needs a headline, summary and one to twelve cited claims.`

For each claim, find the evidence article with `Id == claim.Source`. Rejected when:

* there is no such article;
* the claim text is blank;
* the quote is blank;
* `quote.Trim().Length < 12`;
* `(article.Title + " " + article.Body)` does not contain `quote.Trim()`
  (OrdinalIgnoreCase, **no other normalisation**).

Message: `A claim needs an exact supporting quotation from a retrieved source.`

The draft is stored exactly as given (the quote is not trimmed).

#### 5.4.2 `Revise`

Fails with `ArgumentException("Provide a headline, summary, and text for each claim.")` when:

* the title or summary is blank;
* the number of claim texts differs from the original;
* any claim text is blank.

Builds the revised draft from the original:

* `Title = title.Trim()`, `Summary = summary.Trim()`, `OpenQuestion = question.Trim()`;
* each `claims[i].Text = claims[i].Trim()`;
* sources, quotes and subjects unchanged.

Fails with `InvalidOperationException("This case changed. Reopen it before editing.")` unless
**both** hold:

* the stored draft, re-serialised, equals the original re-serialised;
* `UPDATE cases SET draft=?,checks=0,meta=json_set(meta,'$.States',json('[]')) WHERE id=? AND status='Review' AND draft=?`
  changes exactly 1 row. The last parameter is the raw stored `draft` text.

Effect: revising clears the checklist and all claim rulings.

#### 5.4.3 `Transition(id, status)`

| Status | Statement | Precondition |
|---|---|---|
| `Published` | `UPDATE cases SET status='Published' WHERE id=? AND status='Review' AND checks=127` | Must be LegalClear first, else `InvalidOperationException("Clear every named individual before publishing.")`. |
| `Shelved` | `UPDATE cases SET status='Shelved' WHERE id=? AND status='Review'` | |
| `Review` | `UPDATE cases SET status='Review',checks=0 WHERE id=? AND status IN ('Shelved','Published')` | |
| anything else | no statement (0 rows) | |

If the row count is not 1: `InvalidOperationException("Complete the review checklist before publishing, or reopen this file for review.")`.

### 5.5 Runs

| Operation | Behaviour |
|---|---|
| `Begin(topic, model) → id` | `INSERT INTO runs(topic,model,date) VALUES(?,?,?)` with the UTC ISO "O" date. |
| `Log(id, line)` | `UPDATE runs SET trace=trace \|\| ? \|\| char(10) WHERE id=?`. |
| `Finish(id, state)` | `UPDATE runs SET state=? WHERE id=?`. |
| `Runs()` | `SELECT id,topic,model,state,trace,date FROM runs ORDER BY id DESC LIMIT 100`. A NULL date reads as `""`. |

### 5.6 Exhibits

| Operation | Behaviour |
|---|---|
| `Exhibits()` | `SELECT * FROM exhibits ORDER BY id DESC`. |
| `Exhibit(source, file, description, model)` | `INSERT INTO exhibits(source,file,description,model) VALUES(?,?,?,?) ON CONFLICT(source,file) DO UPDATE SET description=excluded.description,model=excluded.model`. Attaching inserts `("", "")`. |

### 5.7 Figures (subjects on the board)

| Operation | Behaviour |
|---|---|
| `Figures(caseId)` | `SELECT id,case_id,name,kind,role,file,credit,license,page,origin,confirmed FROM figures WHERE case_id=? ORDER BY id`. `HasPicture` = file non-empty and exists on disk. |
| `AddFigure(caseId, name, kind, role)` | `name = name.Trim()`. Empty → `ArgumentException("Give the subject a name.")`. Kind is kept if it is in `person`, `organization`, `place`, `thing`, `event`, otherwise `thing`. Then `INSERT INTO figures(case_id,name,kind,role) VALUES(?,?,?,?) ON CONFLICT(case_id,name) DO UPDATE SET role=CASE WHEN excluded.role<>'' THEN excluded.role ELSE figures.role END` with `role.Trim()`. |
| `SetPicture(caseId, name, file, picture?, confirmed)` | `UPDATE figures SET file=?,credit=?,license=?,page=?,origin=?,confirmed=? WHERE case_id=? AND name=?`. `credit`, `license` and `page` come from the picture or `""`. `origin` = picture origin, else `Added by the editor` when `file` is non-empty, else `""`. |
| `ConfirmFigure` | `UPDATE figures SET confirmed=1 WHERE case_id=? AND name=?`. |
| `RemoveFigure` | `DELETE FROM figures WHERE case_id=? AND name=?`. |
| `RecheckPictures() → count` | See below. |

`RecheckPictures` runs at every open, before OpenMemory. It reads:

`SELECT f.case_id,f.name,f.kind,f.page,f.origin,f.license,c.draft,f.role FROM figures f JOIN cases c ON c.id=f.case_id WHERE f.confirmed=0 AND f.file<>''`

For each row:

1. Picture title = `UnescapeDataString(last '/'-segment of page)` with `_` → space.
2. Picture = `(Url "", Thumb "", Title, Credit "", License = license, Page = page, Origin = origin)`.
3. Context = `draft.Title + " " + draft.Summary + " " + join(" ", claim texts)`, then `+ " " + role`.
   If the draft is null, use `""` before the role.
4. The picture fits when `Research.Ranked([picture], kind, name, context)` yields it:
   * Origin starts with `Wikidata` or `Wikipedia` → fits.
   * Otherwise, kind `person` or `organization` → does not fit.
   * Otherwise it fits only when **all** hold:
     * the licence does not contain `rights reserved` (case-insensitive);
     * the kind is `thing` or `event`, or the origin does not start with `Openverse`;
     * `Terms(title) − Terms(Bare(name))` shares a term with
       `Terms(context) − Terms(Bare(name)) − generic`.
     * `generic` = `united states america american human country national government state city county public people person organization company male female`.
5. Rows that do not fit get `SetPicture(case, name, "", null, false)` (picture removed).

### 5.8 Legacy vectors table

* `Vector(id, model, digest)`: `SELECT data FROM vectors WHERE source=? AND model=? AND digest=?`.
* `PutVector(…)`: `INSERT OR REPLACE INTO vectors VALUES(?,?,?,?)`.

Nothing in the current app calls them. Keep them only for schema parity.

---

## 6. Operations: `Holdings.cs`

### 6.1 Confidentiality and provenance

| Operation | Behaviour |
|---|---|
| `Confidential()` | `SELECT article FROM source_info WHERE confidential=1` → set. |
| `IsConfidential(a)` | `SELECT 1 FROM source_info WHERE article=? AND confidential=1`. |
| `SetConfidential(a, on)` | `INSERT INTO source_info(article,confidential) VALUES(?,?) ON CONFLICT(article) DO UPDATE SET confidential=excluded.confidential`. |
| `SetOrigin(a, origin, sha256, confidential)` | `INSERT INTO source_info(article,confidential,origin,sha256) VALUES(?,?,?,?) ON CONFLICT(article) DO UPDATE SET confidential=excluded.confidential,origin=excluded.origin,sha256=excluded.sha256`. |
| `SourceWithFingerprint(sha)` | `SELECT article FROM source_info WHERE sha256=?`. First row or 0. |
| `OriginOf(a)` | `SELECT origin FROM source_info WHERE article=?`, or `""`. |
| `Shareable()` | `Articles()` minus confidential ones (same order). This is all that web research, the investigator and discovery may see. |
| `CasesBySource()` | For each case (`Cases()` order), for each id in `CaseSources(case)`: map source → list of case ids. |

### 6.2 `Forget(article)`

One transaction, in this order:

1. `DELETE FROM passages WHERE article=?`
2. `DELETE FROM facts WHERE source=?`
3. `DELETE FROM facts_read WHERE source=?`
4. `DELETE FROM mentions WHERE source=?`
5. `DELETE FROM mentions_read WHERE source=?`
6. `DELETE FROM misspellings WHERE source=?`
7. `DELETE FROM misspellings_read WHERE source=?`
8. `DELETE FROM case_sources WHERE source=?`
9. `DELETE FROM source_info WHERE article=?`
10. `DELETE FROM snapshots WHERE article=?`
11. `DELETE FROM exhibits WHERE source=?`
12. `DELETE FROM vectors WHERE source=?`
13. `DELETE FROM collection_items WHERE kind='source' AND ref=?`
14. `DELETE FROM articles WHERE id=?`

Notes:

* It does **not** delete `passage_vectors` or `fact_vectors` rows, nor snapshot or media
  files on disk.
* Cases that cite the source keep their quotes.
* With `secure_delete=ON` the freed pages are zeroed.

### 6.3 `Search(query, vector?, mode, narrow, limit = 60) → List<Hit>`

`Hit(Kind, Id, Source, Title, Text, Date, Score)`.

`Narrow(Kind = "", Year = 0, Case = 0, Trusted = false, Confidential = true)`.

Modes: `everything`, `sources`, `passages`, `facts`, `parties`. The Memory page calls it with
limit 400.

1. `query = query.Trim()`. `articles` = `Articles()` as an ordered map (date DESC, id DESC).
   `secret` = `Confidential()`. `byCase` = `CaseSources(narrow.Case)` when `Case > 0`.
2. `Allowed(source)` holds when all of these do:
   * the article exists;
   * `narrow.Confidential` is true, or the source is not secret;
   * `narrow.Kind` is empty, or `SourceKinds.Of(article) == narrow.Kind`;
   * `byCase` is null, or contains the source.
3. `InYear(date)` = `narrow.Year == 0 || SourceKinds.Year(date) == narrow.Year`.
4. **Parties** (modes `everything`, `parties`): for each `Parties(query, mode=="parties" ? limit : 4)`
   add a hit:
   * Kind `party`, Id = party id, Source 0, Title = name;
   * Text = `{Facts} fact{s} from {Sources} source{s}` (plural `s` unless the count is 1);
   * Date `""`, Score `1000 + Facts`.
5. **Sources / passages** (modes `everything`, `sources`, `passages`):
   * Empty query: the first `limit` articles (map order) that are Allowed and InYear become
     hits: Kind `source`, Id = Source = article id, Title, Text = `Lead(body)`, Date, Score 0.
   * Otherwise `found = Find(query, vector, 240)`, filtered to Allowed and InYear of the
     passage's article.
     * Mode `passages`: the first `limit` items → Kind `passage`, Id = passage id,
       Source = article, Title = article title, Text = passage text, Date = article date,
       Score = RRF score.
     * Otherwise group by article, keeping the order in which each article first appears.
       Take the first `limit` groups → Kind `source`, Id = Source = article id,
       Title = article title, Text = text of the group's **first** (best) passage, Date,
       Score = **sum** of the group's scores. Groups are not re-sorted by the sum.
6. **Facts** (mode `facts`, or `everything` with a non-empty query):
   * `FindFacts(query, vector, mode=="facts" ? limit*2 : 12)`.
   * Keep facts whose source is Allowed and, when `Year` is set, whose own fact date has that year.
   * When `narrow.Trusted`, keep only status `accepted` or `record`.
   * Take `mode=="facts" ? limit : 8` → Kind `fact`, Id = fact id, Source, Title =
     `fact.Sentence`, Text = quote, Date = fact date, Score 0.
7. Hits are returned in the order added: parties, then sources/passages, then facts. There is
   no final sort.

`Lead(body)` = `Regex.Replace(body, @"\s+", " ").Trim()`. If it is longer than 320, keep the
first 320 units and append `…`.

### 6.4 `FindFacts(query, vector?, limit)`

`FactColumns` = `SELECT f.id,f.subject,s.name,s.kind,f.relation,f.object,ifnull(o.name,''),ifnull(o.kind,''),f.value,f.date,f.source,f.quote,f.status,f.origin,f.modality,f.phrase,f.amount,f.role,f.place,f.ends FROM facts f JOIN actors s ON s.id=f.subject LEFT JOIN actors o ON o.id=f.object`
(the last six fill Fact's Modality, Phrase, Amount, Role, Place, Until)

* Empty query: `FactColumns + " WHERE f.status<>'rejected' ORDER BY f.id DESC LIMIT ?"`.
* Otherwise `terms = Index.Terms(query)`, first 6. If there are any, build one clause per term:

  `(lower(f.quote) LIKE $pi OR lower(s.name) LIKE $pi OR lower(ifnull(o.name,'')) LIKE $pi OR lower(f.value) LIKE $pi)`

  Join the clauses with ` AND `. The parameter is `%{term}%`. Run
  `FactColumns + " WHERE f.status<>'rejected' AND {clauses} ORDER BY f.date DESC LIMIT {limit}"`.
  The limit is inlined as a literal.
* If `vector != null`, sqlite-vec is loaded and fewer than `limit` facts were found:
  * `Nearest(facts: true, vector, limit)`, keeping distances **< 0.45**;
  * drop ids already found;
  * append `FactsByIds(those)` whose status ≠ `rejected`. `FactsByIds` has no ORDER BY, so
    the rows come back in SQLite's order for `id IN (…)` (ascending id), **not distance order**.
* Return the first `limit`.

Other fact queries:

| Operation | Behaviour |
|---|---|
| `AllFacts()` | `FactColumns WHERE f.status<>'rejected'`. |
| `FactsByIds(ids)` | Distinct ids. Empty → `[]`. Otherwise `FactColumns WHERE f.id IN (1,2,…)` (inlined). |
| `FactsAbout(actor)` | `FactColumns WHERE (f.subject=? OR f.object=?) AND f.status<>'rejected' ORDER BY f.date`. |
| `FactsFrom(sources)` | Distinct. `FactColumns WHERE f.source IN (…) AND f.status<>'rejected'`. |

Fact `Target` = ObjectName when Object > 0, else Value.

Fact `Sentence` = `$"{SubjectName} {Phrase(Relation)} {Target}".Trim()`, plus ` ({Date})` when
the date is non-empty, plus ` [did not happen]` when Modality is `not`, or ` [{Modality}]` when it
is anything else but `stated` or `""`. `Phrase` = the relation's phrase from
`shared/ontology/relations.json`, else the key with `_` → space.

### 6.5 Parties

`Parties(query, limit)`:

```
counts = SELECT a.id,a.name,a.kind,(SELECT count(*) FROM facts f WHERE (f.subject=a.id OR f.object=a.id) AND f.status<>'rejected') n,(SELECT count(DISTINCT source) FROM facts f WHERE (f.subject=a.id OR f.object=a.id) AND f.status<>'rejected') s FROM actors a
```

* `key = NameKey(query)`.
* If `key` is shorter than 2: `counts + " ORDER BY n DESC LIMIT ?"`.
* Otherwise: `counts + " WHERE a.id IN (SELECT actor FROM aliases WHERE alias LIKE ?) OR a.key LIKE ? ORDER BY n DESC LIMIT ?"`,
  with both patterns `%{key}%`.
* Then keep only rows with n > 0. Ties in `n` come back in SQLite's order.

Other party operations:

| Operation | Behaviour |
|---|---|
| `Party(id)` | The row from `Parties("", int.MaxValue)` (LIMIT 2147483647) with that id, else `ActorById` with 0/0 counts, else null. |
| `Aliases(actor)` | `SELECT alias FROM aliases WHERE actor=? AND alias NOT LIKE '~%' ORDER BY length(alias) DESC`. |
| `ActorById(id)` | `SELECT id,name,kind,wikidata FROM actors WHERE id=?`. |

`Split(actor, alias) → new id`:

1. The party must exist, else `That party is no longer on file.`
2. If `NameKey(party.Name) == alias`: `That is the party's own name. Split off one of its other names.`
3. New name = invariant `ToTitleCase(alias)`: first letter of each word upper, the rest lower.
4. In one transaction:
   * `INSERT INTO actors(name,kind,key) VALUES(?,?,?) ON CONFLICT(key) DO UPDATE SET name=excluded.name RETURNING id`,
     with key = `alias + "#" + first 6 chars of a new GUID in "N" format` (lowercase hex);
   * `UPDATE aliases SET actor=? WHERE alias=?` (moves that alias to the new party);
   * for each fact in `FactsAbout(actor)` where `Facts.Named(alias, quote, isPerson)` and
     **not** `Facts.Named(party.Name, quote, isPerson)` (isPerson = party kind is `person`):
     * if `f.Subject == actor`: `UPDATE OR IGNORE facts SET subject=?,embedded=0 WHERE id=?`;
     * otherwise: `UPDATE OR IGNORE facts SET object=?,embedded=0 WHERE id=?`.

`Merge(keep, other)`: no-op if they are equal. Otherwise one transaction:

1. `UPDATE actors SET fine=(SELECT fine FROM actors WHERE id=other) WHERE id=keep AND fine=''`
2. `UPDATE OR IGNORE facts SET subject=keep WHERE subject=other`
3. `UPDATE OR IGNORE facts SET object=keep WHERE object=other`
4. `DELETE FROM facts WHERE subject=other OR object=other` (removes duplicates the IGNOREs left)
5. `UPDATE aliases SET actor=keep WHERE actor=other`
6. `DELETE FROM actors WHERE id=other`

### 6.6 Editing facts

`EditFact(id, relation, other, otherKind, date)`:

* The fact must exist, else `That fact is no longer on file.`
* `party` = `otherKind` is one of the five kinds. If so, `obj = Resolve(other, otherKind, fact.Source)`;
  obj 0 → `Name the other party.`
* Then:

  `UPDATE OR REPLACE facts SET relation=?,object=?,value=?,date=?,status='accepted',origin=CASE WHEN origin='record' THEN 'record' ELSE 'editor' END,embedded=0 WHERE id=?`

  with value = `""` when there is a party, else `other.Trim()`, and date = `Facts.Day(date)`.
  `OR REPLACE` deletes any other fact that the edit makes a duplicate of.

`AddEditorFact(subject, subjectKind, relation, other, otherKind, date, source, quote) → id`.
This is the **word-for-word rule**.

1. `Plain(s)`:
   * replace `’`→`'`, `‘`→`'`, `“`→`"`, `”`→`"`;
   * then `Regex.Replace(…, @"\s+", " ")`;
   * then `.Trim()`;
   * then `.Trim('"')` (strip leading and trailing straight double quotes).
2. `wanted = Plain(quote ?? "")`, `whole = Plain(source.Title + " " + source.Body)`.
3. `at = wanted.Length >= 12 ? whole.IndexOf(wanted, OrdinalIgnoreCase) : -1`. If `at < 0`:
   `That quotation is not in the source. Copy the sentence exactly as it appears.`
4. `exact = whole.Substring(at, wanted.Length)`. The **normalised source text**, in the
   source's own capitalisation, is what gets stored.
5. Resolve the parties:
   * `s = Resolve(subject, subjectKind, source.Id)`;
   * `party` = `otherKind` is one of the five kinds;
   * `o = party ? Resolve(other, otherKind, source.Id) : 0`.

   Reject with `Name both parties.` when `s == 0`, or `party && o == 0`, or
   `!party && other.Trim() == ""`.
6. `id = AddFact(s, relation, o, party ? "" : other, Facts.Day(date), source.Id, exact, "editor")`.
   If `id > 0`, `JudgeFact(id, true)`, so the status becomes `accepted`. Returns the id
   (0 if a duplicate).

### 6.7 `Resurfaced(limit)`

1. `used = CasesBySource()`, `all = AllFacts()`.
2. For each case with status `Review` (in `Cases()` order):
   * `sources` = its CaseSources;
   * `parties` = the non-zero subject/object ids of facts whose source is in `sources`;
   * add up to 3 facts (highest id first) whose source is in no case and whose subject or
     object is in `parties`.
3. Return everything ordered by fact id descending, the first `limit`.

### 6.8 Collections

| Operation | Behaviour |
|---|---|
| `Collections()` | `SELECT c.id,c.name,(SELECT count(*) FROM collection_items i WHERE i.collection=c.id),c.created FROM collections c ORDER BY c.id`. |
| `AddCollection(name)` | `INSERT INTO collections(name) VALUES(?)` with the trimmed name, or `Untitled collection` if empty. |
| `RenameCollection(id, name)` | `UPDATE collections SET name=? WHERE id=?` (trimmed; may become empty). |
| `DeleteCollection(id)` | Transaction: delete its items, then the collection. |
| `Items(c)` | `SELECT id,collection,kind,ref,note,position FROM collection_items WHERE collection=? ORDER BY position,id`. |
| `AddToCollection(c, things) → added` | Transaction. `next = SELECT ifnull(max(position),0)+1 FROM collection_items WHERE collection=?`. For each thing in order: `INSERT OR IGNORE INTO collection_items(collection,kind,ref,position) VALUES(?,?,?,next++)`. `next` increments even when a row is ignored. Returns the inserted count. |
| `NoteItem(item, note)` | `UPDATE collection_items SET note=? WHERE id=?` (trimmed). |
| `RemoveItem(item)` | `DELETE FROM collection_items WHERE id=?`. |
| `MoveItem(item, by)` | Load the item's collection list (Items order). `to = clamp(at+by, 0, count-1)`. No-op if the item is not found or `to == at`. Otherwise move it in the list and, in one transaction, rewrite every item's `position = index` (0-based). |

### 6.9 Watched searches

| Operation | Behaviour |
|---|---|
| `Watches()` | `SELECT id,query,seen,created FROM watches ORDER BY id`. |
| `AddWatch(q)` | `INSERT OR IGNORE INTO watches(query,seen) VALUES(?,(SELECT ifnull(max(id),0) FROM articles))` (query trimmed). |
| `DropWatch(id)` | `DELETE FROM watches WHERE id=?`. |
| `SeenWatch(id)` | `UPDATE watches SET seen=(SELECT ifnull(max(id),0) FROM articles) WHERE id=?`. |
| `Fresh(w) → int` | See below. |

`Fresh(w)`: `terms = Index.Terms(w.Query)`, first 8. None → 0. Otherwise
`match = join(" AND ", "\"" + t.Replace("\"","") + "\"")` and run:

`SELECT count(DISTINCT p.article) FROM passage_text t JOIN passages p ON p.id=t.rowid WHERE passage_text MATCH ? AND p.article>?`

with `w.Seen`.

### 6.10 Snapshots (database part)

* `AddSnapshot(article, taken, sha256, file, archive)`: `INSERT INTO snapshots(article,taken,sha256,file,archive) VALUES(?,?,?,?,?)`.
* `Snapshots(article)`: `SELECT id,article,taken,sha256,file,archive FROM snapshots WHERE article=? ORDER BY taken DESC`.

### 6.11 `CopyDatabase(path)`

Deletes `path` if it exists, then `VACUUM INTO ?`. This gives a consistent copy while the app
runs.

---

## 7. Operations: `Memory.cs`

### 7.1 Passage operations

| Operation | Behaviour |
|---|---|
| `Holdings()` | `SELECT (SELECT count(*) FROM articles),(SELECT count(*) FROM passages),(SELECT count(*) FROM passages WHERE embedded=1),(SELECT count(*) FROM facts WHERE status<>'rejected'),(SELECT count(*) FROM actors)` → (Sources, Passages, Embedded, Facts, Actors). |
| `PassagesOf(ids)` | Distinct ids. Empty → `[]`. Otherwise `SELECT id,article,n,text FROM passages WHERE id IN (…)`. |
| `PassagesOfArticle(a)` | `… WHERE article=? ORDER BY n`. |
| `Chunk(article, title, body)` | One transaction. If `passage_vectors` exists, delete each old passage's vector row (`DELETE FROM passage_vectors WHERE rowid=?`). Then `DELETE FROM passages WHERE article=?` (the trigger updates FTS). Then for each piece *i*: `INSERT INTO passages(article,n,text) VALUES(?,i,?)`. Then `Mention(article, title, body)` and `Misspell(article, title, body)`. |
| `Mention(article, title, body)` | `DELETE FROM mentions WHERE source=?`; for each of `Identifiers.Read(title + "\n" + body)` (research.md 6.6): `INSERT OR IGNORE INTO mentions(source,kind,value) VALUES(?,?,?)`; then `INSERT OR IGNORE INTO mentions_read(source) VALUES(?)`. |
| `Misspell(article, title, body)` | `DELETE FROM misspellings WHERE source=?`; for each of `Ontology.Misspelt(title + "\n" + body)`: `INSERT OR IGNORE INTO misspellings(source,word) VALUES(?,?)`; then `INSERT OR IGNORE INTO misspellings_read(source) VALUES(?)`. At open, every article not in `misspellings_read` is read this way, in one transaction. |
| `Misspelt()` | `SELECT source,word FROM misspellings ORDER BY source,word`, as source → words. |
| `SourcesMisspelling(word)` | `SELECT source FROM misspellings WHERE word=? ORDER BY source`. |
| `Portraits()` | `SELECT name,file,page FROM figures WHERE file<>'' ORDER BY id`; for each whose file exists and whose name is a known party (`Known`): (party id, lower-case hex SHA-256 of the file, page). |
| `Mentions(source)` | `SELECT kind,value FROM mentions WHERE source=? ORDER BY kind,value`. |
| `SourcesMentioning(kind, value)` | `SELECT source FROM mentions WHERE kind=? AND value=? ORDER BY source`. |

### 7.2 Actors: `Resolve(name, kind, source = 0) → id`

1. `key = NameKey(name)`. If `key` is shorter than 2, return 0.
   If kind = `person`, `source > 0` and `Ontology.Unnamed(name)` (an unnamed person, research.md 6.3): `scoped = "~unnamed {source} {key}"`; `id = alias(scoped)`; if 0, insert as in step 7 with `Bare(name).Trim()`, `person` and `scoped`; `AddAlias(scoped, id)`; return `id`. An unnamed person is someone only within one source.
2. `id = alias(key)`: `SELECT actor FROM aliases WHERE alias=?`, 0 if none.
3. `acronym` = first match of `\(([\p{Lu}][\p{L}&.]{1,9})\)` in `name`.
   `shortKey = NameKey(group 1)` or `""`. If `id == 0` and `shortKey` is longer than 1,
   `id = alias(shortKey)`.
4. `words = key.Split(' ')`. If `id == 0`, kind ≠ `person` and there are ≥ 2 words:
   `initials = Initials(key)`. If `initials` has ≥ 2 characters, `alias(initials)` is
   non-zero, and that actor's name is all upper case (`ToUpperInvariant() == name`):
   * use that id;
   * `UPDATE actors SET name=? WHERE id=?` with `Bare(name).Trim()` (the long form replaces the acronym).
5. If `id == 0`, kind ≠ `person` and `name.Trim()` matches `^[\p{Lu}&.]{2,8}$`:
   `id = alias("~" + key)`. An acronym meets a long name filed earlier.
6. If `id == 0`, kind = `person`, there is 1 word and `source > 0`:
   * candidates = `SELECT DISTINCT a.id,a.key FROM actors a JOIN facts f ON (f.subject=a.id OR f.object=a.id) WHERE f.source=? AND a.kind='person'`,
     keeping keys that end with `" " + key`;
   * if exactly one remains, use it.
7. If `id == 0`:
   `INSERT INTO actors(name,kind,key) VALUES(?,?,?) ON CONFLICT(key) DO UPDATE SET key=excluded.key RETURNING id`,
   with `Bare(name).Trim()`, the kind if it is one of the five (else `thing`), and `key`.
8. `AddAlias(key, id)`, `AddAlias(shortKey, id)`. If kind ≠ `person`, ≥ 2 words and
   `Initials(key)` has ≥ 2 characters: `AddAlias("~" + Initials(key), id)`.
   `AddAlias` = `INSERT OR IGNORE INTO aliases(alias,actor) VALUES(?,?)`, only when the alias
   is longer than 1.

### 7.3 Actors: lookups and identity

`Known(name) → Actor?` (lookup without creating):

1. `alias(NameKey(name))`.
2. Else, if there is an acronym in parentheses (same regex as `Resolve`), `alias(NameKey(acronym))`.
3. Else, if the first comma is at index > 1, `alias(NameKey(name[..comma]))`.

`Identify(actor, wikidata)`: ignored when `actor == 0` or `wikidata` does not match `^Q\d+$`.
Otherwise one transaction:

* for every other actor with the same `wikidata`, merge it into this one with the same 6
  statements as `Merge`;
* then `UPDATE actors SET wikidata=? WHERE id=?`.

### 7.4 Facts

| Operation | Behaviour |
|---|---|
| `AddFact(subject, relation, obj, value, date, source, quote, origin, detail = none) → id` | Returns 0 if `subject == 0` or `subject == obj`. `detail` (Phrase, Modality, Amount, Role, Place, Until) defaults to (`""`, `stated`, `""`, `""`, `""`, `""`). Otherwise `INSERT OR IGNORE INTO facts(subject,relation,object,value,date,source,quote,status,origin,phrase,modality,amount,role,place,ends) VALUES(…)`, with value = `""` when obj > 0 else `value.Trim()`, status = `record` when origin is `record`, else `found`, then the detail in that order. Returns `last_insert_rowid()` when inserted, else 0 (duplicate of `UNIQUE(subject,relation,object,value,source)`). |
| `SetFine(actor, fine)` | Nothing when actor is 0 or fine is `""`. Else `UPDATE actors SET fine=? WHERE id=? AND fine=''` (a finer kind, once set, stays). |
| `Fine(actor)` | `SELECT fine FROM actors WHERE id=?`, or `""`. |
| `JudgeFact(id, accepted)` | `UPDATE facts SET status=? WHERE id=?` (`accepted` / `rejected`). |
| `FactsRead(source, digest)` | `SELECT 1 FROM facts_read WHERE source=? AND digest=?`. |
| `MarkFactsRead(source, digest, model)` | `INSERT … ON CONFLICT(source) DO UPDATE SET digest=excluded.digest,model=excluded.model`. |
| `UnreadForFacts(limit)` | `SELECT * FROM articles WHERE id NOT IN (SELECT source FROM facts_read) AND length(body)>200 ORDER BY date DESC LIMIT ?`. |

### 7.5 Cases and sources

| Operation | Behaviour |
|---|---|
| `AddCaseSources(case, ids)` | Transaction. For each distinct id: `INSERT OR IGNORE INTO case_sources(case_id,source) VALUES(?,?)`. |
| `CaseSources(case)` | `SELECT source FROM case_sources WHERE case_id=?` (SQL order), then the claim sources of the case's draft. Distinct, keeping first occurrence. |

### 7.6 Links

| Operation | Behaviour |
|---|---|
| `LinkById(id)` | `SELECT id,case_id,kind,signature,title,detail,facts,score,status,created,pattern,strength,confidence,support,against,reason FROM links WHERE id=?`. |
| `Links(case)` | Same columns `WHERE case_id=? AND status<>'dismissed' ORDER BY status='accepted' DESC, score DESC`. |
| `SaveLinks(case, found) → new links` | See below. |
| `JudgeLink(id, status, reason = "")` | `UPDATE links SET status=?,reason=? WHERE id=?`. The status is `accepted` or `dismissed`, anything else becomes `new`. The reason is kept only with `dismissed` and only when it is a key of `shared/breakers/editors.json` `reasons`; otherwise `''`. |
| `Rulings()` | `SELECT pattern,status,reason,facts,against FROM links WHERE status IN ('accepted','dismissed') ORDER BY id`; `against` becomes the breaker ids (the part of each line before the tab). |
| `NamePattern(link, name) → id` | `generate.md` §3: the link's facts (`FactsByIds`, in the link's order, the case's own sources first) through `Patterns.Generalise`; `""` when there is no link or pattern, or when `SELECT id FROM named_patterns WHERE name=?` finds the name; else `INSERT INTO named_patterns(name,pattern,link) VALUES(?,?,?)` with the pattern's JSON, and its id is returned. |
| `NamedPatterns()` | `SELECT pattern FROM named_patterns ORDER BY id`, each parsed as a JSON object. |
| `ImportPack(folder) → pack`, `ImportedPacks()`, `AllPacks()`, `RemovePack(id)` | `packs.md` §6. |
| `ExportPack(folder, id, name, author, about) → pack` | `packs.md` §7. |
| `AddHarvest(source, template)`, `Harvested(source)`, `Harvests()`, `HarvestLibrary()`, `ExportHarvest(folder, id, name, author, about) → pack` | `harvest.md` §5 and §8. |
| `Learn(link) → id`, `LearnedPatterns()`, `RuledLinks(case)` | `learn.md` §2; `JudgeLink` learns from an accepted link and forgets one no longer accepted. |
| `PredictTies(case) → count` | `learn.md` §3: predicted ties added as follow-ups with no link. |
| `AddIdeas(case, ideas) → count`, `Ideas(case)`, `BrainstormCase(case, models) → count` | `learn.md` §4.3. |
| `Hypotheses(case)`, `AddSettle(case, key) → count`, `AddDoubts(case, key, doubts) → count`, `Doubted(case, key)`, `Doubt(case, models) → count`, `WatchHypothesis(case, key)`, `UnwatchHypothesis(case, key)`, `Rewatch(case) → changes` | `stories.md`. |
| `AllLinks(case)`, `WhyNotConnected(case, a, b) → paths` | `board.md` §2 and §3: every link of a case, dismissed ones too; why two parties are not connected. |
| `AskLenses(case) → count` | `packs.md` §5.3: the lenses' questions about the case's parties, added as follow-ups with no link. |

`SaveLinks(case, found)`:

1. `before` = all signatures for the case.
2. In one transaction:
   * delete `status='new'` links whose signature is not in `found`
     (`SELECT id,signature FROM links WHERE case_id=? AND status='new'`, then `DELETE FROM links WHERE id=?`);
   * upsert each found link:
     `INSERT INTO links(case_id,kind,signature,title,detail,facts,score,pattern,strength,confidence,support,against) VALUES(…) ON CONFLICT(case_id,signature) DO UPDATE SET title=excluded.title,detail=excluded.detail,facts=excluded.facts,score=excluded.score,pattern=excluded.pattern,strength=excluded.strength,confidence=excluded.confidence,support=excluded.support,against=excluded.against`.
     `facts` is a JSON array; the status is kept.
3. Return `Links(case)` whose signature was not in `before`.

### 7.7 Follow-ups

`FollowUps(case)`: `SELECT id,case_id,link,question,tool,argument,status,result FROM followups WHERE case_id=? ORDER BY status='open' DESC, id`.

`FollowUpArgument(tool, argument)`:

1. `text = Regex.Replace(argument ?? "", @"\s+", " ").Trim().Trim('"','“','”')`.
2. If `tool` is a named-register tool (`spending`, `donations`, `lobbying`, `companies`,
   `filings`, `offshore`, `sanctions`, `nonprofits`, `ties`, `profile`, `wiki`, `known`,
   `domain`, `place`, `images`):
   * split on `, | ; /` (remove empty, trim each);
   * take the first part that is not `^\d{4}$`, else `""`;
   * remove `\s*\(?\b(1[89]|20)\d{2}\b\)?`, then trim.
3. If `tool` is `open`, `fetch` or `archive`: return `text`.
4. Otherwise: replace `|` and `,` with spaces, split on spaces (remove empty), join the first
   10 with single spaces.

Checks pin it:

* `("lobbying","Purdue Frederick Company, 1952")` → `Purdue Frederick Company`
* `("spending","Purdue Pharma | Sackler family")` → `Purdue Pharma`
* `("filings","Purdue Pharma (1996)")` → `Purdue Pharma`
* `("web","a, b | c d e f g h i j k l")` → `a b c d e f g h i j`

`AddFollowUp(case, link, question, tool, argument)`:

* `argument = FollowUpArgument(...)`. If it is shorter than 2, return.
* Skip if `SELECT 1 FROM followups WHERE case_id=? AND tool=? AND lower(argument)=lower(?)`
  finds a row.
* Otherwise `INSERT OR IGNORE INTO followups(case_id,link,question,tool,argument) VALUES(…)`
  with `question.Trim()`.

`FinishFollowUp(id, result)`: `UPDATE followups SET status='done',result=? WHERE id=?`.

`DropFollowUp(id)`: delete.

---

## 8. Text rules

### 8.1 `Index.Terms(s)` (search words)

1. Lowercase with `ToLowerInvariant`.
2. Find all matches of `[\p{L}\p{N}][\p{L}\p{N}-]{2,}`. A term is at least 3 units, starts
   with a letter or digit, and may contain hyphens.
3. Drop stop words.
4. Deduplicate, **keeping first-occurrence order**. .NET `HashSet` enumerates in insertion
   order here, and `.Take(n)` relies on it.

Stop words, verbatim:

```
about after again against all also amid and any are around article back been before being but can could did does down each first for former friday from had has have her his how into its just latest like made make many may monday more most much new news not now off one only other our out over people report reports said says she should since some still such sunday than that the their them then there these they this those through thursday today too tuesday under update very was way wednesday were what when where which while who why will with world would year years yet you your saturday
```

### 8.2 `Research.Bare(name)`

`Regex.Replace(name, @"\s*\([^)]*\)", "").Trim()` removes parenthesised parts.

### 8.3 `NameKey(name)` (party matching key)

1. `s = Bare(name).ToLowerInvariant()`
2. `s = Regex.Replace(s, @"['’]s\b", "")` (drop possessives)
3. `s = Regex.Replace(s, @"[^\p{L}\p{N}&]+", " ").Trim()`
4. Repeat until nothing changes: `s = titleRegex.Replace(s, "").Trim()`. The title regex
   (case-insensitive) is:

   ```
   ^(the|mr|mrs|ms|miss|dr|prof|professor|sir|dame|gov|governor|former|sen|senator|rep|representative|congressman|congresswoman|president|vice president|mayor|judge|justice|ceo|chairman|chairwoman|chair|director|secretary|minister|commissioner|attorney general|lt|col|gen|general|sgt|capt|captain|rev|reverend)\s+
   ```

5. `s = Regex.Replace(s, @"\s+(inc|llc|ltd|corp|corporation|co|plc|sa|ag|gmbh|lp|llp|company)$", "").Trim()`

`Initials(key)`: split on spaces, drop the minor words `of the and for on in at to &`, and
concatenate the first character of each remaining word. `environmental protection agency` → `epa`.

### 8.4 `Facts.Named(name, text, person = true)` (is a party named in a text?)

1. `name = name.Trim()`. If it is shorter than 2: false.
2. True if `text` contains `Bare(name)` (OrdinalIgnoreCase).
3. True if `name` has `\(([^)]+)\)` and `text` contains group 1 (**case-sensitive**, ordinal).
4. True if `key = NameKey(name)` is longer than 1 and `text` contains `key` (OrdinalIgnoreCase).
5. True if `Initials(key)` has ≥ 3 characters and `text` matches `\b{INITIALS UPPER}\b`
   (case-sensitive).
6. If not `person`: false.
7. True if `key` has > 1 word, the last word has > 3 characters, and `text` matches
   `\b{lastword}\b` case-insensitively.

### 8.5 `Facts.Day(date)` (fact dates)

Match `^(\d{4})(?:-(\d{2}))?(?:-(\d{2}))?` on `date ?? ""`. Return `""` when there is no match
or the year is outside 1700–2100 (inclusive). Otherwise return the matched text with trailing
`-` trimmed. Results: `YYYY`, `YYYY-MM` or `YYYY-MM-DD`.

### 8.6 `Facts.Snap(quote, hint, source)` (model quotations)

Fact extraction itself is in the models spec. `Snap` is listed here because it decides stored
quotes.

1. `quote = quote.Trim().Trim('"','“','”')`.
2. `whole = Title + " " + Body`. If the quote has ≥ 12 units and `whole` contains it
   (OrdinalIgnoreCase), return `whole.Substring(at, quote.Length)`, the source's own casing.
3. Otherwise `wanted = Terms(quote != "" ? quote : hint)`. If that is empty, return null.
4. Sentences of the body: split on `\n`, then on `(?<=[.!?”"])\s+(?=[\p{Lu}“"])`, trim each,
   keep those longer than 20. Append the title.
5. For each candidate, score = (number of the sentence's `Terms` that are in `wanted`) / `wanted.Count`.
   Take the max; on ties `MaxBy` keeps the first.
6. If the best score is < 0.6 or the sentence is shorter than 12, return null. Otherwise return
   the sentence, cut to 400 units when longer.

### 8.7 `Wire.Plain(html)`

Apply in order:

1. `Regex.Replace(html, "<[^>]+>", " ")`
2. `WebUtility.HtmlDecode`
3. `\s+` → `" "`
4. `Trim()`

---

## 9. Passage chunking (`Desk.Pieces(title, body)`)

There is no overlap between pieces. The target size is 800 units, with a 500-unit paragraph
flush threshold.

```
pieces = []
if title.Trim() != "": pieces.add(title.Trim())          # piece n=0 is the title
current = ""
flush(): if current != "": pieces.add(current); current = ""
for paragraph in body.Split('\n'), each .Trim(), skipping empty:
    sentences = Regex.Split(paragraph, (?<=[.!?])\s+(?=[\p{Lu}“"(]) )
    for whole in sentences:
        for start = 0; start < whole.Length; start += 800:
            slice = whole.Substring(start, min(800, whole.Length - start))
            if current != "" and current.Length + slice.Length > 800: flush()
            if current != "": current += " "
            current += slice
    if current.Length > 500: flush()
flush()
return pieces
```

Notes:

* The boundary regex is the C# `@"(?<=[.!?])\s+(?=[\p{Lu}“""(])"`. The class is `\p{Lu}`, `“`,
  `"` or `(`. The whitespace matched by the split is dropped, and sentences are re-joined
  with a single space.
* A joined piece can reach 801 units: an 800-unit check, then a space is added.
* `\r` is removed by the per-paragraph `Trim()`.
* Pieces are stored as `passages(article, n = index, text)`.

---

## 10. Search by meaning: embedding and ranking

### 10.1 Embedding model

* Default repo: **`ggml-org/bge-small-en-v1.5-Q8_0-GGUF`** (BGE small English v1.5, Q8_0
  GGUF, about 36 MB).
* Chosen when the setting `embedding` is not an existing file. The app:
  1. reports `Installing the search model (about 36 MB, once)`;
  2. lists the repo's files (`https://huggingface.co/api/models/{repo}?blobs=true`): `.gguf`
     files with an LFS sha256, excluding `mmproj` projectors and `imatrix`/`mtp` helpers,
     grouped by shard, sorted by total bytes ascending;
  3. installs the **first (smallest)** weight into
     `models/ggml-org_bge-small-en-v1.5-Q8_0-GGUF/{revision sha}/{file}`. The download is
     verified against the LFS sha256 and size. Progress text:
     `Installing the search model: {pct}%`, or `Installing the search model` when the total
     is unknown;
  4. sets `embedding` to the installed path.
* Runtime: a separate llama.cpp `llama-server` process (same runtime as chat), started with:
  * `-m {path} --host 127.0.0.1 --port {free port} --ctx-size 2048 --parallel 1 --alias newsroom --api-key {random 64 hex}`;
  * GPU flags as for chat;
  * `--embedding`;
  * `--pooling mean` **only when** the GGUF header has no pooling type.
* Request: `POST {endpoint}/v1/embeddings` with
  `{"model":"newsroom","input":[...]}`. Results are ordered by `index`. Each embedding is
  read as float32.
* **Dimensions:** probed by embedding the text `probe`. BGE small gives 384. The vector tables
  are `float[D]` with `distance_metric=cosine` (desk.sql section 6).
* **Stamp:** `"v3|" + fileName(path) + "|" + fileSizeBytes`. When it differs from the cached
  stamp, `PrepareVectors(stamp, D)` runs. It does nothing if the setting `vector-model` equals
  the stamp and both vector tables exist. Otherwise it drops and recreates both tables, resets
  `embedded=0` everywhere, and stores the stamp.
* `PrepareVectors` without sqlite-vec throws
  `The vector search component (vec0.dll) is missing from the app folder.` (verbatim; macOS and
  Linux should keep the sentence but may name their own library, flagged).
* Storage: the vector bytes are float32 little-endian (`MemoryMarshal.AsBytes`), bound as a
  BLOB, with rowid = passage id or fact id.

### 10.2 Text preparation

* **Documents (indexing)** are passages and facts with `embedded=0`:
  * passages: `SELECT id,text FROM passages WHERE embedded=0 ORDER BY id DESC LIMIT ?`;
  * facts:

    ```
    SELECT f.id, s.name || ' ' || f.relation || ' ' || CASE WHEN f.object>0 THEN o.name ELSE f.value END || '. ' || f.quote FROM facts f JOIN actors s ON s.id=f.subject LEFT JOIN actors o ON o.id=f.object WHERE f.embedded=0 LIMIT ?
    ```

    (The relation is the raw key, e.g. `works_for`. There is no ORDER BY.)
  * Each text is cut to its first **1600** units before embedding. No prefix is added.
* **Queries:** if the embedding file name contains `bge` (case-insensitive), the query becomes
  `Represent this sentence for searching relevant passages: ` + query (verbatim, with a
  trailing space before the query). Other models use the query as-is.
* `Documents(texts)` embeds raw texts with no prefix, used to compare texts with each other.

### 10.3 `CatchUp(progress, ct, limit = ∞) → count`

* Returns 0 when sqlite-vec is not loaded. Calls are serialised by a single gate.
* `total` = passages − embedded passages, read once at the start.
* Passages first, then facts. While `done < limit`:
  * fetch 32 unembedded rows;
  * stop that kind when there are none;
  * embed them;
  * `PutVectors` in one transaction, per row: `DELETE` the vector row, `INSERT`,
    `UPDATE … SET embedded=1`;
  * `done += rows`.
* After each passage batch it reports `Indexing for search: {min(done,total)} of {total} passages`.
  Fact batches report nothing.
* Callers:
  * `Semantic.Search` catches up with limit 4000;
  * the Memory page catches up quietly with limit 600, 1.5 s after drawing, when
    `embedded < passages`, no job is running and `auto-index` ≠ `off`.

`Query(text) → float[]?` returns null when sqlite-vec is missing. The Memory page caps the
query embedding at 10 s and only asks when `Embedded > 0`.

### 10.4 Passage retrieval: `Find(query, vector?, limit = 20)`

Word search (FTS5 BM25) and vector search, merged by **reciprocal rank fusion with k = 30**:

```
score = {}                                   # passage id -> score, insertion-ordered
terms = Index.Terms(query), first 16
if terms:
    match = join(" OR ", '"' + t.Replace('"', '') + '"' for t in terms)
    words = SELECT rowid FROM passage_text WHERE passage_text MATCH ? ORDER BY bm25(passage_text) LIMIT 80
    for i, id in enumerate(words):           # i from 0
        score[id] += 1.0 / (30 + i)
if vector is not None:
    near = Nearest(passages, vector, k = 80)  # ordered by cosine distance ascending
    for i, (id, distance) in enumerate(near): # i counts ALL rows, including skipped ones
        if distance < 0.6:
            score[id] += 1.0 / (30 + i)
top = score sorted by value descending (STABLE: ties keep insertion order), first `limit`
return [(passage, value) for each top id that still exists in passages]
```

* `Nearest(facts, vector, k)` returns `[]` if sqlite-vec is missing or the table does not
  exist. Otherwise:
  `SELECT rowid,distance FROM {passage_vectors|fact_vectors} WHERE embedding MATCH ? AND k=? ORDER BY distance`.
* `VectorOf(facts, id)` reads the stored embedding back as float32[], or null.
* Exact formula: for passage *p*,
  `S(p) = [p ∈ W] · 1/(30 + rank_W(p)) + [p ∈ V ∧ d(p) < 0.6] · 1/(30 + rank_V(p))`,
  where W is the BM25 top 80 (rank 0-based), V is the vec0 top 80 by cosine distance (rank
  0-based over all 80), and d is the cosine distance.

### 10.5 `Semantic.Search(desk, query, progress, ct, confidential = false) → Article[]`

Used by the investigator and Checks.

1. `secret` = `{}` if confidential, else `Confidential()`.
2. Try `CatchUp(limit 4000)` and then `Query(query)`. On `HttpRequestException`, `IOException`
   or `InvalidOperationException` (when not cancelled), report
   `Search by meaning is unavailable, so this search uses words only: {message}` and use no vector.
3. `Find(query, vector, 40)`, drop secret articles, group by article (first-appearance order),
   map to `ArticleById` (drop missing), take **10**.

### 10.6 Fact retrieval by meaning

See `FindFacts` (6.4): threshold cosine distance < **0.45**, k = limit.

---

## 11. Source kinds (`SourceKinds`)

Keys and labels, in order:

| Key | Label |
|---|---|
| `wire` | `News and wire` |
| `web` | `Web pages` |
| `reference` | `Reference` |
| `record` | `Public records` |
| `document` | `Documents` |
| `paper` | `Research papers` |
| `file` | `Your files` |

An unknown key gets the label `Sources`.

`Of(article)` (first match wins; `u` = the URL lower-cased, substring tests):

1. URL starts with `file:` (case-insensitive) → `file`.
2. `u` contains any of `usaspending.gov`, `fec.gov`, `lda.gov`, `lda.senate.gov`, `sec.gov`,
   `gleif.org`, `icij.org/offshoreleaks`, `offshoreleaks.icij.org`, `treasury.gov`, `ofac`,
   `projects.propublica.org/nonprofits`, `federalregister.gov`, `regulations.gov`,
   `govinfo.gov`, `congress.gov`, `courtlistener.com`, `littlesis.org`, `rdap`,
   `opensanctions.org` → `record`.
3. Any of `documentcloud.org`, `archive.org/details`, `archive.org/stream`, `loc.gov`,
   `chroniclingamerica` → `document`.
4. Any of `openalex.org`, `pubmed`, `ncbi.nlm.nih.gov`, `arxiv.org`, `doi.org`, `crossref.org`
   → `paper`.
5. Any of `wikipedia.org`, `wikidata.org`, `openstreetmap.org`, `wikimedia.org` → `reference`.
6. `wire` when **all** hold, else `web`:
   * `date.Length >= 4`;
   * `u` does not contain `web.archive.org`;
   * the URL looks like news: `u` matches `/(news|world|politics|article|story|\d{4}/\d{2}/)`,
     or contains `bbc.`, `theguardian.`, `propublica.org` or `icij.org`.

`Year(date)`: if the date has ≥ 4 units, its first 4 parse as an int, and `1700 < y < 2200`
(exclusive), return y. Otherwise 0.

---

## 12. Backup

### 12.1 What it holds

A zip containing:

* the database (a `VACUUM INTO` copy);
* every file under `media/` and `snapshots/`;
* `checksums.sha256`;
* `backup.json`.

Models and the runtime are **not** included.

### 12.2 `Backup.Create(desk, path, progress, ct) → Contents`

1. `temp = path + ".partial"`. `db = {system temp}/rsn-backup-{guid:N}.sqlite3`.
2. Report `Copying the memory`. `CopyDatabase(db)`.
3. Create a new zip at `temp`. Entries are added in this order; each file entry uses deflate
   level **Fastest** (`CreateEntryFromFile`, entry time = the file's last write time):
   1. `desk.sqlite3` (from `db`).
   2. For each folder in `["media", "snapshots"]` that exists: report `Adding {folder}`. Add
      every file recursively (`EnumerateFiles(…, AllDirectories)`, file-system order), with
      entry name `{folder}/{relative path with '\' → '/'}`.
   3. For each file entry: check cancellation, then append
      `{sha256 lowercase hex}  {entry name}⏎` (**two spaces**) to the checksum text,
      `files++`, `bytes += file length`.
   4. `checksums.sha256`: the checksum text, written with StreamWriter (UTF-8, **no BOM**),
      default compression.
   5. `backup.json`: `Contents` serialised **indented** (UTF-8 no BOM, default compression).
4. Report `Finishing`. Close the zip, then move `temp` → `path` (overwrite).
5. Always delete `db` and any remaining `temp`.

### 12.3 `backup.json`

Property names are case-sensitive and the order is fixed:

```json
{
  "Created": "2026-12-04T09:15:02.1234567Z",
  "Machine": "Windows",
  "Files": 12,
  "Bytes": 4820992,
  "Sources": 310,
  "Facts": 1204,
  "Cases": 7
}
```

| Field | Value |
|---|---|
| `Created` | UTC ISO "O" |
| `Machine` | literal `Windows` on Windows (proposed: `macOS`, `Linux`) |
| `Files` / `Bytes` | count and total size of the file entries (database + media + snapshots; not the two metadata entries) |
| `Sources` | `Articles().Count` |
| `Facts` | `Holdings().Facts`, non-rejected facts |
| `Cases` | `Cases().Count` |

The file is indented with 2 spaces, uses CRLF on Windows (0.5), and has no trailing newline.

### 12.4 `Backup.Inspect(path) → Contents`

Error messages are verbatim.

1. Open the zip. No `backup.json` entry → `This is not a Red String News backup.`
2. No `desk.sqlite3` entry → `This backup has no memory in it.`
3. Deserialise `backup.json`. A null result → `The backup's description is unreadable.`
4. If `checksums.sha256` exists, read it line by line (CRLF or LF). Split each line on the
   **first** `"  "` into 2 parts; skip lines without one. Then:
   * the entry `parts[1]` must exist, else `The backup is missing {name}.`;
   * its SHA-256 must equal `parts[0]` (hex compared case-insensitively), else
     `{name} in the backup is damaged.`

A backup without `checksums.sha256` is accepted unchecked.

### 12.5 Staging and restore

* `Stage(root, path)`: `Inspect(path)` (throws on problems), then write `root/restore.pending`
  containing `Path.GetFullPath(path)`.
* `Staged(root)`: whether `restore.pending` exists.
* `Unstage(root)`: delete it.
* UI confirmation, verbatim: title `Restore this backup?`, body
  `Made {Ago(Created)}: {Sources:N0} sources, {Facts:N0} facts, {Cases} cases. It replaces the memory at the next start. What is here now is moved to a before-restore folder, not deleted.`,
  button `Restore at next start`. After staging: `Ready to restore` /
  `Close and reopen Red String News to finish.`

`ApplyPending(root) → string` runs at startup before the database opens:

1. No `restore.pending` → return `""`.
2. Read the path (trimmed) and delete the marker. If the zip no longer exists → return `""`.
3. `keep = root/before-restore-{local now:yyyyMMdd-HHmmss}`. Create it.
4. Move `desk.sqlite3`, `desk.sqlite3-wal` and `desk.sqlite3-shm` (those that exist) into `keep`.
5. Move the folders `media` and `snapshots` (those that exist) into `keep`.
6. For each zip entry, in zip order:
   * skip names ending in `/`, and `backup.json` and `checksums.sha256`;
   * **Path-traversal guard:** `target = GetFullPath(Combine(root, entryName))`. Skip unless
     `target` starts with `GetFullPath(root) + separator`, compared **case-insensitively**;
   * **Allow-list:** skip unless the name is exactly `desk.sqlite3` or starts with `media/` or
     `snapshots/`;
   * create the parent folders and extract (overwrite).
7. Return `keep`.

`ApplyPending` does not re-verify checksums; `Stage` already did. Restore copies media and
snapshots, but the database rows keep the absolute paths of the backup's origin machine. See
the cross-OS note (18).

---

## 13. Snapshots (kept copies of cited pages)

`Snapshots.Keep(desk, source, ct) → Snapshot?`:

1. Return null unless the URL starts with `http` (case-insensitive).
2. `(bytes, mediaType) = Research.Raw(url)`. This is the guarded research client: public
   addresses only, size-capped, success status required. Return null if there are no bytes.
3. `hash` = SHA-256 of the bytes, **lowercase** hex.
4. `last = Snapshots(id).First()` (newest by `taken`). If `last.Sha256 == hash` and its file
   exists, return `last` (no new copy).
5. Create `root/snapshots/`. The extension comes from the media type:

   | Media type | Extension |
   |---|---|
   | `application/pdf` | `.pdf` |
   | `application/json` | `.json` |
   | `text/plain` | `.txt` |
   | `text/xml`, `application/xml` | `.xml` |
   | anything else, including empty | `.html` |

6. `taken = UtcNow`. File = `snapshots/{source.Id}-{taken:yyyyMMddHHmmss}{ext}` (UTC). Write the bytes.
7. `AddSnapshot(id, taken ISO "O", hash, absolute file path, "")`. Return the newest snapshot.

`KeepCited(desk, ids, progress, ct) → count`:

* For each distinct id: skip if there is no article or it already has any snapshot.
* On success, count it and report `Kept a copy of {Domain}`.
* On an HTTP, IO or timeout failure (not cancelled), report
  `Could not keep a copy of {Domain}: {message}`.
* The investigator calls it after saving a draft when `keep-cited` ≠ `off`.

---

## 14. Imports (bringing in the reporter's own files)

### 14.1 Supported types

Extensions are matched case-insensitively.

| Group | Extensions |
|---|---|
| Text | `.txt .md .markdown .log .json .xml .csv .tsv .rtf .srt .vtt` |
| Pages | `.html .htm .xhtml .mht` |
| Office | `.pdf .docx .xlsx .pptx .odt` |
| Mail | `.eml` |
| Pictures | `.png .jpg .jpeg .tif .tiff .bmp .gif .webp .heic` |
| Sound | `.wav .mp3 .m4a .wma .aac .flac .ogg .mp4 .mov .m4v .wmv .avi .mkv` |

`Supported` is the concatenation in that order (also the picker filter).

### 14.2 `Expand(paths)`

* A folder is enumerated recursively, ignoring inaccessible entries and skipping **Hidden and
  System** attribute files. Keep supported extensions and the first **5000** per folder.
  * Linux/macOS: hidden = name starts with `.` (also the macOS `hidden` flag); there is no
    System attribute.
* A file path is added as-is, whatever its extension.
* Finally deduplicate case-insensitively.

### 14.3 `Bring(desk, paths, confidential, readers, progress, ct) → List<Brought>`

The UI checkbox `Confidential: never sent to web research, left out of exports unless asked`
is **checked by default** (`confidential = true`).

For each file *i* of *N*, report `Bringing in {i} of {N}: {file name}`, then:

1. Size > **2 GiB** (`2L << 30` = 2,147,483,648 bytes) → `Brought(path, 0, "Larger than 2 GB; left out.", false)`.
2. `sha` = SHA-256 of the file, **lowercase** hex. If `SourceWithFingerprint(sha)` is non-zero →
   `(path, thatId, "Already in the newsroom.", false)`. This is the dedupe: same bytes, any
   name or path.
3. `(title, body, date, note) = Read(path)`. Cut `body` to 3,000,000 units.
4. If `body.Trim()` is shorter than 20 → `(path, 0, note != "" ? note : "No readable text found.", false)`.
5. `date0` = date, or the file's last-write time in UTC ISO "O".
6. `KeepFile(title.Trim() or file name without extension, path, body, date0)`.
7. `SetOrigin(id, path, sha, confidential)` → `(path, id, note, true)`.
8. Any exception other than cancellation → `(path, 0, innermost exception message, false)`.
   Cancellation propagates.

`KeepFile` URL = `new Uri(Path.GetFullPath(path)).AbsoluteUri`:

* Windows: `file:///C:/Users/x/My%20Docs/a.pdf` (spaces and non-ASCII percent-encoded).
* macOS/Linux: `file:///Users/x/My%20Docs/a.pdf` (the same rules on POSIX paths).

Re-importing the same path with changed bytes updates that article in place; the same bytes
at another path are reported as already in the newsroom. The UI then:

* reports `Brought in {added} of {total} files.`;
* shows a dialog titled `Brought in` with `{added} added · {notAdded} not added`, listing
  the first 60 results;
* offers `Read them for facts` / `Later` when a model is set.

### 14.4 `Read(path)` per type

`name` = the file name without extension. The tuple is (Title, Body, Date, Note).

**Text group**

* Read with .NET `File.ReadAllText`: UTF-8 by default, with BOM detection for UTF-8, UTF-16
  LE/BE and UTF-32. Invalid bytes become U+FFFD.
* `.rtf`: `Rtf(text)` (below).
* `.srt` / `.vtt`: remove every line matching `(?m)^(\d+|WEBVTT.*|[\d:.,]+ --> [\d:.,]+.*)\r?$`
  (replaced with empty; the line break remains).
* Title = `name`, date `""`, note `""`.

**Pages group**

* Read as text, as above. The title is the first `<title[^>]*>(.*?)</title>` (ignore case,
  singleline), HTML-decoded and trimmed, else `name`.
* Body = `Wire.Readable(html)`. If it is shorter than 200: remove
  `<(script|style)\b[^>]*>.*?</\1>` (ignore case, singleline) and apply `Wire.Plain`.
* `.mht` is treated as plain HTML text (MIME is not decoded).
* `Wire.Readable(html)`:
  1. Remove `<(script|style|header|footer|nav|aside|form)\b[^>]*>.*?</\1>` (ignore case,
     singleline) → `" "`.
  2. If `<article\b[^>]*>(.*?)</article>` matches and its inner text is longer than 500, use
     only that.
  3. Take every `<(p|li|h[1-4]|td|blockquote)\b[^>]*>(.*?)</\1>`. Apply `Plain` to the inner
     text, then remove `\[\s*(\d+|[a-z]|edit|citation needed)\s*\]`.
  4. Keep texts longer than 35 that contain neither `{{` nor `[[`, distinct (first occurrence).
  5. Join with `\n` and cut to 18000.

**`.pdf`** (Windows: **UglyToad PdfPig 0.1.16**)

* `count` = number of pages.
* Title = `Information.Title` when it is longer than 3 and does not contain `Microsoft Word`
  (ignore case), trimmed; else `name`.
* Date = the document creation date → UTC ISO "O", or `""`.
* Page text = `ContentOrderTextExtractor.GetText(page)` for each page.
* Every page whose trimmed text is shorter than **25**, when a `PdfPage` reader exists: report
  `Reading scanned page {i+1} of {count} of {name}`, then replace the text with
  `readers.PdfPage(path, i)` (0-based) and count it as scanned.
* Body = `string.Join("\n\n", pages.Select((p,i) => "[Page {i+1}]\n" + p.Trim()))`.
* Note = `""` when nothing was scanned, else
  `{n} scanned page{s} read by text recognition; check quotes against the original.`
  (`s` unless n = 1).
* macOS/Linux need a text extractor that reproduces PdfPig's content-order output as closely
  as possible (PDFKit `page.string` on macOS, poppler/pdfium on Linux). Exact text parity is
  not achievable; flagged.

**`.docx`** (zip + XML; no library)

* Requires `word/document.xml`, else `This Word file has no document.`
* Paragraphs = every `w:p` (`http://schemas.openxmlformats.org/wordprocessingml/2006/main`)
  in document order. A paragraph's text is the concatenation of all descendant `w:t` values.
  Keep non-blank paragraphs and join with `\n`.
* Title = the first element with local name `title` in `docProps/core.xml` when longer than 3,
  else `name`.
* Date = the raw text of the first element with local name `created` in `core.xml` (not
  normalised), or `""`.

**`.odt`**

* Requires `content.xml`, else `This document has no content.`
* Takes every element with local name `p` or `h` (any namespace, document order), using the
  element's full text value (all descendant text). Nested `p` elements are therefore repeated.
* Keep non-blank, join with `\n`. Title = `name`, date `""`.

**`.xlsx`** (body only; title = `name`)

* Shared strings: each `si` under the root of `xl/sharedStrings.xml` → the concatenation of
  descendant `t` in the spreadsheetml namespace
  (`http://schemas.openxmlformats.org/spreadsheetml/2006/main`).
* Sheet names come from `sheet` elements in `xl/workbook.xml` (attribute `name`, default
  `Sheet`).
* Worksheets are the entries matching `^xl/worksheets/sheet\d+\.xml$`, ordered by their first
  number. For each sheet *n*, stopping once 50,000 rows have been output (checked before
  each sheet):
  1. `AppendLine("[Sheet: {name or "Sheet " + (n+1)}]")`.
  2. For each `row`, cells `c`:
     * `t="s"` → the shared string at index `v` (if valid; otherwise the raw `v`);
     * `t="inlineStr"` → the concatenation of its `t`;
     * otherwise the raw `v` (or `""`).
  3. Join the cells with `\t`. If the line is not blank, `AppendLine` it and count a row.
* Lines end with ⏎ (CRLF on Windows).

**`.pptx`**

* Slides are the entries matching `^ppt/slides/slide\d+\.xml$`, ordered by number.
* For each slide: `AppendLine("[Slide {k}]")` (k from 1), then every non-blank `a:p`
  (`http://schemas.openxmlformats.org/drawingml/2006/main`). A paragraph's text is the
  concatenation of its `a:t`; each is added with `AppendLine`.

**`.rtf`** (`Rtf`), in order:

1. `\\par[d]?` → `\n`.
2. `\\'([0-9a-f]{2})` → the char with that code (code page treated as Latin-1).
3. Remove `\{\\\*[^{}]*\}|\\[a-z]+-?\d* ?|[{}]`.

**`.eml`** (read as **Latin-1**)

* **Headers:** normalise CRLF to LF. The header block ends at the first blank line.
  * A line starting with whitespace continues the previous header (joined with a space and
    the trimmed text).
  * Otherwise `name: value`: the name lower-cased and trimmed, the value trimmed. A later
    duplicate overwrites.
* `H(x)` = the header value with RFC 2047 encoded-words decoded:
  * pattern `=\?([\w-]+)\?([BbQq])\?([^?]*)\?=\s*`;
  * B = base64 (on failure, the Latin-1 bytes);
  * Q = quoted-printable with `_` → space;
  * decode with the named charset, falling back to UTF-8.
* **Date:** `H("Date")` with a trailing `\s*\(.*\)\s*$` removed, parsed as a date-time offset
  (invariant, whitespace allowed) → UTC ISO "O", else `""`.
* **Head text** (verbatim; the `Cc:` line only when it is non-empty):

  ```
  From: {From}\nTo: {To}\n[Cc: {Cc}\n]Date: {Date}\nSubject: {Subject}\n\n
  ```

  Body = head + `text.Trim()`. Title = Subject if non-empty, else `name`.
* **Body selection:**
  * `content-type` defaults to `text/plain`.
  * For `multipart/*` with `boundary="?([^";]+)"?` (ignore case):
    1. split the body on `--{boundary}`, `TrimStart('\n')` each part, drop empty parts and
       those starting with `--`, and parse each part's headers;
    2. main = the first part that is `text/plain` (default type) **without**
       `content-disposition`; else the first `multipart/*` (recursive); else the first
       `text/html`; else `""`;
    3. attachments = the names from `(?:file)?name\*?=""?([^"";]+)""?` over
       `content-disposition + " " + content-type` of every part (decoded);
    4. if there are any, append `\n\nAttachments: {names joined by ", "}`.
  * Leaf parts:
    * transfer encoding `base64` (whitespace removed; on failure, the raw Latin-1 bytes),
      `quoted-printable` (soft breaks `=\r?\n` removed, `=XX` decoded, other characters as
      bytes), else the Latin-1 bytes;
    * charset from `charset="?([\w-]+)`, default `utf-8`; unknown → UTF-8;
    * `text/html` → replace `<(br|p|div|tr)\b[^>]*>` with `\n`, then `Wire.Plain`.

**Pictures**

* No `Picture` reader → `(name, "", "", "Text recognition is not available.")`.
* Otherwise text = `Picture(path)`. Note = `No legible text in this picture.` when the trimmed
  text is shorter than 20, else `Text read by Windows text recognition; check it against the picture.`
  (macOS/Linux: keep the sentence; whether "Windows" is replaced is an open string question,
  flagged).

**Sound**

* No `Speech` reader → `(name, "", "", "Transcribing needs a model that hears audio. Choose one on the Models page.")`.
* Otherwise text = `Speech(path, progress)`. Note = `Transcript made by the local model; check quotes against the recording.`

**Anything else:** `(name, "", "", "This kind of file is not supported.")`.

### 14.5 Readers interface (OCR and speech hand-off)

`Newsroom.Readers` is a record of three optional callbacks supplied by the app. The core
import code is platform-neutral; each app plugs in its native services.

| Callback | Signature | Contract |
|---|---|---|
| `Picture` | `(path, ct) → string` | Text recognised in a picture file, lines joined with `\n`. |
| `PdfPage` | `(path, pageIndex0, ct) → string` | Render page *pageIndex0* (0-based) of a PDF and recognise its text. Return `""` if the index is out of range. |
| `Speech` | `(path, progress, ct) → string` | A transcript of the recording. |

Windows implementation (`windows/RedString/Readers.cs`, **Windows-only APIs**):

* **OCR engine:**
  * `OcrEngine.TryCreateFromUserProfileLanguages()`, else `TryCreateFromLanguage("en-US")`;
  * else throw `Windows text recognition is not installed. Add an OCR language under Settings › Time & language › Language.`
* **Recognise:**
  * decode the image with `BitmapDecoder`, respecting EXIF orientation;
  * if the longer side exceeds `OcrEngine.MaxImageDimension`, scale down proportionally
    (Fant interpolation);
  * BGRA8 premultiplied;
  * `RecognizeAsync`, lines joined with `\n`.
* **PdfPage:** `Windows.Data.Pdf`. Render the page at width
  `clamp(pageWidth × 2.8, 1200, OcrEngine.MaxImageDimension)` px, then recognise.
* **Speech** (`Speech(models, hearing, model, setting, path)`):
  1. Route = `Speech.Choose(setting, Models.SpeechModels(), AudioRuntimes.Pick(…) != null,
     hearing)` (models.md 2.7), where setting is the `speech` setting and hearing = the `model` file
     exists and a projector is active. Route `none`:
     * setting `off` → `Recordings are turned off. Choose a speech model under Recordings on the Models page.`;
     * no `model` file → `Transcribing needs a model. Choose one on the Models page.`;
     * else `Transcribing needs a model that hears audio, with its projector. Choose one on the Models page; recordings can be brought in again afterwards.`

     Route `audio.cpp` with a path that does not exist → `The speech model for recordings is missing. Choose another under Recordings on the Models page.`
  2. Report `Converting the recording`. `MediaTranscoder` converts to WAV PCM 16 kHz, mono,
     16-bit at `{temp}/rsn-{guid:N}.wav`. If it cannot, throw
     `Windows cannot read the sound in this file ({reason}).`
  3. Route `audio.cpp`: `hearing.Ready(speech model)` (models.md 1.11). Route `model`:
     `models.Ready(model)`.
  4. Take the `data` chunk. Split it into 30-second pieces (30 × 32000 bytes). For each piece:
     * report `Transcribing {i} of {n}`;
     * skip the piece if its RMS is < 120. The RMS samples one 16-bit LE value every 64 bytes
       (every 32nd sample);
     * otherwise make it a standalone WAV (44-byte header, PCM 16 kHz mono 16-bit) and send it to
       `hearing.Transcribe(bytes)` (audio.cpp) or the model's `Describe("audio/wav", bytes)`;
     * append `[{mm}:{ss}] {text.Trim()}` + ⏎ (mm = total minutes 2-digit, ss = seconds
       2-digit, offset = i × 30 s).
  5. Delete the temp WAV. Route `audio.cpp`: stop the speech server, success or failure, so its
     memory comes back at once.

macOS and Linux supply the same three callbacks:

* OCR: Vision (`VNRecognizeTextRequest`) on macOS; Tesseract when installed on Linux.
* PDF rendering: PDFKit on macOS; poppler on Linux.
* Audio conversion to 16 kHz mono PCM: AVFoundation on macOS; GStreamer or ffmpeg on Linux.

Keep the same chunking, silence threshold and output format.

---

## 15. Exports

### 15.1 Formats

`Exports.Formats` (key, name, description, extension). All strings are verbatim and in this order:

| Key | Name | What | Ext |
|---|---|---|---|
| `pack` | `Evidence pack` | `A readable dossier with numbered citations, the facts as a spreadsheet, a timeline, and a copy of every source, with checksums so anyone can confirm nothing changed.` | `.zip` |
| `dossier` | `Dossier` | `One readable document: parties, dated facts with their quotes, and numbered sources.` | `.md` |
| `facts` | `Spreadsheet of facts` | `One row per fact: who, what, whom, when, the exact quote, the source and how it was checked.` | `.csv` |
| `timeline` | `Timeline` | `Dated events in order, ready for a graphic or a calendar.` | `.csv` |
| `citations` | `Citations` | `A numbered list of sources with when they were kept and archive links.` | `.md` |
| `json` | `Data` | `Parties, facts, sources and links as JSON for other tools.` | `.json` |
| `graph` | `Network` | `Parties and their ties as GraphML for Gephi, yEd or similar.` | `.graphml` |

Options: `ExportOptions(SourceText = true, TrustedOnly = false, Confidential = false)`. UI
labels, verbatim:

* `A copy of each source (evidence pack)` (enabled only for `pack`)
* `Only checked facts and records`
* `Include confidential sources`

The suggested file name is `SafeName(title)` + (` evidence` for packs):

* invalid file-name characters → space, then trim;
* empty → `Red String News`;
* longer than 60 → the first 60, trimmed.

Windows' invalid set is `"<>|`, `:*?\/` and control chars 0–31. Use that same set on every OS
so names match.

### 15.2 `Gather(desk, title, things, options) → Bundle`

`things` = ordered (kind, ref, note) items.

1. Record non-empty notes per (kind, ref). Walk the items in order:
   * `source`: add the source id (ordered set); add `FactsFrom([id])` to the fact map
     (first wins).
   * `passage`: if the passage exists, add `(passage, note)` to Passages and its article to
     sources.
   * `fact`: `FactsByIds([id])` → fact map.
   * `party`: add `Party(id)` (if found) to Parties; add `FactsAbout(id)` to the fact map.
   * `link`: if found, add to Links and add `FactsByIds(link.Facts)` to the fact map.
2. Order the facts: undated last, then by `Date` ascending, stable. .NET uses its default
   string comparer here, which is culture-sensitive. For `YYYY[-MM[-DD]]` values it gives the
   same order as an ordinal comparison, so compare ordinally.
   For each fact:
   * skip if `TrustedOnly` and the status is not `accepted`/`record`;
   * if not `Confidential` and the source is secret: `LeftOut++`, skip;
   * otherwise add it to Facts and add its source id.
3. For each source id in order: if not `Confidential` and secret, `LeftOut++`; otherwise add
   `ArticleById` (if found) to Sources.
4. Remove passages whose article has no number (not in Sources).
5. Add the parties named by the facts (subject then object ids, non-zero, distinct, fact order)
   that are not already listed, via `Party(id)`.

`Number(source)` = the 1-based index in Sources, or 0.

`Trust(fact)`:

| Condition | Text |
|---|---|
| status `accepted` | `checked by an editor` |
| status `record` | `from an official record` |
| else, origin `editor` | `added by an editor` |
| else | `read by the model, not yet checked` |

`Day(date)` (exports only):

* .NET `DateTime.TryParse(date, InvariantCulture, AdjustToUniversal)`:
  * a value with an offset or `Z` is converted to UTC;
  * a value without a zone is kept as written.
* Success → `yyyy-MM-dd`; failure → the original string.
* Practical rules:
  * ISO "O" → its UTC date;
  * `YYYY-MM-DD…` → the same day;
  * `YYYY-MM` → `YYYY-MM-01`;
  * `YYYY` alone → unchanged;
  * RFC 1123 dates parse.

### 15.3 Dossier (`dossier.md`)

`⏎` = AppendLine terminator (CRLF), `\n` = LF. Lines, in order:

```
# {Title}⏎
⏎
Prepared {local now: d MMMM yyyy} from the Red String News memory. {Facts.Count} facts from {Sources.Count} sources. Every fact quotes its source; numbers in brackets refer to the sources at the end.⏎
```

The `d MMMM yyyy` date uses current-culture month names on Windows (for example
`4 December 2026` in English). Use English names; flagged.

If `LeftOut > 0`:

```
\n{LeftOut} confidential items were left out.⏎
```

If there are parties, the heading `\n## Parties\n⏎`, then for each party (by Facts
descending, stable):

```
- **{Name}** ({Kind}){" — " + note if a note exists for ("party", id)}⏎
```

If there are links, the heading `\n## Possible links (leads, not findings)\n⏎`, then for each:

```
- {Title}{" — " + note for ("link", id)}⏎
```

If there are facts, the heading `\n## What is on file, in order\n⏎`, then for each fact:

```
- **{Date or "Undated"}** — {Sentence}. “{Quote}” [{Number(Source)}] _({Trust})_⏎
```

followed, if there is a note for ("fact", id), by:

```
  - Note: {note}⏎
```

If there are passages, the heading `\n## Passages\n⏎`, then for each (passage, note):

```
> {passage text with \s+ → " ", trimmed} [{Number(article)}]\n⏎
```

followed, if the note is non-empty, by:

```
Note: {note}\n⏎
```

Always:

```
\n## Sources\n⏎
```

followed by `Citations(desk, b, heading: false)`.

### 15.4 Citations (`citations.md`)

With `heading`:

```
# Sources: {Title}\n⏎
```

Then for each source *i* (1-based):

```
[{i}] {Title}. {Domain}. {Day(Date)}. {where}
```

* `where` = the URL. For `file:` URLs it is `Your file: ` + the unescaped local path (Windows
  form `C:\…`; native path on other OSes).
* If the source has a snapshot (newest), append ` Copy kept {Day(Taken)}, SHA-256 {first 16 hex}…`.
* If confidential, append ` CONFIDENTIAL.`
* End the line with ⏎.
* If there is a note for ("source", id), add `    Note: {note}⏎` (4 spaces).

### 15.5 Facts CSV (`facts.csv`)

* Every line ends with ⏎.
* A cell is quoted only if it contains `,`, `"`, `\n` or `\r`. Quoting wraps the cell in `"`
  and doubles inner `"`.
* Header, in this order:

```
date,subject,relation,object,quote,source_number,source_title,source_url,status,note
```

Rows: `Date`, `SubjectName`, `Phrase(Relation)`, `Target`, `Quote`, `Number(Source)`, source
title (or `""`), source URL (or `""`), **Trust text** (not the raw status), note for
("fact", id) (or `""`).

### 15.6 Timeline CSV (`timeline.csv`)

Header:

```
date,event,quote,source_number,source_url,status
```

Rows: facts with a non-empty date, in bundle order. Columns: `Date`, `Sentence` (it already ends
with ` (date)`), `Quote`, `Number(Source)`, source URL (or `""`), Trust text.

### 15.7 JSON (`data.json`)

Indented with 2 spaces (CRLF on Windows), default escaping (0.7), keys exactly as shown and in
this order:

```json
{
  "title": "…",
  "exported": "<UTC ISO O>",
  "parties": [ { "id": 1, "name": "…", "kind": "person", "names": ["alias", "…"] } ],
  "facts": [ { "id": 5, "subject": "…", "subject_id": 1, "relation": "paid", "object": "…", "object_id": 2, "date": "2020-01", "quote": "…", "source": 1, "status": "accepted", "note": "" } ],
  "links": [ { "kind": "…", "title": "…", "facts": [5, 6], "status": "new" } ],
  "sources": [ { "number": 1, "title": "…", "url": "…", "date": "…", "kind": "wire" } ]
}
```

* `names` = `Aliases(id)`.
* `relation` = the raw key.
* `object` = `Target`. `object_id` = 0 when it is a value.
* `source` = the source number.
* `status` = the raw status.
* `kind` = `SourceKinds.Of`.

Empty arrays are written `[]`.

### 15.8 GraphML (`network.graphml`)

`XDocument.ToString()`:

* **no XML declaration** (`ToString` omits it even though a declaration object is attached);
* 2-space indent and CRLF line breaks;
* self-closing tags written as `<x … />` (space before `/>`);
* an element whose content is the empty string is written `<data key="date"></data>`;
* standard XML escaping of text (`&`, `<`, `>`) and attributes (`&`, `<`, `"`).

```xml
<graphml xmlns="http://graphml.graphdrawing.org/xmlns">
  <key id="label" for="node" attr.name="label" attr.type="string" />
  <key id="kind" for="node" attr.name="kind" attr.type="string" />
  <key id="relation" for="edge" attr.name="relation" attr.type="string" />
  <key id="date" for="edge" attr.name="date" attr.type="string" />
  <key id="quote" for="edge" attr.name="quote" attr.type="string" />
  <key id="source" for="edge" attr.name="source" attr.type="int" />
  <graph edgedefault="directed">
    <node id="p{actorId}">
      <data key="label">{name}</data>
      <data key="kind">{kind}</data>
    </node>
    <edge source="p{subjectId}" target="p{objectId}">
      <data key="relation">{Phrase(relation)}</data>
      <data key="date">{date}</data>
      <data key="quote">{quote}</data>
      <data key="source">{source number}</data>
    </edge>
  </graph>
</graphml>
```

* Nodes: for each fact in order, (subject) then (object), keeping ids > 0, distinct by id
  (first wins: name and kind from that fact).
* Edges: facts with object > 0, in order.
* With nothing in the graph, it is written `<graph edgedefault="directed" />`.

### 15.9 Writing single formats

`Exports.Write(desk, b, format, path, o)` for a non-pack format writes the text with
**UTF-8 with BOM** (`new UTF8Encoding(true)`). An unknown format throws `Unknown format.`

### 15.10 Evidence pack (`.zip`)

* Written to `path + ".partial"`, then moved over `path`.
* Each entry is a deflate entry at compression level **Optimal**.
* Text entries are UTF-8 **without BOM**: `GetBytes` does not emit the preamble. This differs
  from 15.9.
* Each added entry appends `{sha256 lowercase hex}  {name}⏎` to the checksum text.

Entries, in this order:

1. `dossier.md`
2. `facts.csv`
3. `timeline.csv`
4. `citations.md`
5. `data.json`
6. `network.graphml`
7. If `SourceText`, for each source *i* (1-based):
   * `sources/{i:000}-{Slug(Title)}.txt` with content `{Title}\n{Url}\nDated: {Date}\n\n{Body}`;
   * if the newest snapshot's file exists:
     `sources/{i:000}-{Slug(Title)}-as-cited{extension of the snapshot file}` (raw bytes).
8. `README.txt`, verbatim, LF only:

```
{Title}\nExported {local now: d MMMM yyyy HH:mm} by Red String News.\n\ndossier.md — the readable file, with numbered sources.\nfacts.csv, timeline.csv — the same facts as spreadsheets.\ndata.json, network.graphml — for other tools.\nsources/ — the text of each numbered source, and the copy kept when it was cited.\nchecksums.sha256 — SHA-256 of every file here. Check with: certutil -hashfile <file> SHA256 (Windows), shasum -a 256 <file> (macOS) or sha256sum <file> (Linux)\n
```

9. `checksums.sha256`: the checksum text (StreamWriter, UTF-8 no BOM). It covers entries 1–8,
   README included.

`Slug(title)`:

* lower-case (invariant), replace `[^\p{L}\p{Nd}]+` with `-`, trim `-`;
* if longer than 48: the first 48, then trim trailing `-`;
* else if empty: `source`.

The UI after saving shows `Saved` / `{Name} saved to {path}.`

### 15.11 Case export (`Cases.cs`, Markdown)

Suggested name `RSN-{id:000}.md`. Written with `File.WriteAllTextAsync` (UTF-8 **no BOM**).

```
# {Draft.Title}⏎
⏎
{Status} · {Date} · {Model}⏎
⏎
{Draft.Summary}⏎
```

For each claim *i*:

```
⏎
## {claim.Text}⏎
⏎
Ruling: {Meta.State(i)}⏎
⏎
> {claim.Quote}⏎
⏎
{url of claim source}⏎
```

Then:

```
⏎
## Open question⏎
{OpenQuestion}⏎
```

If any figure has a picture:

```
⏎
## Image credits⏎
⏎
```

then for each pictured figure:

```
- {Name}: {join(", ", non-empty of [Credit, License, Origin, Page])}{" (identity not confirmed)" if not confirmed}⏎
```

---

## 16. Protection (file encryption)

**Windows uses EFS** (`File.Encrypt` / `File.Decrypt`, `[SupportedOSPlatform("windows")]`).
Files become readable only by this Windows account. EFS needs Windows Pro, Enterprise or
Education and an NTFS volume. **macOS and Linux need an equivalent design.** This is not
designed here. `shared/README.md` lists Keychain-keyed encrypted files (macOS) and an encrypted
folder keyed to libsecret (Linux). Whatever is chosen must keep the same markers, startup
timing, covered paths and user-visible states.

### 16.1 What is covered

* the root folder itself, which makes new files in it encrypted;
* `desk.sqlite3*` (database, WAL, SHM);
* `*.json` and `*.txt` files directly in the root;
* the folders `media/`, `snapshots/` and every `before-restore-*` folder, recursively (each
  folder, subfolder and file).

`models/`, `runtime/` and `records/` are **not** covered: they are large and hold nothing
about the reporting. The `*.pending` markers and `crash.log` do not match the patterns, but they
inherit encryption from the root folder when created after it.

### 16.2 Markers

* `encrypt.pending` / `decrypt.pending` in the root contain the UTC ISO "O" time of the request.
* `Pending(root)` = `encrypt` if `encrypt.pending` exists, else `decrypt` if `decrypt.pending`
  exists, else `""`.
* `Request(root, on)` deletes the opposite marker and writes the wanted one.
* `Cancel(root)` deletes both.
* `Encrypted(root)` = `desk.sqlite3` exists and has the Encrypted attribute.

### 16.3 `ApplyPending(root)`

Runs at startup after `Backup.ApplyPending` and before opening the desk.

1. If nothing is pending, return `""`.
2. `Cancel(root)`.
3. Apply to the paths in 16.1 in this order: root; `desk.sqlite3*`; root `*.json`, then root
   `*.txt`; then for each of `media`, `snapshots` and `before-restore-*` (if it exists): the
   folder, all subfolders, all files. Count each one.
4. Return, verbatim:
   * on: `The newsroom's files are encrypted for this Windows account ({n} files and folders).`
   * off: `Encryption is off for the newsroom's files ({n} files and folders).`
   * on IO / UnauthorizedAccess / PlatformNotSupported:
     * on: `Windows could not encrypt the newsroom's files: {message} File encryption needs Windows Pro, Enterprise or Education and an NTFS drive. BitLocker device encryption protects the whole drive instead.`
     * off: `Windows could not turn encryption off: {message}`

   The startup notice is a warning when the text contains `could not`.

### 16.4 UI states (Safekeeping)

* `Encryption is turned on at the next start.`
* `Encryption is turned off at the next start.`
* `Encrypted for this Windows account.`
* `Not encrypted by Red String News.`

Buttons: `Encrypt the newsroom's files` / `Turn encryption off`, and `Undo` (Cancel). After a
request: `Set for the next start` / `Close and reopen Red String News to finish. The memory cannot be changed while it is open.`

The "Windows" wording in these strings is platform-specific. macOS and Linux need their own
equivalents in `strings/en.json`.

The SQLite `secure_delete=ON` pragma (desk.sql) is part of protection on every OS: deleted
content is overwritten inside the database file.

---

## 17. Sample case

Full contents: **`shared/fixtures/sample-case.json`** (verbatim strings).

* `Sample.Model` = `Fictional sample`. URL = `https://{host}.northbrook.example/rsn-207`.

`Load(desk) → case id`:

1. If a case with `model == "Fictional sample"` exists, return its id (the first in
   `Cases()` order, i.e. the highest id).
2. For each article, in fixture order (sentinel, records, registry, transit):
   `AddArticle(title, url, body, UtcNow ISO "O")`. A URL already present is left as it is.
   New articles are chunked.
3. `rows` = `Articles()` whose URL contains `northbrook.example`.
4. Build the draft: each claim's `Source` = the id of the row whose URL equals that host's URL
   (exactly one must exist). `Subjects` = null.
5. `SaveDraft(draft, "Fictional sample", rows)`. All six quotes pass the word-for-word check.
6. `SaveMeta(id, { States: [verified, verified, verified, unverified, unverified, disputed],
   People: [Daniel Vance / Principal, Pelican Capital / pending; Janet Pyle / Compliance analyst
   / cleared; Marcus Hale / Director, Water Authority / flagged], Layout: {} })`.
7. Return the id.

`Remove(desk)` = `RemoveSample("Fictional sample", "%.northbrook.example/%")` (see 5.4).

---

## 18. Cross-OS notes for restore and parity

1. **Absolute paths in the database.** The following store paths of the machine that wrote
   them:
   * `figures.file`, `exhibits.file`, `snapshots.file`, `source_info.origin`;
   * `file:` article URLs;
   * the settings `model`, `embedding`, `imports`, `projector:*`.

   After a cross-machine restore, Windows itself simply finds them missing:
   * pictures show as absent (`HasPicture` false);
   * snapshot copies are skipped in exports and re-taken when cited again;
   * the model settings act as unset;
   * the embedding model is reinstalled. Because its stamp is file name + size, vectors are
     kept when it is the same model file.

   The data is still in the zip under `media/` and `snapshots/`. An app **may** resolve a
   missing path by mapping `…/media/<name>` or `…/snapshots/<name>` to the same name under its
   own root. This is a proposal, not current Windows behaviour (flagged).
2. **sqlite-vec version.** Restored vector tables are sqlite-vec 0.1.9 format.
3. **SQLite build.** Use an SQLite with FTS5, loadable extensions and no ICU on all three OSes
   so `LIKE`/`lower()` and tokenisation behave the same. The FTS5 `porter unicode61` tokenizer
   is built in.
4. Everything else in the zip (paths with `/`, checksum format, JSON names) is OS-neutral.

---

## 19. Ambiguities and open questions found while reading the code

1. **Line endings.** Windows output mixes CRLF (from `AppendLine`, indented JSON, XML) with LF
   (literal `\n`). This spec says match Windows byte for byte. The team may prefer to change
   Windows to LF everywhere instead.
2. **Culture-dependent dates in exports.** `DateTime.Now:d MMMM yyyy` uses the current culture's
   month names on Windows. Recommendation: English (invariant) on all OSes, and change Windows
   to `CultureInfo.InvariantCulture`.
3. **`certutil` in README.txt** is a Windows command. Keep it verbatim, or decide on an
   OS-neutral line (e.g. also `shasum -a 256 <file>`).
4. **"Windows" in user strings**: OCR note, encryption messages, Hello lock and the
   `vec0.dll` error. These need platform variants in `strings/en.json`.
5. **URL normalisation** depends on .NET `Uri.AbsoluteUri`. IDN hosts: .NET may keep Unicode in
   `AbsoluteUri` while `Domain` uses punycode `IdnHost`. Since `articles.url` and `feeds.url`
   are UNIQUE, small serialisation differences between OSes could create duplicates after a
   restore. A shared URL test corpus is recommended.
6. **`FactsByIds` order** has no ORDER BY. It relies on SQLite returning `id IN (…)` in
   ascending id order. Vector-found facts are therefore appended in id order, not by
   distance. Ties in `Parties` (`ORDER BY n DESC`) are also unordered.
7. **Orphans.** `Forget` leaves `passage_vectors`/`fact_vectors` rows. `RemoveSample` leaves
   passages, facts and FTS rows of the sample articles. Both are harmless and should be
   replicated, not "fixed", in only one app.
8. **`auto-index`** is read but never written by any UI.
9. **PDF text** depends on PdfPig's extractor. Other OSes cannot reproduce it exactly, so
   quotes taken from PDFs can differ slightly by OS.
10. **`.mht`** is read as raw text, so MIME-encoded parts are not decoded. This is probably
    unintended but is current behaviour.
11. **The default embedding weight** is "the smallest `.gguf` in the repo at install time". The
    repo currently has one file (`bge-small-en-v1.5-q8_0.gguf`, about 36 MB). This was not
    re-checked against the live Hub.
12. **`REDSTRING_HOME` set to an empty string** is used as-is on Windows (relative to the
    working directory). It should probably be treated as unset.
13. **Hidden-file skipping** during folder import uses Windows attributes. On macOS/Linux the
    proposal is dot-files plus the macOS hidden flag.
