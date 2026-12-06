# Updates: model compatibility, the two runtimes and the app itself

| Part | Windows reference |
|---|---|
| Versions, release lookups, offers, installs | `windows/Newsroom/Updates.cs` |
| What a llama.cpp build can read | `windows/Newsroom/Support.cs` |
| Header fields used here | `windows/Newsroom/Gguf.cs` (`Tokenizer`, `Pretokenizer`, `Gguf.Peek`) |
| Runtime builds that are not pinned | `windows/Newsroom/Runtimes.cs`, `Speech.cs` (`AudioRuntimes`) |
| Updates page, rail tile, blocked model | `windows/RedString/Updates.cs`, `Library.cs` |

The app pins a llama.cpp build (`models.md` 1.1) and an audio.cpp build (1.11). This file adds three
things on top of the pins:

1. **Compatibility.** Before a model loads, and before weights download, the app checks that the
   llama.cpp build in use can read the model's architecture and tokenizer. When it can't, the
   model is blocked and the app offers the llama.cpp update that can.
2. **Runtime updates.** The app looks for newer llama.cpp and audio.cpp releases and offers them.
   Nothing installs until the user approves it. The previous build is kept so the user can go back.
3. **App updates.** The app looks for a newer Red String News release, downloads it, checks it
   against the release's `SHA256SUMS.txt` and installs it from inside the app.

Nothing here runs without network access; with none, every check quietly finds nothing and nothing
is blocked (rule 3.4).

---

## 1. Versions

### 1.1 llama.cpp builds

`Updates.BuildNumber(tag)`: if `tag` matches `^b(\d+)$`, that number; else -1.
Builds compare by number. `b12977` is newer than `b12716`.

### 1.2 Release versions (the app, audio.cpp, llama.cpp stable releases)

`Updates.Version(text)` → three integers, or none:
1. Trim. Drop one leading `v` or `V`.
2. Cut at the first `-` or `+` (pre-release and build metadata are ignored).
3. Split on `.`. One to three parts, each all ASCII digits (no sign, no blank part), else none.
   Missing parts are 0. So `v1.2` → (1, 2, 0), `0.16.0-check` → (0, 16, 0), `1.x` → none.

`Updates.Newer(a, b)` = both parse and `a` > `b` comparing major, then minor, then patch. If either
fails to parse, false.

### 1.3 The app's own version

The version the release workflow passes to the build (`RELEASING.md`):
- Windows: the entry assembly's informational version with any `+…` suffix removed
  (`-p:Version=1.2.3` sets it). An unversioned build reports `1.0.0`; treat `1.0.0` and `0.0.0`
  from a build that was not packaged (no `-p:Version`) as **development**: see 4.1.
- macOS: `CFBundleShortVersionString`. Linux: the crate version of `redstring` (`CARGO_PKG_VERSION`),
  which `build.sh` sets.

`Updates.Development` is true when the version is `0.0.0`, or on Windows when the app does not run
from the installer's folder or the zip (4.3) and was not published with a version. A development
build still checks and shows offers, but its install button reads **Open download page** and
opens the release page instead of installing. Runtime updates install as usual.

---

## 2. What a llama.cpp build can read

### 2.1 Support lists

A build's support is three sorted lists, read from the llama.cpp source at that build's tag:

| List | Source file | Pattern (each match's group 1, deduplicated, sorted ordinal) |
|---|---|---|
| `Architectures` | `src/llama-arch.cpp` | `\{\s*LLM_ARCH_[A-Z0-9_]+\s*,\s*"([^"]+)"\s*\}` |
| `Tokenizers` | `src/llama-vocab.cpp` | `tokenizer_model\s*==\s*"([^"]+)"` |
| `Pretokenizers` | `src/llama-vocab.cpp` | `tokenizer_pre\s*==\s*"([^"]+)"` |

`Support.Parse(archSource, vocabSource)` returns the three lists, or **none** when any of the three
is empty (the files moved or changed shape; the app then treats the build's support as unknown).

Files are fetched from `https://raw.githubusercontent.com/ggml-org/llama.cpp/{tag}/{path}` with the
web client of 3.1 (30 s each). The parsed lists are cached as JSON in
`{root}/runtime/support/{tag}.json`:

```json
{"architectures": ["…"], "tokenizers": ["…"], "pretokenizers": ["…"]}
```

`Support.For(root, tag, ct)`: the cache if it parses, else fetch, parse, write the cache, return.
A failed fetch or parse returns none and writes nothing, so the next call tries again. Lookups for
the same tag in one process share one task.

At b12716 there are 181 architectures, 13 tokenizers and 101 pre-tokenizers; b12977 adds
`qwen4` and `raon` to the pre-tokenizers.

### 2.2 What a model needs

Two more header fields (`models.md` 3): `Tokenizer` = string `tokenizer.ggml.model`, `Pretokenizer`
= string `tokenizer.ggml.pre`, each `""` when missing.

`Support.Check(header, support)` → a **Need** `(Kind, Name)` or none. None when the header or support
is none, or the header's architecture is `audiocpp` (audio.cpp reads those). Otherwise the first of:
1. `("architecture", Architecture)` if Architecture is not `""` and not in Architectures;
2. `("tokenizer", Tokenizer)` if Tokenizer is not `""` and not in Tokenizers;
3. `("pre-tokenizer", Pretokenizer)` if Tokenizer is `gpt2`, Pretokenizer is not `""` or `default`,
   and not in Pretokenizers (llama.cpp only checks the pre-tokenizer of BPE vocabularies).

### 2.3 What the runtime said

`Support.FromConsole(lines)`: the first line, scanning from the start, that matches
`unknown (model architecture|tokenizer|pre-tokenizer type): '([^']*)'` gives the Need
(`architecture`, `tokenizer`, `pre-tokenizer` in that order of the alternatives) and group 2. Else
none. This catches what the support lists missed.

`Support.Reason(lines)`: the line to show when a load fails for another reason. A line is
**generic** when it contains `exiting due to model loading error` or `failed to load model`. The
first line that contains ` E ` or `error` (ignoring case) and is not generic; else the last line
that contains either; else none. (This replaces `models.md` 1.6's "last line containing error".)

### 2.4 Reading the header of weights that are not downloaded yet

`Gguf.Peek(url, ct)`: GET `url` with `Range: bytes=0-8388607` (8 MiB), 30 s timeout, reading at most
8 MiB of the body. A status other than 2xx is a failed peek. Parse the GGUF header as `Gguf.Read` does, but stop quietly
where the bytes run out, and keep what was read. Returns `(Architecture, Tokenizer, Pretokenizer)`,
each `""` if not reached, or none if fewer than 24 bytes arrived or the magic is wrong. The parsing
itself is `Gguf.Peek(bytes)`, which the checks use. Hugging Face
weights put the tokenizer keys before the token list, so 8 MiB is plenty. For split weights peek the
first part. The URL is the same `resolve` URL the download uses (`models.md` 2.4).

### 2.5 Deciding about a model (`Updates.Judge`)

Inputs: the model's header (or peeked header), the build in use, and the network.

1. `need = Check(header, Support.For(active build))`. None → **Ready**.
2. `stable` = the stable llama.cpp offer (3.2), ignoring the skip setting. If it exists and its
   build is newer than the active one and `Check(header, Support.For(stable.Build))` is none →
   **Needs update** `(need, stable)`.
3. `newest` = the newest llama.cpp build offer (3.3). If it exists, is newer than the active one
   and its support passes → **Needs update** `(need, newest)`.
4. Otherwise → **Not supported yet** `(need)`.

Steps 2 and 3 use the network; if it fails, the answer is **Needs update** `(need, none)`, which the
UI shows as blocked with a **Try again** action. Results are kept per (header fields, active build)
for the life of the process.

A model whose support is unknown (rule 2.1 returned none) is **Ready**: the app never blocks on a
guess. A load that still fails reads the console (2.3).

---

## 3. Finding updates

### 3.1 Requests

All requests: the shared web client, `User-Agent: RedStringNews/1.0`, `Accept:
application/vnd.github+json` for `api.github.com`, 30 s timeout, no token. GitHub allows 60
unauthenticated calls an hour per address; one full check makes at most seven.

A release JSON gives: `tag_name`, `name`, `body` (notes, cut to 4000 characters, a trailing `…`
when cut), `html_url`, `published_at`, `prerelease`, and `assets[]` with `name`, `size`,
`browser_download_url` and `digest` (`sha256:<64 hex>`; an asset without a digest is unusable).

### 3.2 llama.cpp, stable

1. GET `https://api.github.com/repos/ggml-org/llama.cpp/releases/latest`. Its `tag_name` is the
   **stable version** (`v1.1.1`).
2. It must have an asset `nightly-tag.txt`. GET its download URL; the trimmed text must match
   `^b\d+$`. That is the **build** (`b12977`). Otherwise there is no stable offer.
3. GET `https://api.github.com/repos/ggml-org/llama.cpp/releases/tags/{build}` for the packages.

### 3.3 llama.cpp, newest build

GET `https://api.github.com/repos/ggml-org/llama.cpp/releases?per_page=20`; the first release whose
`tag_name` matches `^b\d+$` is the newest build. Used only by 2.5, never offered on the Updates page.

### 3.4 audio.cpp and the app

- audio.cpp: GET `https://api.github.com/repos/0xShug0/audio.cpp/releases/latest`.
- The app: GET `https://api.github.com/repos/afj176/redstringnews/releases/latest`, and its
  `SHA256SUMS.txt` asset (3.6).

### 3.5 Packages for this computer

`Updates.Packages(pinnedNames, pinnedTag, release)`: a runtime build's packages are the pinned packages for this machine (`Runtimes.For`, `AudioRuntimes.
Current`) with every occurrence of the pinned tag (`b12716`, `v0.9.7`) in the asset name replaced by
the release's `tag_name`, in order. (The Windows `cudart-…` names have no tag and stay as they are.) Each name must be an
asset of the release, with a digest; its size and SHA-256 come from the asset. If any is missing,
the release has **no build for this computer** and is not offered (the Updates page says so,
4.2). Each package: `Name`, `Url` = `browser_download_url`, `Bytes` = `size`, `Sha` = the digest
after `sha256:`, lower-cased.

The app's package by platform:

| Platform | Installed from | Asset |
|---|---|---|
| Windows | the installer | `RedStringNews-windows-x64-setup.exe` |
| Windows | the zip | `RedStringNews-windows-x64.zip` |
| macOS | | `RedStringNews-macos-universal.dmg` |
| Linux | AppImage (`APPIMAGE` is set) | `RedStringNews-linux-x86_64.AppImage` |
| Linux | the .deb (the executable is under `/usr/`) | `RedStringNews-linux-amd64.deb` |
| Linux | the tarball (anything else) | `RedStringNews-linux-x86_64.tar.gz` |

Windows counts as installed from the installer when the app folder is
`%LOCALAPPDATA%\Programs\Red String News` (ordinal, ignoring case, trailing separators trimmed),
else from the zip.

### 3.6 `SHA256SUMS.txt`

`Updates.Sums(text)`: drop one leading U+FEFF, split on line feeds; for each line, trimmed, matching `^([0-9a-fA-F]{64})\s+\*?(.+)$`, map the name
(group 2, trimmed) to the lower-case hash. Later lines win. The app's package must have a hash here
and the asset's own `digest`, when present, must agree, else the release is not offered.

### 3.7 Offers

An **Offer**: `Kind` (`app`, `llama`, `audio`), `Version` (for llama.cpp the stable version, else
the tag), `Build` (llama.cpp: `bNNNNN`; else the tag), `Notes`, `Page` (`html_url`), `Published`,
`Packages[]` of `(Name, Url, Bytes, Sha)` and `Bytes` = their sum.

`Updates.Offered(kind, current, offer, skipped)`:
- llama: `BuildNumber(offer.Build) > BuildNumber(current)`;
- audio and app: `Newer(offer.Version, current)`;
- and `offer.Version != skipped` (ordinal).

The current llama.cpp and audio.cpp builds are the active ones (5.1).

### 3.8 When to look

- **At startup**, after the first frame, when setting `updates-check` is not `off` and the last
  check (setting `updates-checked`, ISO 8601 UTC) is missing, unparseable or at least 20 hours
  old. Runs in the background and never uses the work slot (`ui.md` 4.7).
- **Every 6 hours** while the app runs, with the same conditions.
- **Check now** on the Updates page, whatever the settings.

A check fetches app, stable llama.cpp and audio.cpp in parallel. Each part fails on its own: a
failed part keeps that kind's previous offer from `updates.json`. A finished check writes
`{root}/updates.json`:

```json
{"checked": "2026-12-06T15:04:05Z", "offers": [ {"kind": "llama", "version": "v1.1.1", "build": "b12977",
  "notes": "…", "page": "https://…", "published": "2026-12-04T08:21:49Z",
  "packages": [{"name": "…", "url": "…", "bytes": 1, "sha": "…"}]} ], "failed": ["audio"]}
```

Writers may add each offer's computed `bytes` and `fits` (Windows does); readers ignore them.

and sets `updates-checked`. At startup the app reads `updates.json` so offers show before the check
runs. A check that finds an offer that was not in the previous `updates.json` raises one toast
(4.4).

---

## 4. Screens

### 4.1 Where updates show

- **Rail tile.** When at least one offer is shown (3.7, not skipped), the sidebar shows an
  **Updates** tile above the engine card: Row(10) of glyph U+E895 (`yarn`) and Column(2) [Text 12.5
  `Updates ready` (or `Update ready` for one), Label `{n} TO REVIEW`]. Tile rest `#2B1B17`, border
  `#6A2A25`; click → the Updates page. Compact rail: only the glyph with a red dot badge; tooltip
  `Updates ready`. While an update downloads or installs, the label reads `DOWNLOADING · {pct}%` or
  `INSTALLING`.
- **Updates page.** Section `Updates`. It is not in the section list; the rail tile, toasts and the
  Models page open it. While it is open no section is chosen in the rail.

### 4.2 Updates page

`PageTitle("Updates", "Red String News and the engines it runs on. Nothing installs until you say so.",
[Check now])`. **Check now** (U+E72C) runs a check; while checking it reads `Checking…` and is
disabled. Under the title: Text 13 muted `Checked {Ago(checked)}` or `Not checked yet`; when the
last check had failures, append ` · couldn't reach GitHub for {names joined with " and "}` (names
`Red String News`, `llama.cpp`, `audio.cpp`).

Then three cards (Card, padding 22), in this order: **Red String News**, **llama.cpp**,
**audio.cpp**. Each card:

- Header Row: Display name (Head 22) and a chip: `Up to date` (green), `Update available` (red,
  filled), `Downloading` / `Installing` (amber), `Ready to install` (green, filled), `Skipped`
  (muted).
- Text 13 soft subtitle:
  - app: `The newsroom app`;
  - llama.cpp: `Runs the investigation and search models`;
  - audio.cpp: `Turns recordings into text`.
- Facts (Label rows, mono): `IN USE  {current}` and, when offered, `AVAILABLE  {version}` +
  (llama.cpp) ` · BUILD {build}` + ` · {Bytes} DOWNLOAD` + ` · {Ago(published)}`.
  llama.cpp's in-use line is `{build}` plus ` (v{stable})` when it is the build of the last known
  stable release.
- When offered: **What's new**: the notes as plain text (Text 13.5 soft, Markdown markers `#`, `*`,
  `` ` `` stripped at line start, blank lines kept), max 8 lines with a `Show all` / `Show less`
  link; then a `Release page` link (U+E8A7) to `Page`.
- Actions (Row 8):
  - Offered, idle: primary **Update** (U+E896) for runtimes, **Download update** for the app;
    **Skip this version** (sets `updates-skip-{kind}` to Version; the card shows `Skipped` and an
    **Undo** link that clears it).
  - Downloading: a progress bar (height 6) and Text 12.5 soft `{Bytes(done)} of {Bytes(total)} ·
    {MB/s:0.0} MB/s · about {time left}` (time left `{m} min` / `{s} s`, omitted for the first 2 s);
    **Pause** (cancels; the `.part` file resumes, `models.md` 2.5).
  - Runtime, installing: Text `Checking the new build…` then `Switching to {build}…`.
  - App downloaded and verified: Text 13 green `Verified against the release's checksum.`; primary
    **Restart and install** (U+E777) → 6.
  - Development build: the primary action is **Open download page** → `Page`.
- Not offered: Text 13 muted `You have the latest version.`, or for a runtime whose newest release
  has no build for this computer: `{version} has no build for this computer yet.`
- llama.cpp and audio.cpp, when a previous build is kept (5.3): a link **Go back to {previous}**.
  When the active build is not the pinned one: Text 12 muted `The app was tested with {pinned}.`
- Each card shows its own error inline (Text 13 red) with **Try again**.

Bottom of the page: a ToggleSwitch `Look for updates automatically` (setting `updates-check`, on
unless `off`), and Text 12.5 muted `The app asks GitHub once a day. It sends nothing about you or
your newsroom.`

### 4.3 Blocked models

**Models hero** (`ui.md` 11.1), for a chat or embedding model in the library, after the memory meter:
`Updates.Judge` runs in the background (cached, 2.5). While it runs nothing changes. Then:

- **Needs update** with an offer: a Spine card (amber) with Column(8):
  - Head 17 `This model needs a newer llama.cpp`
  - Text 13.5 soft: `{model} uses the {name} {kind}, which llama.cpp {active} can't read.` +
    ` llama.cpp {offer.Version} ({offer.Build}) can.` For a newest-build offer instead:
    ` The newest llama.cpp build, {offer.Build}, can. It is newer than the latest stable release.`
  - Row(8): primary **Update llama.cpp** (U+E896; while running shows the same progress as 4.2,
    inline) and **See updates** → Updates page.
  The primary **Load model** button is disabled while the model is blocked.
- **Needs update** without an offer (network failed): the card's text ends
  ` Couldn't reach GitHub to find an update.` and the action is **Try again**.
- **Not supported yet**: Spine card (red): Head 17 `No llama.cpp release can read this model yet`,
  Text `{model} uses the {name} {kind}. Support usually arrives within days of a new model; the app
  will tell you when an update can read it.` Load is disabled. When a later check finds an offer that
  passes, the toast of 4.4 says so.

**Library tab** (`ui.md` 11.9): a model whose Judge result is not Ready gets an amber chip
`Needs newer llama.cpp` (red `Not supported yet`), and its **Use** button still works (the hero
explains).

**Discover tab** (`ui.md` 11.10): when a repository's weights are listed, peek the first part of the
first weight (2.4) and Judge it. While that runs, Text 12.5 muted `Checking llama.cpp support…`. If
blocked, above the weights: the same card as the hero, title `These weights need a newer llama.cpp`
(or `No llama.cpp release can read these weights yet`), and every **Download** button is disabled
with tooltip `Update llama.cpp first`. When the update finishes the details redraw and the buttons
come back. A failed peek blocks nothing.

**Load failure.** When `models.Ready` fails and `Support.FromConsole` finds a Need, the error is
raised as a **RuntimeTooOld** with the message `llama.cpp {active} can't read this model: it uses the
{name} {kind}.` The toast `That didn't work` gets the action **Find an update** → runs Judge and opens
the Models page, where the hero card shows. When no Need is found, the toast shows the **first**
console line containing ` E ` or `error` (case-insensitive) that is not the generic
`exiting due to model loading error` / `failed to load model` lines, else the last such line
(replacing `models.md` 1.6's rule).

### 4.4 Toasts

- After a check that found something new: **Updates ready** / `Red String News {v} is available.`, or
  `llama.cpp {v} is available.`, or `audio.cpp {v} is available.`, or `{n} updates are available.`; Informational, action
  **Review** → Updates page. Not raised for skipped versions.
- After a check that found an update for a blocked model: **{model} can run now** / `llama.cpp
  {version} can read it.`, action **Update llama.cpp**.
- Runtime switched: **Now using llama.cpp {build}** / `Models load with it from now on.` (Success),
  action **Go back** (5.3). audio.cpp: **Now using audio.cpp {tag}** / `Recordings use it from now
  on.`
- App download verified while the user is on another page: **Update ready to install** / `Red
  String News {v} is downloaded and verified.`, action **Restart and install**.

---

## 5. Installing a runtime update

### 5.1 Active builds

Settings `llama-build` and `audio-build`: the tag in use, or `""` for the pinned build. The active
build is the setting when its folder (5.2) has the server executable, else the pinned build.

- `Models.Build` (property) is the active llama.cpp build. The install folder becomes
  `Runtimes.Folder(machine, build)` = `"{build}-" + backend` plus the toolkit suffix rule of
  `models.md` 1.2. The runtime caption (`models.md` 5) reads `llama.cpp {build}`.
- `Hearing.Build` is the active audio.cpp tag; its folder is `audio-{tag}-{kind}`.
- `Models.Ready`'s signature includes the build, so switching builds reloads the model the next time
  it is needed. Switching stops a loaded model or a running speech server (they reload on demand).

When the active build is not the pinned one and its folder is missing (deleted by hand), first run
falls back to the pinned build (the pinned packages download as before).

### 5.2 Steps (`Updates.InstallRuntime(offer, progress, ct)`)

1. Download each package to `{root}/runtime/downloads/{name}` with the resumable download of
   `models.md` 2.5 (hash and length from the offer). Progress as in 4.2.
2. Unpack exactly as `models.md` 1.4 steps 5-8 into `{root}/runtime/{Folder(build)}` (llama.cpp) or
   as 1.11 (audio.cpp). Delete the archives.
3. **Check the build:** run the server executable with `--version` (llama.cpp) or `--help`
   (audio.cpp) in its folder, 60 s timeout. It must exit with status 0. Otherwise delete the new
   folder and fail with `llama.cpp {build} did not start on this computer, so the app kept {active}.`
4. Set `{kind}-previous` to the active build and `{kind}-build` to the new one. Stop the engine that
   uses it if it is running.
5. Remove the folders of every other build of that runtime for this machine (`b*-{backend}*`,
   `audio-*-{kind}`) except the new, the previous and the pinned one. Remove
   `{root}/runtime/support/*.json` for builds that no longer have a folder, except the pinned one.

Only one runtime install runs at a time per kind. Runtime installs do not use the work slot; they
run beside research like model downloads.

### 5.3 Going back

**Go back to {previous}**: swap `{kind}-build` and `{kind}-previous`, stop the engine, toast
**Now using llama.cpp {build}**. Available while the previous build's folder exists.

---

## 6. Installing an app update

### 6.1 Download

To `{root}/updates/{asset name}` with the resumable download (hash from `SHA256SUMS.txt`, length
from the asset). After it is verified the card reads **Ready to install**. Older files in
`{root}/updates/` are deleted when a download starts.

### 6.2 Restart and install

Confirm dialog (`ui.md` 4.8): title `Install Red String News {version}?`, body `The app closes,
installs the update and opens again. Anything running now stops; downloads resume later.` Yes
**Restart and install**. If work is running, the body starts with `{status} is still running. `.

Then, per platform, start the installer and close the app (`ui.md` 4.15) the same way as **Quit**
from the tray, so nothing is left running:

- **Windows, installer:** start `{file}` with arguments `/SILENT /SP- /NOCANCEL /NORESTART
  /CLOSEAPPLICATIONS /RELAUNCH=yes` (UseShellExecute). The installer shows its own progress window,
  replaces the app and starts it again (`windows/installer/RedStringNews.iss`, `[Run]` entry with
  `Check: Relaunch`).
- **Windows, zip:** unpack to `{root}/updates/stage-{guid}`, write `{root}/updates/swap.cmd` that
  waits for this process id to end, copies the stage over the app folder (`robocopy /E /IS /IT`),
  deletes the stage and starts `RedString.exe`; start it hidden.
- **macOS:** `hdiutil attach -nobrowse -readonly -mountpoint {tmp}` the dmg; `ditto` the `.app`
  inside to `{bundle parent}/.Red String News.update.app`; detach. If the parent folder is not
  writable, open the dmg in Finder instead and say `Drag Red String News to Applications to finish.`
  Else write a script that waits for this pid, renames the old bundle to `{bundle}.old`,
  moves the new one into place, deletes `{bundle}.old`, and `open`s the new bundle; start it detached.
- **Linux, AppImage:** `chmod 755` the download, rename it over `$APPIMAGE`, start `$APPIMAGE`
  detached, quit.
- **Linux, .deb:** run `pkexec apt-get install -y {file}` (the system asks for the password). On
  status 0, start `redstringnews` detached and quit; otherwise show `The package manager said no.
  The update is in {file}.`
- **Linux, tarball:** unpack to a stage beside the app folder, then the same wait-and-swap as the
  Windows zip with a shell script, and start the new executable.

When starting the installer fails the app stays open and shows the error in the card.

---

## 7. Settings (add to `data.md` 3)

| Key | Meaning |
|---|---|
| `llama-build` / `llama-previous` | Active and previous llama.cpp build tags; `""` = pinned |
| `audio-build` / `audio-previous` | Same for audio.cpp |
| `updates-check` | `off` turns off automatic checks |
| `updates-checked` | When the last check finished, ISO 8601 UTC |
| `updates-skip-app` / `-llama` / `-audio` | A version the user skipped |

## 8. Checks

`checks.md` 3g covers the offline parts: versions (1.1, 1.2), support parsing and checking (2.1-2.3),
the header fields and a cut-off header (2.2, 2.4 on bytes, not a URL), package names (3.5), sums
(3.6) and offers (3.7), with fixtures in `shared/fixtures/checks/updates.json`.
