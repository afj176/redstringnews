# Interface specification

Source of truth: `windows/RedString` (C#, WinUI 3, UI built in code). This document describes every
screen so that the macOS (SwiftUI/AppKit) and Linux (Rust, GTK 4, own CSS) apps can be rebuilt to
look and behave the same without reading the C#.

Companion files:

- `shared/design/tokens.json`: every colour, font, size, radius and control state. Never hard-code.
- `shared/strings/en.json`: every visible string. Quoted text below is verbatim and also in that file.

Contents

1. Conventions and building blocks
2. Icon map
3. Startup order
4. Window and shell (title bar, sidebar, status bar, toasts, dialogs, work model, lock, tray, timer, closing)
5. Desk
6. New investigation dialog
7. Source wire
8. Memory (Search, reading pane, facts, party file, Collections, export, Safekeeping, bringing in files)
9. Case files (case view, Board, evidence dialog, subjects, Dossier, Review, Connections, Markdown export)
10. Archive
11. Models (hero, hardware strip, Try it, Runtime output, downloads, Recommended, Library, Discover)
12. Research log
13. Platform mapping
14. Ambiguities and quirks found in the Windows source

---

## 1. Conventions and building blocks

### 1.1 Units and notation

- All lengths are DIPs = macOS points = GTK logical pixels. Use the numbers as they are.
- Paddings/margins are written `[left, top, right, bottom]` (WinUI order), or one number for all four.
- "UPPER" means the text is rendered upper-case by the style (Label, Chip, Display). The string itself
  is stored in its source case in `en.json`; upper-case at render time with invariant rules.
- Colours are named by their token (`ink`, `soft`, `muted`, `red`, `amber`, `green`, `blue`, `yarn`,
  `edge`, `surface`, `raised`, `chrome`, `bg`) from `tokens.json` → `color.palette`.
- `N0` numbers use en-US grouping (`1,234`). `000` means zero-padded to three digits (`RSN-007`).
  `00` means two digits (`Claim 03`).
- Every page is rebuilt from scratch when anything on it changes ("Draw"). Scroll position of the page
  is restored after a redraw (Section 4.10). Ports may diff instead of rebuild, but the visible result
  after every action must be identical, including where keyboard focus lands (Section 4.3).

### 1.2 Text styles (from `Theme.cs`)

| Helper | Font | Size default | Colour default | Other |
|---|---|---|---|---|
| `Text(s, size=14, color=ink)` | UI | 14 | ink | wraps |
| `Label(s, color=muted, size=11)` | Mono | 11 | muted | UPPER, letter-spacing 0.07em, wraps |
| `Head(s, size=20)` | Condensed, SemiCondensed, weight 600 | 20 | ink | wraps |
| `Display(s, size)` | Condensed, Condensed, weight 700 | given | ink | UPPER, line height = size × 1.08, tight line bounds |
| `Clamp(n)` | | | | at most n lines, trailing character ellipsis "…" |
| `Selectable()` | | | | text can be selected and copied with the mouse |

### 1.3 Layout helpers

- **Row(gap=8, …)**: horizontal stack; every child vertically centred.
- **Column(gap=8, …)**: vertical stack, children stretch to the column width.
- **Split(left, right, gap=12)**: two columns: left fills (`*`), right hugs its content (`auto`).
  A text block or a bordered text child is vertically centred; other children keep their own
  alignment (default: stretch/top).
- **MainSide(main, side, sideWidth, sideFirst=false)**: grid with main column `*` and side column
  `sideWidth`, column gap 20, both top-aligned. When the grid's own width is below
  `sideWidth + 440`, it becomes one column: the side column goes below main (row gap 18), or above
  main when `sideFirst` is true.
- **Flow(gap, …)**: wrapping row. Children are laid left to right at their natural size, separated by
  `gap`; when the next child would overflow, it starts a new line `gap` below. Each line's height is
  its tallest child and every child is vertically centred in its line.
- **Sheet(children…)**: the scrolling page body: a vertical scroller (no horizontal scrolling)
  containing a column with gap 18, padding `[28, 24, 28, 36]`, max width 1320, centred horizontally
  when the window is wider.
- **PageTitle(title, subtitle, actions…)**: Split of [Column(4): Display(title, 38) + Text(subtitle,
  14, muted)] and [Row(8) of actions, bottom-aligned].
- **Banner(image, content, minHeight)**: rounded box (radius 8, 1px `edge` border), background image
  scaled to cover and anchored to the right edge (vertically centred), overlaid with a horizontal
  gradient of `#120E0A` at alpha 252 → 236 (42%) → 130 (66%) → 20 (100%), then the content with
  padding `[26, 22, 26, 22]`, vertically centred. Clip the image and gradient to the rounded corners.

### 1.4 Surfaces

- **Card(child, padding=16)**: background `surface`, 1px `edge` border, radius 6.
- **Spine(child, colour)**: a Card with a 3px-wide bar of `colour` on its left edge, inset 6 from top
  and bottom, radius 2, drawn over the card border.
- **Chip(text, colour=muted, filled=false)**: Label style 10.5, no wrap, padding `[7, 2, 7, 3]`,
  radius 3, 1px border in `colour` at 45% opacity, background `colour` at 7% opacity (20% when
  filled), text in `colour`. Vertically centred in its row.
- **Dot(colour, size=8)**: filled circle.
- **SectionTitle(title, trailing?)**: Split of Head(title, 19) and the trailing element; padding
  bottom 8, 1px `edge` bottom border.
- **Count(n)**: Label(n formatted `00`, red, 13). Example: `07`, `12`, `153`.
- **Empty(glyph, title, body, buttons…)**: a Card containing a centred Column(10) with margin 22 top
  and bottom: glyph (size 30, red), Head(title, 21) centred, Text(body, 14, muted) centred with max
  width 440, then a centred Row(8) of buttons.

### 1.5 Buttons

- **Act(title, action, primary=false, icon?)**: button with padding `[12, 6, 12, 7]`. With an icon:
  Row(8) of glyph (size 13) and the title. Accessible name = title. Primary buttons are red
  (`tokens.components.button.primary`); others use `button.normal`.
- **Job(title, work, primary, icon, wait = true)**: an Act whose action runs `work` through the work
  model (Section 4.7) under the name `title`: one long operation at a time; asked for while another
  runs, it waits its turn in the activity drawer (4.5).
- **IconButton(glyph, name, action)**: glyph only (size 13), padding `[8, 7, 8, 7]`; tooltip and
  accessible name are `name`.
- **Tile(content, name, action, rest?, hover?, border?)**: a full-width button that acts as a
  selectable card: padding `[14, 12, 14, 12]`, radius 6, content stretched. Defaults: rest `surface`,
  hover `raised`, pressed = rest, border `edge` (hover `#5E5140`). If colours are given, pressed = rest
  and the given border is used in all states. Accessible name = `name`. Text colour as normal buttons.
- All buttons: Enter and Space activate when focused; Tab order follows visual order.

### 1.6 Formatting helpers

- **Ago(date)**: parse as UTC (invariant). If unparsable, show the raw string. Else by age:
  < 1 minute `just now`; < 1 hour `{m}m ago`; < 1 day `{h}h ago`; < 30 days `{d}d ago`; otherwise the
  local date formatted `d MMM yyyy` (e.g. `4 Dec 2026`). Values are truncated, not rounded.
- **Bytes(n)** (binary units): ≥ 1 GiB → `{n/2^30:0.0} GB`; ≥ 1 MiB → `{n/2^20:0} MB`; else
  `{n/1024:0} KB`. `0` format rounds half away from zero (.NET); `0.0` one decimal.
- **Short(n)**: ≥ 1,000,000 → `{n/1e6:0.#}M`; ≥ 1,000 → `{n/1e3:0.#}K`; else the number.
- **Plural(n, noun)**: n == 1 → `1 noun`; else `{n:N0} nouns`.
- **Clip(s, n)** (memory/collections): if longer than n characters → first n−1 characters + `…`.
- Month and day names are English (`Fri`, `Dec`) regardless of OS locale.

---

## 2. Icon map

The Windows app uses Segoe Fluent Icons. macOS uses SF Symbols; Linux ships its own symbolic SVGs
named as below (draw them to match the Segoe shapes; fall back to the Adwaita icon of that name).

| Codepoint | Segoe name | Shape | Where used | SF Symbol | Linux (Adwaita-style) |
|---|---|---|---|---|---|
| U+E8A1 | PreviewLink | framed page with header bar | Sidebar: Desk | `newspaper` | `x-office-document-symbolic` (bundle `rsn-desk-symbolic`) |
| U+E789 | Megaphone | megaphone | Sidebar: Source wire; empty wire; Publish button | `megaphone` | `rsn-megaphone-symbolic` (fallback `audio-volume-high-symbolic`) |
| U+E8F1 | Library | three books | Sidebar: Memory; Library tab; memory empties; "Open the memory"; "Read the wire for facts" | `books.vertical` | `library-symbolic` (fallback `accessories-dictionary-symbolic`) |
| U+E8B7 | Folder | closed folder | Sidebar: Case files; empty cases; "Choose a folder…" | `folder` | `folder-symbolic` |
| U+E7B8 | Package | archive box | Sidebar: Archive; empty archive; board "Thing" kind | `archivebox` | `package-x-generic-symbolic` |
| U+E950 | Processing (chip) | CPU chip | Sidebar: Models; empty library | `cpu` | `rsn-chip-symbolic` (fallback `computer-chip-symbolic`) |
| U+E9D9 | Diagnostic | pulse line in a box | Sidebar: Research log; empty log; "Test it on the story" | `waveform.path.ecg.rectangle` | `utilities-system-monitor-symbolic` |
| U+E710 | Add | plus | New investigation, Add subject, Add, New collection, Add a fact, Possible names, Add GGUF file… | `plus` | `list-add-symbolic` |
| U+E711 | Cancel | X | Remove/Dismiss/Close/Wrong/Stop watching | `xmark` | `window-close-symbolic` |
| U+E712 | More | three dots | Model row "More" menu | `ellipsis` | `view-more-symbolic` |
| U+E714 | Video | video camera | Polaroid placeholder for video | `video` | `camera-video-symbolic` |
| U+E718 | Pin | push pin | Case tab "Board" | `pin` | `view-pin-symbolic` |
| U+E71A | Stop | square | Unload model; Try it Stop | `stop` | `media-playback-stop-symbolic` |
| U+E71B | Link | chain link | Lead empties; case tab "Connections"; Find connections | `link` | `insert-link-symbolic` |
| U+E71F | ZoomOut | magnifier minus | Board zoom out | `minus.magnifyingglass` | `zoom-out-symbolic` |
| U+E721 | Search | magnifier | Investigate; Index for search; No matches; Discover tab; picture Search | `magnifyingglass` | `system-search-symbolic` |
| U+E723 | Attach | paper clip | Story "Attach image, video or audio evidence" | `paperclip` | `mail-attachment-symbolic` |
| U+E72B | Back | left arrow | Archive back; party file "Memory" back | `arrow.left` | `go-previous-symbolic` |
| U+E72C | Refresh | circular arrow | Refresh wire; Rescan disk; Test again | `arrow.clockwise` | `view-refresh-symbolic` |
| U+E72E | Lock | closed padlock | Lock overlay; Lock now; Encrypt | `lock` | `changes-prevent-symbolic` |
| U+E734 | FavoriteStar | star outline | Models tab "Recommended" | `star` | `starred-symbolic` (outline: `non-starred-symbolic`) |
| U+E73A | CheckboxComposite | checked box | Memory tray "{n} chosen" | `checkmark.square` | `checkbox-checked-symbolic` |
| U+E73E | CheckMark | tick | Worth pursuing; source says this; This is the right…; Checked; Use it; On this PC | `checkmark` | `object-select-symbolic` |
| U+E82F | Lightbulb | light bulb | Case tab "Hypotheses"; no hypotheses empty | `lightbulb` | `rsn-lightbulb-symbolic` |
| U+E897 | Help | question mark | Why not? "Ask" | `questionmark` | `rsn-help-symbolic` (fallback `help-about-symbolic`) |
| U+E9CE | Unknown | question mark in a circle | Ask the sceptic | `questionmark.circle` | `rsn-unknown-symbolic` |
| U+E7A7 | Undo | curved arrow back | Restore a dismissed connection | `arrow.uturn.backward` | `edit-undo-symbolic` |
| U+E74D | Delete | trash can | Remove feed; Remove follow-up; Remove picture; Remove from board; Delete collection; Forget source; Delete download… | `trash` | `user-trash-symbolic` |
| U+E74E | Save | floppy disk | Keep a copy now; export Save | `square.and.arrow.down` | `document-save-symbolic` |
| U+E768 | Play | play triangle | Run follow-ups; Load model; Try it Run | `play` | `media-playback-start-symbolic` |
| U+E707 | MapPin | map pin on base | Board "Place" kind | `mappin.and.ellipse` | `mark-location-symbolic` |
| U+E774 | Globe | globe | Open the archived copy | `globe` | `globe-symbolic` (fallback `web-browser-symbolic`) |
| U+E777 | UpdateRestore | anticlockwise arrow | Board Reset layout; Restore from a backup… | `arrow.counterclockwise` | `edit-undo-symbolic` |
| U+E77B | Contact | person bust | Board "Person" kind | `person` | `avatar-default-symbolic` |
| U+E785 | Unlock | open padlock | Unlock | `lock.open` | `changes-allow-symbolic` |
| U+E787 | Calendar | calendar | Board "Event" kind | `calendar` | `x-office-calendar-symbolic` |
| U+E7B3 | RedEye | eye | Watch this search | `eye` | `view-reveal-symbolic` |
| U+E825 | Bank | columned building | Board "Organization" kind | `building.columns` | `rsn-bank-symbolic` (fallback `system-users-symbolic`) |
| U+E838 | FolderOpen | open folder | Model menu "Show in File Explorer" | `folder` (open) | `folder-open-symbolic` |
| U+E896 | Download | arrow into tray | Download buttons; "Choose a repository" empty | `arrow.down.to.line` | `folder-download-symbolic` |
| U+E8A3 | ZoomIn | magnifier plus | Board zoom in | `plus.magnifyingglass` | `zoom-in-symbolic` |
| U+E8A5 | Document | page | Case tab "Dossier"; fact source-domain button | `doc` | `text-x-generic-symbolic` |
| U+E8A7 | OpenInNewWindow | box with arrow out | Open source / Open original / Open / Image source and license / Open on Hugging Face | `arrow.up.forward.square` | `adw-external-link-symbolic` (fallback `send-to-symbolic`) |
| U+E8AC | Rename | text with cursor | Rename collection | `character.cursor.ibeam` | `document-edit-symbolic` |
| U+E8B5 | Import | arrow into bar | Bring in files | `square.and.arrow.down.on.square` | `document-import-symbolic` |
| U+E8C1 | Characters | "A" with glyph | Merge with… | `character` | `rsn-merge-symbolic` (fallback `format-text-plain-symbolic`) |
| U+E8C6 | Cut | scissors | Alias split button | `scissors` | `edit-cut-symbolic` |
| U+E8C8 | Copy | two pages | Model menu "Copy path" | `doc.on.doc` | `edit-copy-symbolic` |
| U+E8D2 | Font | "AA" | Read for facts | `textformat` | `font-x-generic-symbolic` |
| U+E8D6 | Audio | music note | Polaroid placeholder for WAV | `music.note` | `audio-x-generic-symbolic` |
| U+E8E5 | OpenFile | page with arrow | Open file; Choose file…; Choose files… | `doc.badge.arrow.up` | `document-open-symbolic` |
| U+E8F7 | SyncFolder | folder with sync arrows | Back up everything… | `externaldrive.badge.timemachine` | `folder-sync-symbolic` (fallback `drive-harddisk-symbolic`) |
| U+E9A6 | FitPage | four corner brackets | Board Fit board | `viewfinder` | `zoom-fit-best-symbolic` |
| U+E9D5 | CheckList | ticked list | Case tab "Review" | `checklist` | `view-list-bullet-symbolic` (bundle `rsn-checklist-symbolic`) |
| U+E70D | ChevronDown | down chevron | Move down; combo/expander chevrons | `chevron.down` | `pan-down-symbolic` |
| U+E70E | ChevronUp | up chevron | Move up | `chevron.up` | `pan-up-symbolic` |
| U+E70F | Edit | pencil | Fact "Edit" | `pencil` | `document-edit-symbolic` |
| U+EDE1 | Export | arrow out of bar | Export as Markdown; Take out | `square.and.arrow.up` | `document-send-symbolic` |
| Symbol.Find | Find | magnifier | Query button inside search boxes | `magnifyingglass` | `system-search-symbolic` |

Icons are drawn in the button's text colour unless a colour is given. Sizes are given where used.

---

## 3. Startup order

1. **Crash log first.** Install handlers for unhandled exceptions on every thread. Each writes
   `{local time ISO 8601 to seconds}\n{full exception text}\n\n` appended to `crash.log` in the
   newsroom folder (created if missing). IO errors while writing are ignored.
2. **Newsroom folder.** `REDSTRING_HOME` environment variable if set, else the per-OS data folder
   (`%LOCALAPPDATA%\RedStringNews`, `~/Library/Application Support/RedStringNews`,
   `$XDG_DATA_HOME/RedStringNews`). Create it.
3. **Pending restore and encryption change, before anything opens the database:**
   `Backup.ApplyPending(root)` → path of the kept previous data, or empty;
   `Protection.ApplyPending(root)` → a note, or empty.
4. Open `Desk(root)`. Set `Research.SecContact = desk.Setting("sec-contact")`.
5. Create `Models(root)` with `Context = int(setting "context")` or 8192, `GpuLayers = int(setting
   "gpu-layers")` or none, `Projector = ProjectorSetting(setting "model")` (Section 11.10).
   Subscribe to `models.Changed` → coalesced refresh (Section 4.10).
6. Window title `Red String News`, app icon `newsroom.ico` (256×256 32-bit; convert to `.icns` /
   hicolor PNGs). Size the window (Section 4.1).
7. Build the shell, then the lock overlay, then the tray integration.
8. If setting `lock` == `on`: show the lock overlay immediately; the first time the window becomes
   active, start Unlock (Section 4.12).
9. Show the Desk page.
10. After the first frame (queued): if a backup was restored, toast **Backup restored** /
    `What was here before is kept in {fileName} in the newsroom folder.` (Success). If the encryption
    note is non-empty, toast **Encryption** / `{note}`, Warning if the note contains `could not`,
    else Success.
11. Start the 30-minute timer (Section 4.14).

---

## 4. Window and shell

### 4.1 Window

- Default size: width = min(1400, 0.95 × screen work-area width), height = min(920, 0.95 × work-area
  height), in DIPs/points. Minimum size 760 × 560. Not remembered between runs. Placement: OS default.
- Dark only. Background `bg` (#14110D).

```
+--------------------------------------------------------------------------------------------+
| (o) RED STRING NEWS                                           FRI 4 DEC 2026   [_][ ][X]   |  44
+--------------+-----------------------------------------------------------------------------+
| [#] Desk     |                                                                             |
| [m] Source.. |                     workspace (current page)                 [toast]        |
| [b] Memory   |                                                                             |
| [f] Case..(2)|                                                                             |
| [a] Archive  |                                                                             |
| [c] Models   |                                                                             |
| [~] Research |                                                                             |
|              |                                                                             |
| (o) model..  |                                                                             |
|  LOADED·CUDA |                                                                             |
+--------------+-----------------------------------------------------------------------------+
| ^ Refresh wire [##=#.]  Reading npr.org …                                    [Cancel all]  |  ≥36
+--------------------------------------------------------------------------------------------+
   212 (66 compact)
```

Shell grid rows: title bar 44 · body `*` · status bar auto. Body columns: sidebar 212 (66 when the
window is narrower than 1020) · workspace `*`.

### 4.2 Title bar (height 44)

- Background `chrome` (#0D0A07), 1px `edge` bottom border. The app draws into the title bar area;
  the whole strip is the drag region.
- Padding `[20, 0, 160, 0]` on Windows (160 leaves room for the caption buttons on the right).
  - macOS: hidden title, transparent title bar, full-size content; traffic lights stay at their
    standard place on the left, so use padding `[80, 0, 20, 0]` (brand starts right of the lights).
  - Linux: client-side decoration; the strip is the header bar with window buttons per the user's
    decoration layout; padding left 20 (or 80 if buttons are on the left), right 20 + buttons.
- Left: Row(12) of a pulsing dot (Dot `yarn`, 10) and the brand: Display `Red String News` size 19,
  letter-spacing 0.09em, margin top 7 (drawn as `RED STRING NEWS`).
- Pulse: dot opacity animates 1 → 0.35 over 1.2 s, auto-reverse, forever, linear. Only when the OS
  "show animations" / reduce-motion setting allows it; otherwise static at opacity 1.
- Right: today's date as a Label (mono 11, muted, UPPER) formatted `ddd d MMM yyyy`, e.g.
  `FRI 4 DEC 2026`. Computed once at startup (it does not roll over at midnight).
- Windows caption buttons: background transparent, glyphs `#F0EADB` (inactive `#A1967F`),
  hover background `#2A241C` with white glyph. Height "Tall" (matches the 44 strip).

### 4.3 Sidebar (rail)

- Background `chrome`, 1px `edge` right border, padding `[10, 14, 10, 12]`.
- Two rows: a vertically scrolling list of sections (scroll bar hidden) and, pinned at the bottom,
  the engine card.
- Sections in order (name · glyph):

| # | Name | Glyph | Badge count |
|---|---|---|---|
| 1 | Desk | U+E8A1 | none |
| 2 | Source wire | U+E789 | none |
| 3 | Memory | U+E8F1 | none |
| 4 | Case files | U+E8B7 | number of cases with status `Review` |
| 5 | Archive | U+E7B8 | number of cases with status `Published` |
| 6 | Models | U+E950 | number of downloads currently running |
| 7 | Research log | U+E9D9 | none |

- Items are Tiles, 2 apart, padding `[12, 9, 10, 9]`. Content: Split(gap 4) of [Row(12): glyph size 17
  + name Text 14] and the badge.
  - Chosen: glyph `red`, name `ink` SemiBold (600); tile rest `#2B1B17`, hover `#33201B`, border
    `#6A2A25`; badge (if count > 0) is a filled red Chip with the number.
  - Not chosen: glyph `muted`, name `soft`; rest transparent, hover `#1C1813`, border transparent;
    badge is an unfilled muted Chip.
  - Accessible name = section name.
- Compact rail (window width < 1020): column width 66, names and badges hidden, each item gets a
  tooltip with its name; the engine card shows only its dot.
- Click → go to that section (Section 4.10). The rail is rebuilt on every page draw; if a rail item
  had keyboard focus, focus is put back on the chosen item with the same focus kind (keyboard focus
  stays visible).

**Engine card** (bottom of the sidebar): a Tile with padding `[11, 10, 8, 10]` containing Row(10):
Dot (8) + Column(2) of title (Text 12.5, 1 line, max width 144) and state (Label 11, max width 144).
Click → Models.

| Condition (in order) | Dot | State word |
|---|---|---|
| engine Ready | green | `Loaded` |
| engine Loading | amber | `Loading` |
| model file (setting `model`) does not exist | red | `No model` |
| otherwise | muted | `Standby` |

- Title: the model's clean file name (file name without extension, with a trailing
  `-00001-of-00003`-style split suffix removed) if the file exists, else `Choose a model`.
- State line: `{state word} · {backend}` upper-cased, backend `CPU` / `CUDA` / `Vulkan` (macOS:
  `Metal`). Example: `LOADED · CUDA`.
- Tooltip = title. Accessible name `Model engine: {title}, {state word}`.

**Updates tile**: above the engine card when an update is ready or running (`updates.md` 4.1). The
Updates page itself is `updates.md` 4.2.

### 4.4 Workspace

Fills the body's second column; shows the current page. Toasts float over its top-right corner.

### 4.5 Activity bar and drawer

Everything long the app does shows here: the work job (4.7) and any job waiting behind it, the
Try it test run, model downloads, and runtime and app updates, plus the last few that finished.
Each can be stopped on its own; a job made of pieces (4.5.3) lists them, and each piece can be
stopped on its own too.

**Jobs.** The drawer lists, in this order:

| Key | Title | Meta line | State | Share (0-1) | Stop |
|---|---|---|---|---|---|
| work job | its Job title, else the first status text with trailing `.`/`…` removed, else `Working` | `{status text} · {since}` | Running | pieces not waiting or running ÷ pieces, when it has pieces | cancel the job |
| test run | `Test run` | `Writing a reply with the model in use` | Running | none | stop the run |
| each download running or in line | `Download {model name}` | its progress note | Running, or Waiting while in line | bytes done ÷ total | pause it (in line: drop it) |
| each update running | `Update {product}` | phase, else `{done} of {total}`, else `Starting` | Running | done ÷ total while downloading | pause it |
| each job in line (4.7) | its title, else `Next job` | `Starts when the job before it ends` | Waiting | none | take it out of line |
| finished (newest first, at most 8) | its title | `{last status} · {short time}` | Done, Failed or Stopped | none | none |

`{since}`: `just started` under a minute, `{m} min` under an hour, else `{h} h {m} min`.
A finished work job whose pieces include failed ones is Failed, its note
`{status} · {f} of {n} need a look`. A download finishes Done `Downloaded and verified`, else
its note; an update Done `Now using {build}` (app: `Downloaded, ready to install`), Stopped
`Paused. It picks up where it stopped`, else its error. The test run finishes Done with its
stats line, Stopped `Stopped`, else the status text.

**Icons and words** for a state (job and piece alike):

| State | Icon (Windows glyph) | Colour | Word (Label, upper) |
|---|---|---|---|
| Running | progress ring | accent | `Running` (red) |
| Waiting | clock U+E823 | muted | `Waiting` |
| Done | check U+E73E | green | `Done` |
| Failed | warning U+E7BA | amber | `Needs a look` |
| Stopped | stop U+E71A | muted | `Stopped` |

#### 4.5.1 The bar (closed)

- Background `chrome`, 1px `edge` top border, min height 36, padding `[8, 3, 12, 3]`.
- A 2 px line along the top edge, full width: amber while a running job has a failed piece or a
  job finished Failed since the drawer was last opened; else green for 60 s after the last job
  finished with nothing left running (until the drawer is opened); else none.
- Split: left a flat full-width toggle button (rest transparent, hover/pressed `surface`, no
  border, padding `[8, 4, 8, 4]`, min height 30); right **Cancel all** (padding `[10, 2, 10, 3]`,
  text `red`, border `#6A2A25`, hover border `red`), visible while anything runs or waits.
- Toggle content: Grid [auto, `*`], column spacing 12. Left Row(14):
  1. chevron glyph size 11 `soft`: U+E70E (up) when closed, U+E70D (down) when open;
  2. for each running job, at most 3: Row(7) of its title (Text 12 `soft`, one line, max width
     160; a download's title without `Download `) and its strip;
  3. with none running: a green check (12) for the 60 s after all finished, else a muted clock
     (12) when something waits, else a Dot `#5E5140` (7);
  4. with failed pieces in a running job, or the amber line on: Row(4) of an amber warning glyph
     (12) and the count of failed pieces (Text 12 amber; empty when none are running).
  Right: one line (Text 12.5, no wrap, ellipsis): with jobs running `+{n} more · ` (over 3)
  then `+{n} waiting · ` (if any) then the status text; with none, the status text, muted unless
  the green moment is on.
- **Strip** (110 × 10, column spacing 2, radius 2 blocks): up to 40 pieces, one equal block per
  piece in its state colour (Done green, Running `#E8594F`, Failed amber, Stopped `raised`,
  Waiting `edge`); over 40, five blocks weighted by the count in each state (Done, Failed,
  Running, Stopped, Waiting); no pieces but a share: green block of the share and an `edge`
  block of the rest; neither: a 12 × 12 progress ring.
- Accessible name of the toggle: `Show activity: {status}` / `Hide activity: {status}`.
- Click toggles the drawer.

#### 4.5.2 The drawer (open)

- Lies over the body row (sidebar and workspace) aligned to its bottom, directly above the bar;
  the rest of the body is dimmed by `#080604` at alpha 140, and clicking the dim closes the drawer.
  Toasts stay above it. Height fixed at min(460, 62% of the body height), not sized to its
  content (a scroller sized to its content can loop when its scroll bar comes and goes).
- Opens by sliding up from the bar over 180 ms (cubic ease out) while the dim fades in; closes
  the reverse (ease in). With animations turned off in the OS, it appears and disappears at once.
- Escape inside the drawer closes it and puts focus on the toggle.
- Background `chrome`, 1px `edge` top border. Header: Split of Row(12)[Label `Activity`,
  summary Text 13 `soft`] and **Clear finished** (visible when any finished entry exists; empties
  the finished list), padding `[20, 12, 16, 10]`, 1px `edge` bottom border. Summary:
  `{n} running · {n} waiting · {n} need a look` (parts that are zero left out), or
  `Nothing running`.
- Body: a vertical scroller, padding `[20, 0, 20, 12]`, of job rows; with none, Text 13.5 muted
  `Nothing is running. Refreshes, downloads, updates and investigations show here while they work.`
  with margin 18 above and below.
- **Job row**: padding `[0, 10, 0, 10]`, 1px `raised` bottom border. Grid [20, `*`, auto, 32],
  spacing 12: state icon (16); Column(2) of title (Text 14 SemiBold, ink, or muted when Done or
  Stopped, one line), meta (Text 12.5 muted, one line) and, while running with a share, a
  progress bar (width 420, margin top 6); the state word (Label 10.5 in its colour); and, while
  running or waiting, a stop button.
- **Pieces** below the row (margin left 32, padding left 14, 1px `edge` left border): all of them
  while the job runs, only the failed ones once it has finished. Two equal columns, spacing 28,
  rows 32 high, filled left to right. Each: Grid [14, auto, `*`, auto], spacing 10: state icon
  (13), name (Text 13, one line, max width 220, muted when Done or Stopped), note (Text 12 muted,
  one line, ellipsis), then Row(4) of **Retry** (a link, red, while the piece can be retried) and
  a stop button (while it waits or runs).
- **Stop button**: glyph U+E711 (size 11; 10 on pieces), padding 7, min 30 × 28, transparent,
  hover `raised` with `edge` border, glyph muted (hover ink). Tooltip and accessible name
  `Stop {title or piece name}`.
- **Cancel all** stops every job: takes everything out of line, cancels the work job, the test
  run, every download (in line too) and every running update.
- Live: while anything runs or waits, or the drawer is open, the bar and drawer refresh every
  400 ms and whenever a job or piece changes. The drawer is rebuilt only when the set of jobs,
  their states or their pieces' states change; otherwise meta lines, progress bars and piece notes
  update in place (keyboard focus stays put).

#### 4.5.3 Pieces (engine side)

`Pieces` holds the pieces of one job. The app makes one for each work job and sets it as the
*current* pieces for that job's flow of work (Windows `AsyncLocal`; ports use their task-local or
an explicit context). Engine code that does a list of things one by one runs them through
`Pieces.Each(items, name, ct, body, failed, when = any)`:

1. Each item becomes a piece named `name(item)`, state Waiting, added to the current pieces (with
   none current, to a private set; behaviour is otherwise the same).
2. Items run in order. A piece no longer Waiting when its turn comes (it was stopped) is skipped.
   Otherwise it becomes Running with its own stop linked to `ct`, and `body(item, its token)` runs.
   - returns a note → Done with that note;
   - the piece was stopped (its token cancelled while `ct` was not) → Stopped, note `Stopped`;
   - an error `when` accepts (and neither stop) → Failed; `failed(item, error)` records it and
     returns the note;
   - otherwise (`ct` cancelled, or an error `when` refuses) → Stopped (`ct` cancelled) or Failed
     with the error message, and the error goes on up.
3. After the last item, failed pieces put back in line by **Retry** run again, in order, and this
   repeats until none are put back.
4. A piece: `Stop()` on a Waiting piece makes it Stopped at once with note `Skipped`; on a Running
   one it cancels its token. `Retry()` on a Failed piece of a job not yet closed makes it Waiting.
   `Live` = Waiting or Running; `CanRetry` = Failed and not closed.
5. When the work job ends the app closes its pieces: anything still live becomes Stopped
   (`Stopped`) and nothing can be retried. Every change raises `Changed` (any thread).

Users today: the wire refresh (`research.md` 1.3) and history (`sources.md` 4.6).

### 4.6 Toasts (InfoBar)

- One toast at a time, top-right of the workspace, margin 20, max width 480, with a close (X)
  button. Title SemiBold 14 then message 14. Optional action button below/after the message.
- Severity colours (`tokens.components.infoBar.severity`): Informational bg `#2C251C`, Success
  `#21331F`, Warning `#433519`, Error `#47201C`; each with its icon.
- `Notify(title, message, severity = Success, action?)`: closes any open toast, shows the new one, and
  - if the app is hidden in the tray: also sends a system notification (Section 4.13);
  - starts a 7-second auto-close timer unless severity is Error or there is an action button.
  - Closing the toast (X or timer) stops the timer.
- Toasts with an action button: clicking the action usually closes the toast first, then acts.

### 4.7 Work model (one long operation at a time)

`Work(run, title = "", wait = true)`:

1. If a Work or a Try it test run is going, or jobs are in line: with `wait`, the job joins the
   end of the line (shown Waiting in the drawer) and starts when it reaches the front and nothing
   holds the engine; taken out of line, or the window closing, it never runs. Without `wait` (jobs
   that open a dialog: **New investigation**): toast **Something is already running** / `Let it
   finish, or cancel it first.` (Informational) and stop.
2. Clear the live activity list; remember the title and start time; make the job's pieces (4.5.3)
   current; redraw the activity bar.
3. Run. While it runs, `Report(text)` sets the status text, updates the tray tooltip and appends to
   the activity list (shown on the Desk "Live run" card), then refreshes live parts of the page and
   the activity bar. A job with no title takes the first reported text as its title.
4. If cancelled: report `Stopped.`. On any other error: `Fail(error)`: status text = the innermost
   error message, toast **That didn't work** / `{message}` (Error, stays until closed).
5. Finally: close the pieces; if hidden in the tray, system notification **Finished** /
   `{current status text}` (Success) and reset the tray tooltip; add it to the finished jobs
   (4.5); refresh live parts; start the next job in line. The test run's end also starts the next
   job in line.

Pages stay usable while work runs. `Try(action)` runs an immediate action and routes errors to
`Fail`. `Open(url)` opens a URL (or `file:` URL) in the default handler; errors go to `Fail`.

### 4.8 Confirmation dialog

`Confirm(title, body, yes)` → modal dialog: Title, body Text 14 `soft`, primary button `{yes}`,
close button `Keep`. **The default (accent/red, Enter) button is `Keep`**, the destructive `{yes}` is
the plain button. Escape = Keep. Returns true only for `{yes}`.

Dialog look (all dialogs): smoke overlay `#0000004D` over the window, dialog background `#1A1612`,
content area `#211C16`, 1px border `#443A2D`, radius 8, padding 24, title 20 SemiBold, button row
separated by `#3A3126`; buttons share the width equally, primary first then close. Default max width
548 (820 for subject dialogs, 720 for the export dialog), min width 320. The default button uses the
accent style (`tokens.components.button.accent`).

### 4.9 Lock overlay

Covers the body and status bar (rows 2–3, not the title bar), background `bg`. Centred Column(14):
lock glyph U+E72E size 40 red; Display `Locked` 40 (centred); note Text 14 muted centred
`The newsroom is locked. Unlock with Windows Hello or your Windows PIN.` (macOS/Linux wording in
en.json `lock.note.*`); primary button **Unlock** with U+E785, centred.

- `Lock()`: shows the overlay and hides the workspace (sidebar and status bar remain under the
  overlay).
- `Unlock()`: if the system authenticator is not available: toast **Windows Hello is not set up** /
  `Set up a PIN or Windows Hello in Windows Settings › Accounts › Sign-in options. The lock is turned
  off until then.` (Warning), set `lock` = `off`, and unlock. Otherwise ask the OS
  (`Unlock Red String News` as the reason); only on success hide the overlay and show the workspace.
  Errors → Fail, stay locked.
- macOS: LocalAuthentication `deviceOwnerAuthentication` (Touch ID or password). Linux: PAM
  (`/etc/pam.d/redstringnews`, else `login`) checks the current user's own password.

### 4.10 Navigation, redraw and live refresh

- `Go(name)`: set section; Archive also clears the selected case; forget the page scroll; redraw.
- `OpenCase(id)`: Archive if the case is Published, else Case files; select it; forget scroll; redraw.
- `Draw()`: remember the page's vertical scroll offset, rebuild the rail and the current page, then
  restore the offset once the new page is laid out (instantly, no animation). Navigation resets it.
- `live`: a page may register a refresher for its moving parts (Desk live run, Research log trace,
  Models hero/downloads/bench/console). It runs after every Report, when work ends, and on engine
  changes.
- Engine changes (`models.Changed`, from any thread) are coalesced: at most one pending refresh; it
  runs 80 ms later on the UI thread and redraws the engine card then calls `live`.

### 4.11 Keyboard

- Tab / Shift+Tab move through controls in visual order; Enter/Space activate buttons and tiles.
- Search boxes submit on Enter. Feed address box adds on Enter. Picture search runs on Enter.
- Dialogs: Enter = default button, Escape = close button.
- Board: see 9.4; F11 and Escape for full screen, see 9.2. Combo boxes open with Alt+Down / Space;
  arrows change selection.

### 4.12 Lock behaviour summary

Lock shows at startup when setting `lock` = `on` (Unlock is asked on first activation), when hiding
to the tray with the lock on, and from **Lock now**. Showing from the tray while locked asks to unlock.

### 4.13 Notification area / menu bar / tray

Settings: `tray-minimize` (default on: anything but `off`), `tray-close` (default off: only `on`).

- **Minimizing** the window (when `tray-minimize` is on) hides it to the tray.
- **Closing** the window hides it to the tray when `tray-close` is on; otherwise the app quits.
- **Hide to tray**: add the tray icon, hide the window, lock if the lock is on. The first time ever
  (setting `tray-hint` != `shown`): set `tray-hint` = `shown` and send the notification
  **Still running** / `Red String News is in the notification area. Click its icon to open it;
  right-click to quit.` (Informational).
- Tray icon tooltip: `Red String News`, or while work runs `Red String News — {status}`; at most 127
  characters (cut to 126 + `…`). Updated on every Report.
- Left click on the icon, or click on a notification → show the window (restore if minimized, bring
  to front), remove the tray icon, and if locked start Unlock.
- Right click / context menu: **Open Red String News** (default, bold), **Stop what is running** (only
  while work runs; cancels it), separator, **Quit** (really quits even if closing normally hides).
- While hidden, every toast is also sent as a system notification: title cut to 63 characters, message
  cut to 255 (cut to max−1 + `…`). Severity → info/warning/error icon; Success uses the app icon.
- If the shell restarts (Explorer / status notifier host), re-add the icon.
- macOS: an `NSStatusItem` (menu bar extra) with the app's template icon. Because a menu bar extra
  opens its menu on click, show the menu on click: **Open Red String News**, **Stop what is running**,
  separator, **Quit**. "Hide to tray" = hide all windows and set the activation policy to accessory
  (no Dock icon); "show" = regular policy, activate, show the window. Notifications via
  UNUserNotificationCenter.
- Linux: StatusNotifierItem (D-Bus `org.kde.StatusNotifierItem`, with a `com.canonical.dbusmenu`
  menu); Activate (left click) = show, menu as above, tooltip as above. Notifications via
  `org.freedesktop.Notifications`. If no StatusNotifierWatcher is present, minimizing and closing
  behave normally (never hide a window that cannot be brought back).

### 4.14 Background timer

Every 30 minutes, if no work is running and setting `automatic` = `yes`, run as Work:
`Wire.Refresh(desk, Report, ct)` → report `{n} new articles` (note: no full stop, unlike the button);
then if `commission` = `yes`, `Discovery.Sweep(desk, models, Report, ct)`; then if the Desk or
Research log is showing, redraw.

### 4.15 Closing

On window close (when actually quitting): mark closing; stop the timer; unsubscribe from engine
events; cancel running work, every download, and any bench run; stop the model runtime; if no work
is running, dispose models and the desk now, else dispose them when the running work ends. After
closing starts, no toasts, reports or redraws happen.

---

## 5. Desk

Section `Desk`. Data: `desk.Articles()`, `desk.Cases()`, `Index.Leads(articles)`.

```
Sheet
+-- Banner (darkroom.png, min height 220) ----------------------------------------------+
| ASSIGNMENT DESK                                                                         |
| FOLLOW THE STRING                                                                       |
| 12 leads across 9 publishers. 2 drafts waiting on you.                                  |
| [+ New investigation] [⟳ Refresh wire]                                                  |
+-----------------------------------------------------------------------------------------+
+-- main (*) -------------------------------------+  +-- side (350) ---------------------+
| Cross-source leads                          12  |  | [Live run card, only while running]|
| ------------------------------------------------|  | Review queue                    02 |
| [Lead card]                                     |  | [Case tile] ...                    |
| [Lead card]                                     |  | Recently published                 |
+-------------------------------------------------+  | [Case tile] ...                    |
                                                     | [Remove sample case]               |
                                                     +------------------------------------+
```

**Banner** (`darkroom.png`, min height 220), content Column(10):
- Label `Assignment desk` (red) → `ASSIGNMENT DESK`.
- Display `Follow the string` size 46.
- Intro Text 15 `soft`, max width 480, left-aligned:
  - no articles: `Pull in the wire, find what the headlines share, and build the case.`
  - else `{Plural(leads, "lead")} across {Plural(distinct publisher domains, "publisher")}.
    {Plural(cases in Review, "draft")} waiting on you.` e.g. `12 leads across 9 publishers. 1 draft
    waiting on you.`
- Row(8): Job **New investigation** (primary, U+E710) → Section 6; Job **Refresh wire** (U+E72C).

**Refresh** (`Refresh(ct)`): `Wire.Refresh(desk, Report, ct)` → report `1 new article.` or
`{n} new articles.`; redraw if Desk or Source wire is showing.

**Main column** Column(12): SectionTitle `Cross-source leads` with Count(leads).
- No leads and no articles → Empty(U+E71B, `No coverage yet`, `Refresh the wire to pull today's
  stories, or open the fictional Northbrook sample to look around.`, [Job **Refresh wire** primary],
  [**Load sample case**]).
- No leads but articles → Empty(U+E71B, `No leads yet`, `Nothing on the wire overlaps across
  publishers. More coverage will surface leads.`, [Job **Refresh wire** primary]).
- Else one Lead card per lead (in core order). `strongest` = first lead's score.

**Lead card** = Card(Column(10)):
1. Split: left Flow(6) of amber Chips with up to 4 distinct publisher domains; right Row(8) of
   Label `{n} stories` and a progress bar (width 90, value = 100 × score / strongest, accessible
   name `Lead strength`).
2. Head(first story's title, 20), max 3 lines.
3. Column(3): for the 2nd and 3rd stories, Text `— {title}` 13 muted, 1 line.
4. Split: Text `Shared: {anchor words joined by ", "}` 13 soft (anchor's spaces → `, `); Job
   **Investigate** (U+E721) → `Investigate(lead.Anchor)` (Section 6).

**Side column** Column(22):
1. **Live run** (only while work runs): Spine(yarn) of Column(10): Row(8) of Dot(red) + Label
   `Live run` red; then Column(4) of the last 8 activity lines, each Text 12.5 soft in Mono, max 2
   lines; if none yet, Text `Warming up…` 13 muted. Refreshes live.
2. Column(8): SectionTitle `Review queue` + Count(review cases); up to 6 Case tiles; if none, Text
   `Finished drafts land here for review.` 14 muted.
3. If any Published: Column(8): SectionTitle `Recently published` (no count) + up to 3 Case tiles.
4. If any case's model equals the sample's model marker: Act **Remove sample case** → confirm
   **Remove the Northbrook sample?** / `The sample case and its fictional sources are deleted. Nothing
   else changes.` / **Remove** → `Sample.Remove(desk)`; redraw.

**Case tile** (also used in Case files list): Tile with Column(5):
- Split: Label `RSN-{id:000}` amber; Label Ago(date).
- Head(title, 16), max 3 lines.
- Text 12.5 muted: Review → `{FactCheck}% verified · {checks done}/{7} checks` (checks done = number
  of set bits in the checklist mask); otherwise the status word (`Published`, `Shelved`).
- Progress bar value FactCheck (0–100), margin top 4, track `edge`, accessible name `Claims verified`.
- Accessible name = title. Click → OpenCase. When this is the selected case **and** the Case files
  section is showing: rest/hover `#2B1B17`, border `yarn`.

**Load sample case** → `Sample.Load(desk)` returns the case id → OpenCase(id); toast **Sample
loaded** / `Northbrook is fictional. Remove it from the desk any time.`

---

## 6. New investigation dialog

Opened by Job **New investigation**, so the work model is already running while the dialog is open
(spinner and Cancel are visible; Cancel closes the dialog).

- Title **New investigation**. Content Column(10):
  - Multi-line text box (Enter inserts a new line), header `What are you looking into?`, placeholder
    `A topic, organization or event covered on the wire`, min height 96, min width 420, wraps.
  - Match line, Text 13 muted, updates on every keystroke:
    - blank → empty;
    - `n = Index.Search(articles, text, 50).Length`; 0 → `Nothing on the wire matches yet. The
      investigation starts on the web and in public records.`; else `{n}{+ if n == 50} stories on the
      wire match, and the investigation also searches the web and public records.`
- Primary **Investigate** (default, disabled while blank); close **Cancel**.
- Investigate → `Investigate(text)`. Cancel/close → report `Ready`.

`Investigate(topic)`:
1. Blank → error `Enter an investigation brief.`
2. Model file missing → error `Choose a model on the Models page first.`
3. Report `Opening investigation: {topic trimmed}`.
4. `new Investigator(desk, models).Investigate(topic, model, Report, ct)` → case id.
5. Report `Draft ready for review.`; redraw if Desk or Research log is showing, else redraw the rail.
6. Toast **Draft ready for review** / `{draft title}` (Success) with action **Open case** (closes the
   toast, opens the case). Stays until closed (has an action).

---

## 7. Source wire

Section `Source wire`. Page state kept while the app runs: the tab, query, publisher, shown limit
(30), the add box's text and open lookup, and the first-run answers and proposal.

```
SOURCE WIRE                                                    [Settings] [⟳ Refresh wire]
31 sources you follow · 18 research sources built in
 Stories    Sources
(Stories tab, below, or Sources tab, sources.md §5)
```

- PageTitle `Source wire`, subtitle `{n} source(s) you follow · 18 research sources built in` (n =
  followed rows that are not documents), actions Act **Settings** (the settings dialog, below) and
  Job **Refresh wire** (primary, U+E72C).
- A tab bar `Stories` | `Sources`. The first time the page shows while the app runs, it opens on
  `Sources` when setting `sources-setup` is not `done`, else on `Stories`.
- **Sources tab**: `sources.md` §5 (the add box, the first-run proposal, your sources, the research
  sources).
- **Stories tab** Column(12): Text `{stories:N0} stories from {publishers} publishers` 13 muted;
  Split(search box, publisher combo); then the list.
- Search box: placeholder `Search headlines and text`, magnifier query button, accessible name
  `Search the wire`. Every text change: set query, reset limit to 30, refill the list (no redraw).
- Publisher combo (min width 210, accessible name `Publisher`): `All publishers`, then
  `{domain} ({count})` for each publisher, most stories first. Change → set publisher, limit 30, refill.
- List Column(8): `Index.Search(scope, query, limit + 1)` where scope is all articles or that
  publisher's; show the first `limit` as Story cards; if more exist, Act **Show more** (limit += 30,
  refill). If none found: no articles at all → Empty(U+E789, `The wire is quiet`, `Refresh your feeds
  to pull in the first stories.`, [Job **Refresh wire** primary]); else Text `No stories match.` 14
  muted.

**Story card** = Card(padding 14) of Column(6):
1. Split: Label(domain, amber); Label(Ago(date)).
2. Head(title, 18), max 3 lines.
3. If body: Text(first 420 characters of body, 13.5, muted), max 2 lines.
4. Row(8): Job **Investigate** (U+E721) → Investigate(title); Act **Open source** (U+E8A7) → open URL;
   IconButton U+E723 `Attach image, video or audio evidence` → Work(Attach) (9.11).
5. If exhibits are attached to this article: the media controls (9.11).

**Settings dialog** `Wire settings` (primary button **Done**, no close button, up to 760 wide;
closing it redraws the page) of Column(20): the three parts below (the feeds list and "Add one
story" of earlier versions are now the Sources tab and its add box).

1. **While the app is open** Column(10): SectionTitle `While the app is open`;
   toggle `Refresh every 30 minutes` (setting `automatic` yes/no); toggle `Grade leads and commission
   up to one case a day` (setting `commission` yes/no). Turning automatic off also turns commission
   off; turning commission on also turns automatic on. Both show the default `On`/`Off` state text.
   Then the tray settings Column(6): toggle `Minimizing hides the newsroom in the notification area`
   (`tray-minimize` on/off), toggle `Closing keeps it running there too` (`tray-close` on/off), Text 12
   muted `Work keeps going while it is hidden. Click the icon to bring it back; right-click it to quit.
   With the lock on, hiding locks it.`
3. **Newsroom memory** Column(10):
   - SectionTitle `Newsroom memory`; Text 13 muted (memorySettings.body).
   - Flow(18) of five stats; each Column(0) of number (Text 20 ink, N0) and Label 11.5 muted:
     `sources`, `passages`, `indexed for meaning`, `facts on file`, `parties` (from `desk.Holdings()`).
   - Flow(8): Act **Open the memory** (primary, U+E8F1) → Go(Memory); Job **Index for search**
     (U+E721; primary when passages > indexed) → `desk.Vectors.CatchUp(Report, ct)` → report
     `Search index is up to date.` (0) or `Indexed {n} passages and facts.`; redraw; Job **Read the wire
     for facts** (U+E8F1) → model required (`Choose a model on the Models page first.`) →
     `new Investigator(desk, models).ReadWire(25, model, Report, ct)` → report `Read {n} reports. Facts
     on file: {facts}.`; redraw.
   - Text 12 muted `Indexing uses a small local model (about 36 MB), downloaded the first time. Reading
     for facts uses the investigation model on up to 25 unread reports at a time.`
2. **Web research and public records** Column(10):
   - SectionTitle; Text 13 muted (research.body).
   - Combo, header `How far investigators dig`, full width: `6 · quick`, `12 · standard`,
     `20 · thorough`, `30 · exhaustive`; selected from setting `research-steps` (default 12; unknown
     values select the first). Change → set `research-steps` to 6/12/20/30.
   - Label `Optional upgrades` (soft, 12).
   - Three key fields (below).
**Key field** (`KeyField(setting, header, placeholder, help, secret)`): Column(4) of Split(gap 8) of
[the box] and [actions, bottom-aligned], then Text(help, 12, muted).
- Secret → password box (masked); its placeholder is `Saved` when a value is stored, else the given
  placeholder. Non-secret → text box whose placeholder is the stored value when one is stored.
- Actions: nothing stored → Act **Save**; stored → Row(8) of **Replace** and **Remove**.
- Save/Replace: store the trimmed text (may be empty), clear the box, apply, redraw, report
  `{header} saved.` or `{header} cleared.` Remove: store empty, apply, redraw (no report).
- Apply: for `sec-contact` set `Research.SecContact`.

| Setting | Header | Placeholder | Help | Secret |
|---|---|---|---|---|
| `brave-key` | Brave Search API key | Uses DuckDuckGo without one | Steadier web search when DuckDuckGo asks for a human check. | yes |
| `data-gov-key` | api.data.gov key | Uses the shared demo key without one | Free from api.data.gov. Lifts the shared limit of about 30 lookups an hour on campaign finance, court opinions, Congress and federal dockets. | yes |
| `sec-contact` | Contact for SEC downloads | Reads filings from the Internet Archive without one | SEC.gov serves filing documents only to programs that give a name and email address. It is sent to sec.gov and nowhere else. | no |

---

## 8. Memory

Section `Memory`. Page state: tab (`search`), query, mode (`everything`), sort (`best`), narrow
filters, limit (40), picked hit, open party, party fact filter (`all`), chosen items, open collection,
export format (`pack`) and options.

If a party is open (and still exists) the page is the **party file** (8.9). Otherwise:

- Sheet: PageTitle `Memory`, subtitle `Everything the newsroom has kept: sources, passages, facts and
  the parties in them. Search it, read it, and take out what you need, always with its citations.`,
  action Act **Bring in files** (primary, U+E8B5) → 8.14.
- Tabs (no icons): **Search**, **Collections**, **Safekeeping**, **Packs** (8.14). Changing tab redraws.
- Body by tab.

### 8.1 Search tab layout

```
[Search by words or meaning: a name, a phrase, an idea  (q)]        [👁 Watch this search]
[  1,234   ][  456   ][ 2,345  ][  789   ][  321   ]      <- mode tiles (Flow 8)
[ EVERYTHING][SOURCES][PASSAGES][ FACTS ][PARTIES ]
[tray card: ☑ 3 chosen        [Add to collection v][Add to case v][Take out][Clear]]  (if any chosen)
+-- main (*) ----------------------------------+  +-- side (430) ---------------------------+
| filters Flow(10)                             |  | Reading pane (when a hit is open)       |
| year chart card                              |  |   or                                    |
| results Column(8)                            |  | Back in play + Watched searches         |
+----------------------------------------------+  +-----------------------------------------+
```

Column(14) of: head, mode tiles, tray (if anything chosen), MainSide(list, side, 430, sideFirst =
a hit is open). `list` = Column(12) of filters, year chart, results.

- **Head**: Split(gap 8) of search box (placeholder `Search by words or meaning: a name, a phrase, an
  idea`, accessible name `Search the memory`, magnifier) and Act **Watch this search** (U+E7B3).
  Submitting (Enter or magnifier) → RunMemorySearch(text). The query is not run while typing.
- **Watch this search**: empty query → toast **Search for something first** / `A watch tells you when
  new sources match a search.` (Informational). Else `desk.AddWatch(query)`; toast **Watching** /
  `New sources that match “{query}” will be counted here.`; redraw.
- **Mode tiles** Flow(8): Everything, Sources, Passages, Facts, Parties. Each Tile (min width 124,
  left-aligned) of Column(0): number Text 20 (`ink` when on, else `soft`, N0) and Label 11.5 (`red`
  when on, else muted). Counts: sources, passages, facts, parties from `desk.Holdings()`; Everything =
  sources + facts + parties. On: rest `#2B1B17`, hover `#33201B`, border `#6A2A25`. Accessible name
  `{label}: {n}`. Click → mode = key, close the reading pane, limit 40, redraw.
- **RunMemorySearch(text)**: query = trimmed text; close pane; limit 40. If query non-empty, differs
  from the last vector query, `desk.CanSearchVectors` and something is indexed: `desk.Vectors.Query`
  with a 10 s timeout (failures ignored → words only). If mode is Everything and query empty, sort
  = best. Redraw.
- **Results**: `desk.Search(query, vector-if-current, mode, narrow, 400)`, then sorted: best = as
  returned; newest = by date descending; oldest = dated ascending then undated. Dates parse as ISO,
  else a leading 4-digit year means 1 January of that year.
  - None → if no sources at all: Empty(U+E8F1, `Nothing kept yet`, `Sources arrive from the wire, from
    investigations, and from your own files. Bring in documents, notes, recordings or scans to
    start.`, [**Bring in files** primary]); else Empty(U+E721, `No matches`, filters set ? `Nothing
    matches with these filters. Try clearing them.` : `Try other words, or search by meaning with a
    whole phrase.`, [**Clear filters**]).
  - First `limit` hits as hit rows; if more, Act `Show more ({remaining} more)` (limit += 40).
  - If hits exist, a query is set and not everything is indexed: Text 12 muted `{n:N0} passages are
    not indexed for meaning yet, so they match by words only. Indexing runs in the background.`
- **Quiet indexing**: whenever the tab is drawn, if passages > indexed, no work is running and setting
  `auto-index` != `off`: once at a time, wait 1.5 s, then (if still idle) `desk.Vectors.CatchUp` with
  a cap of 600, ignoring errors and reporting nothing.

### 8.2 Filters

Flow(10), each combo min width 130; any change sets the filter, closes the pane and redraws.

| Accessible name | Items |
|---|---|
| Kind of source | `All kinds`, then `News and wire`, `Web pages`, `Reference`, `Public records`, `Documents`, `Research papers`, `Your files` |
| Year | `Any year`, then each distinct year (> 1800) of article dates, newest first (plus the chosen year if missing) |
| Case | `Any case`, then `RSN-{id:000} {Clip(title, 34)}` for every case |
| Order | `Best match`, `Newest first`, `Oldest first` |

Then checkbox `Checked facts and records only` (narrow.Trusted), checkbox `Include confidential`
(narrow.Confidential); if any filter differs from default, Act **Clear filters**.

### 8.3 Year chart

Shown only if at least 2 distinct years exist. Facts mode counts facts by `SourceKinds.Year(fact
date)`; other modes count articles by publish year; years kept in (1800, current year + 1].
Range: from max(min year, max year − 29) to max year (≤ 30 bars).

Card(padding 12) of Column(6):
1. Split: Label `Facts by the year they happened` / `Sources by the year they were published`; Label
   `Showing {year} · select it again to clear` (red) when a year is chosen, else `Select a year to
   narrow` (muted).
2. Bars: height 64, one equal column per year, 3 apart. Each bar is a transparent button (no border,
   hover background `#262019`, disabled when the count is 0) containing a bottom-aligned bar: height 2
   if 0, else max(4, 54 × n / peak); colour red if it is the chosen year, `edge` if 0, else `#7A5A40`;
   radius [2, 2, 0, 0]. Tooltip and accessible name `{year}: {n} facts|sources`. Click toggles the
   year filter, closes the pane, redraws.
3. Axis: Split of Label(first year), Label(last year).

### 8.4 Hit row

Grid: [checkbox (top-aligned, margin top 12, no min width)] [Tile].
- Kind chip: Party red, Fact blue, Passage soft, Source green. Plus a filled amber `Confidential`
  chip if the hit's source is confidential.
- Tile content Column(4): Row(6) chips; Text(title, 15) max 2 lines; if text: Text 13 soft max 3
  lines (facts shown as `“{text}”`); meta line Text 12 muted 1 line: domain · Ago(date) · kind label
  singular (sources only; label with trailing `s` removed, e.g. `Web page`).
- Open hit: rest `#2B1B17`, border `#6A2A25` (hover stays default `raised`).
- Checkbox (accessible name `Choose {title}`) adds/removes (kind, id) from the chosen list and redraws.
- Click: party → open the party file (fact filter `all`, scroll top); other kinds → open in the
  reading pane. Redraw.

### 8.5 Chosen tray

Card(padding 12) Split of [Row(10): glyph U+E73A 16 red, Text `{n} chosen` 14] and Flow(8):
- Drop-down **Add to collection**: one item per collection `{name} ({count})` → AddChosen; a
  separator if any; **New collection…** → ask name (8.11 AskText, default text = query) → create and
  AddChosen.
  - AddChosen: `desk.AddToCollection(id, chosen)` → n; clear chosen; toast **Added** / `{n} new
    item(s) in “{name}”.` with action **Open** (Collections tab, that collection); redraw.
- Drop-down **Add to case** (disabled if no unpublished cases): `RSN-{id:000} {Clip(title, 48)}` →
  sources of the chosen items (sources; passages → their article; facts → their source; parties →
  sources of their facts; distinct) → `desk.AddCaseSources(id, sources)` → toast **Added to the
  case** / `{n} sources are now part of RSN-{id:000}. Its connections use them the next time they are
  worked out.` with action **Open case**.
- Act **Take out** (primary, U+EDE1) → export dialog (8.12) titled with the query or `From the
  memory`, for the chosen items.
- Act **Clear** → clear chosen, redraw.

### 8.6 Side column when nothing is open

Column(14):
1. **Back in play**: Column(8): SectionTitle `Back in play`; Text 12.5 muted `Facts in sources no case
   uses yet, about parties in your open cases.`; if none: Text 13 soft `Nothing new right now. This
   fills in as the wire and your files bring in material about the people and organizations in your
   cases.`; else up to 5 (`desk.Resurfaced(5)`) Cards(padding 12) of Column(6): Label
   `RSN-{id:000} · {Clip(title, 40)}` red; Text(sentence, 14); Text `“{quote}”` 12.5 soft max 3 lines;
   Text(domain, 12, muted); Flow(6): Act **Add to case** → `desk.AddCaseSources(case, [source])`, toast
   **Added to the case** / `The source is now part of RSN-{id:000}.`, redraw; Act **Read it** → open
   that fact in the pane.
2. **Watched searches**: Column(8): SectionTitle `Watched searches`; none → Text 13 soft `Search for a
   name or idea and choose “Watch this search”. New sources that match are counted here.`; each watch:
   Split(gap 6) of Tile [Split: Text(query, 14) 1 line; `{n} new` filled red chip or Label `nothing
   new`] (accessible name `{query}: {n} new`; click → `desk.SeenWatch(id)` then run that search) and
   IconButton U+E711 `Stop watching {query}` → `desk.DropWatch(id)`, redraw.

### 8.7 Reading pane

Card(padding 18) of Column(12). If the hit's source no longer exists: Card of Split(Text `That is no
longer on file.` 14 soft, close button).

1. Split: Row(6) of kind chip and a muted chip of the source kind (singular); IconButton U+E711
   `Close` (closes the pane).
2. Head(title, 22), selectable.
3. Text 12.5 muted: `{domain} · {Ago(date) or "undated"}` + ` · {origin}` when `desk.OriginOf` has one.
4. Matched text: if (hit text is more than 20 characters longer than the title, or it is a fact) and
   (kind is passage/fact, or a source with a query): Spine(blue for facts, amber otherwise) of the
   hit text (facts quoted `“…”`) 14 ink selectable. Otherwise the body (first 900 characters + `…` when
   longer) 13.5 soft selectable.
5. Column(6): Label `Facts from this source · {n}`; up to 8 compact fact lines; none → Text `None read
   yet.` 13 muted.
6. If cases use the source: Flow(6) of Label `Used in` and Act `RSN-{id:000}` per case → OpenCase.
7. If kept copies: Column(4): Label `Kept copies`; up to 3 rows: Split of Text 12.5 soft `{Ago(taken)}
   · SHA-256 {first 12 hex}…` + ` · archived` if archived, and Row(4): IconButton U+E8A7 `Open the kept
   copy` (opens the local file), IconButton U+E774 `Open the archived copy` (only if archived).
8. Flow(8) of actions:
   - Drop-down **Add to collection**: collection names (plain) → `desk.AddToCollection(id, [hit])`,
     toast **Added** / `In “{name}”.`; separator; **New collection…** → name → create, add, same toast.
   - `file:` URL → Act **Open file** (U+E8E5); else Act **Open original** (U+E8A7).
   - If http(s): Job **Keep a copy now** (U+E74E) → `Snapshots.Keep(desk, article, ct)` → report
     `Nothing to keep.` or `Kept a copy, SHA-256 {12 hex}….`; redraw.
   - Job **Read for facts** (U+E8D2): model required → `models.Ready` → `Facts.Read(desk, models,
     article, model, ct)` → report `No new facts in this source.` or `{n} new facts on file.`; redraw.
   - Act **Add a fact** (U+E710) → 8.8 Add dialog.
9. Toggle, header `Confidential`, state text on: `Never sent to search or shared in exports`, off:
   `Not marked` → `desk.SetConfidential(id, on)`; redraw.
10. Act **Forget this source** (U+E74D) → confirm **Forget this source?** / `“{title}”, its passages,
    its {n} facts and its kept copies are removed from the memory. Cases that cite it keep their
    quotations. This cannot be undone.` / **Forget** → delete kept copy files, `desk.Forget(id)`, close
    pane, redraw.

### 8.8 Fact line and fact dialogs

**Fact line** (`FactLine(f, compact)`): status → (colour, word): accepted → green `Checked`; record →
blue `Record`; editor's own → green `Yours`; else amber `Read by model`.
Column(4): Split of Text(sentence, 14) selectable and Chip(word, colour); Text `“{quote}”` 12.5 soft
selectable, max 2 lines (compact) or 6.
Not compact: plus Flow(6) actions and the whole thing in a Spine(colour):
- **Checked** (U+E73E, only if not accepted/record) → `desk.JudgeFact(id, true)`; redraw.
- **Edit** (U+E70F) → Edit dialog.
- **Wrong** (U+E711) → confirm **Mark this fact wrong?** / `It leaves the party file, searches, exports
  and connections. The source stays.` / **Mark wrong** → `desk.JudgeFact(id, false)`; redraw.
- Act `{source domain}` (U+E8A5) → leave the party file, Search tab, open this fact in the pane.
- Checkbox **Choose** → add/remove from chosen (no redraw).

**Dialog helper**: title, content in a scroller (max height 560), primary, close **Cancel**, default
primary. **AskText(title, header, text)**: text box (header, prefilled, min width 360, focused with all
text selected), primary **Save** → trimmed text, or empty if cancelled.

**Correct this fact** (Edit): Column(10): Text `{subject name} …` 15; combo `Relation` (relation
phrases, see en.json `relation.*`, in that order); text box `Whom or what` (target); combo `Which is
a` (person, organization, place, thing, event, amount, text; default the object's kind, `text` if no
object); text box `When (YYYY, YYYY-MM or YYYY-MM-DD)` placeholder `Leave empty when unknown`; Text 12
muted `The quotation stays as the source wrote it. Your correction is marked checked.`; Spine(blue) of
`“{quote}”` 12.5 soft. Primary **Save** → `desk.EditFact(id, relation key, target trimmed, object kind,
Facts.Day(date))`; redraw.

**Add a fact**: Column(10): Text `From “{title}”` 13 muted; Split(text box `Who or what` placeholder
`As the source names them`, combo `Which is a` (person, organization, place, thing, event; default
person)); combo `Relation` (default first); Split(text box `Whom or what`, combo `Which is a` (object
kinds; default organization)); text box `When it happened` placeholder `YYYY, YYYY-MM or YYYY-MM-DD;
empty if unknown`; multi-line box `The sentence in the source that says so` (min height 80); Text 12
muted `Paste the words as they appear. A fact is only kept when the source contains its quotation.`
Primary **Add** → `desk.AddEditorFact(...)` → toast **Fact added** / `It is on file, marked as yours.`;
redraw; errors → Fail.

### 8.9 Party file

Sheet of: top bar, header, names, MainSide(facts, side, 360).

- **Top**: Split of Act **Memory** (U+E72B; back to search) and Flow(8): Act **Take out** (primary,
  U+EDE1 → export dialog titled with the party name, item (party, id)), Act **Merge with…** (U+E8C1).
- **Header** Row(18): face (88×88 circle, 1px `edge` border): a picture of anyone with the same name
  key on any case board (cover, accessible name `Picture of {name}`, tooltip = credit), else initials
  (Display 30 soft, centred) on `raised`. Then Column(4): Label(kind, red); Display(name, 34)
  selectable; Text 13.5 muted `{facts} facts from {n} source(s) · {records} from records · {checked}
  checked · {cases} case(s)` (singular `source`/`case` when exactly 1).
- **Names on file** Column(6): SectionTitle; Flow(6) of aliases: the party's own name key as a filled
  ink chip; every other alias as a button (padding `[8, 3, 8, 4]`) of Row(6): Text(alias, 13) and glyph
  U+E8C6 11 muted; accessible name `Split {alias} off into its own party`; tooltip `Not the same party?
  Split this name off.` → confirm **Split “{alias}” off?** / `“{alias}” becomes a party of its own.
  Facts whose quotation uses that name, and not “{name}”, go with it.` / **Split** → `desk.Split(id,
  alias)` → toast **Split** / `“{alias}” is now its own party.` with action **Open it**; redraw. If more
  than one alias: Text 12 muted `Names were merged because they look like the same party. Select one
  that is not, to split it off.`
- **What is on file** Column(10): SectionTitle with trailing Flow(6) of toggle buttons `All · {n}`,
  `From records · {n}`, `Checked · {n}`, `Read by model · {n}` (on = current filter). If anything is
  chosen, the chosen tray is inserted right under the title. Facts (self-referencing ones excluded)
  grouped by relation family, groups ordered by size descending; each group: Label 11.5 soft
  `{family name} · {n}`, then fact lines (dated first, by date ascending; undated last). Family names
  in en.json `party.family.*`. None → Text `Nothing under this filter.` 13 muted.
- **Side** Column(16):
  - Cases: Column(6): SectionTitle `Cases`; Tile per case using these sources: Column(2) of Label
    `RSN-{id:000} · {status}` and Text(title, 14) max 2 lines → OpenCase; none → Text `No case uses
    these sources yet.` 13 muted.
  - Not checked yet: Column(8): SectionTitle `Not checked yet`; Text 12.5 muted `Public records that
    have not been searched for this name. Each lookup is kept in the memory.`; for each register that
    suits the party (people: donations, filings, sanctions, offshore; organizations: all eight), skip
    if setting `looked:{tool}:{partyId}` is set or a source's host equals or ends with `.{host}`; else
    Split of Text(what, 13.5, soft) and Job **Look up** → `Investigator.Lookup(tool, name, Report, ct)`;
    set `looked:{tool}:{id}` = today `yyyy-MM-dd`; report the first non-empty result line or `Done.`;
    redraw. If none open: Text `Every register suited to this party has been searched.` 13 soft.

**Merge parties** dialog: suggest box, header `The same party as {name}, under another name`,
placeholder `Type a name`, min width 380; as the user types, suggestions `{name} ({kind}, {facts}
facts)` from `desk.Parties(text, 8)` excluding this party; choosing one selects it. Text 12.5 muted
`Their facts and names join this party file. If it turns out wrong, split the name off again.`
Primary **Merge**. Without a chosen suggestion, the best match for the typed text is used; none →
toast **No party by that name** / `Choose one from the suggestions.` (Warning). Else
`desk.Merge(id, other)`; toast **Merged** / `{other} is now part of {name}.`; redraw.

### 8.10 Collections tab

```
+-- nav (250) ------------+  +-- main ---------------------------+ +-- export (360) ----+
| YOUR COLLECTIONS        |  | Title                    [✎][🗑]  | | Take it out as     |
| [Collection   12]       |  | [item card]                       | | ( ) formats ...    |
| [+ New collection]      |  | [item card]                       | | ...                |
| EACH CASE'S SOURCES     |  +-----------------------------------+ +--------------------+
| [RSN-001 Title…   5]    |
+-------------------------+
```

- Chosen collection: positive id = the editor's collection; negative = a case's own (its sources).
  If the chosen one no longer exists → 0; if 0 → the first collection, else the first case.
- Nav Column(6): Label `Your collections`; a tile per collection; Act **New collection** (U+E710) →
  AskText(`New collection`, `Name`) → create, choose it; if cases exist: a spacer of 8, Label `Each
  case's sources`, a tile per case `RSN-{id:000} {Clip(title, 30)}` with its source count.
  - Collection tile: padding `[12, 9, 12, 9]`, Split of Text(name, 14; ink if chosen else soft) 1 line
    and Label(count); accessible name `{name}, {count} items`; chosen: rest `#2B1B17`, border
    `#6A2A25`.
- Nothing at all (no collections, no cases) → just Empty(U+E8F1, `No collections yet`, `Choose things
  on the Search tab, then add them to a collection. Each case also has one of its own, kept in step
  with its sources.`, [**Search the memory** primary]).
- Main Column(10): SectionTitle(title, trailing) + items.
  - Editor's collection: title = name; trailing Row(6): IconButton U+E8AC `Rename collection` →
    AskText(`Rename collection`, `Name`, current) → `desk.RenameCollection`; IconButton U+E74D `Delete
    collection` → confirm **Delete “{title}”?** / `The collection and its notes go. What it points to
    stays in the memory.` / **Delete** → `desk.DeleteCollection`. Items from `desk.Items(id)`: missing
    → Card(12) Split(Text `This item is no longer on file.` 13 muted, Act **Remove**); else item card.
    Empty → Empty(U+E8F1, `Nothing here yet`, `Choose facts, passages, sources or parties on the Search
    tab and add them here.`, [**Search the memory**]).
  - Case collection: title `RSN-{id:000} {title}`; no trailing; items = the case's sources and its
    accepted links (read-only cards); none → Text `This case has no sources yet.` 13 muted.
- **Item card**: Spine(tone) of Split of Column(5) [Label(kind text, tone); Text(title, 15) selectable;
  Text(cite, 12.5, muted) max 2 lines; editable items add a multi-line note box (placeholder `Add a
  note: what to ask, what this proves…`, text in amber, accessible name `Note for {title}`; saved via
  `desk.NoteItem` when focus leaves and the trimmed text changed)] and the tools: editable → Row(4) of
  IconButtons U+E70E `Move up` (disabled for the first), U+E70D `Move down` (disabled for the last),
  U+E8A7 `Open`, U+E711 `Remove from collection`; read-only → IconButton U+E8A7 `Open`.

| Kind | Kind text | Title | Cite | Tone |
|---|---|---|---|---|
| source | source kind singular | title | `{domain} · {Ago(date) or undated}` | green |
| passage | `Passage` | `“{Clip(text with whitespace collapsed, 260)}”` | `{title} · {domain} · passage {n}` | soft |
| fact | `Fact` / `Fact · record` / `Fact · checked` | sentence | `“{Clip(quote, 160)}” · {domain}` | blue |
| party | `Party` | name | `{facts} facts from {sources} sources` | red |
| link | `Possible link` | link title | link detail | amber |

- **Open** (OpenThing): Search tab; party → party file; source/passage/fact → reading pane; link →
  OpenCase(link's case). Then show Memory.
- Layout: Grid [nav 250 | MainSide(main, export panel, 360)], column gap 20. When the grid is
  narrower than 900: nav hidden and a combo **Collection** (header, min width 260) above the grid lists
  every collection and case collection to choose from.

### 8.11 Export panel ("Take it out as")

Card(padding 18) of Column(12):
1. Head `Take it out as` 20.
2. Radio group (2 columns, accessible name `Format`), items `{name} ({extension})`:
   `Evidence pack (.zip)`, `Dossier (.md)`, `Spreadsheet of facts (.csv)`, `Timeline (.csv)`,
   `Citations (.md)`, `Data (.json)`, `Network (.graphml)`. Remembered for the session.
3. Text 12.5 soft: the chosen format's description (en.json `export.format.*.what`).
4. Column(6): Label `Include`; checkboxes `A copy of each source (evidence pack)` (enabled only for
   the pack), `Only checked facts and records`, `Include confidential sources`. Remembered.
5. Counts Text 12.5 muted `{facts} facts, {sources} sources, {parties} parties` + ` · {n} confidential
   left out` when some were left out.
6. Preview box: background `#110F0D`, 1px `edge`, radius 6, padding 12; Mono 12 soft selectable;
   the first 10 lines of the generated output, each cut to 110 characters + `…`.
7. Save button (primary, U+E74E) labelled `Save {format name lower-case} ({extension})`, e.g. `Save
   evidence pack (.zip)`; disabled when nothing would be exported.
8. Text 12 muted `Every fact keeps its exact quotation and a numbered source. Confidential sources stay
   out unless you include them.`

Every change regenerates: `Exports.Gather(desk, title, items, options)` and the matching writer
(`Dossier`, `FactsCsv`, `TimelineCsv`, `Citations`, `Json`, `GraphMl`) for the preview. Errors show
the message in the preview.
Save → file save dialog, suggested name = SafeName(title) (+ ` evidence` for the pack), one file type
`{name}` / `{extension}` → `Exports.Write(desk, bundle, format, path, options)` off the UI thread →
toast **Saved** / `{format name} saved to {path}.` with action **Show** (opens the folder).
SafeName: invalid file-name characters → space, trim; empty → `Red String News`; > 60 → first 60 trimmed.

**Export dialog** (from the tray / party file): title `Take out: {Clip(title, 60)}`, content the panel
in a scroller (max height 620), close **Close**, max width 720. A successful save closes it.

### 8.12 Safekeeping tab

Two equal columns, gap 16 (one column when narrower than 820): left Column(16) of Lock, Encryption,
Confidential sources; right Column(16) of Backup, Copies of cited pages. All cards are Card(Column(10)).

1. **Lock**: SectionTitle `Lock` with Act **Lock now** (U+E72E) → Lock(). Text 13 muted
   (safe.lock.body). Toggle `Ask for Windows Hello when the newsroom opens or comes back from the
   notification area` (on/off text default): turning on when the authenticator is unavailable →
   toast **Windows Hello is not set up** / `Set up a PIN or Windows Hello in Windows Settings ›
   Accounts › Sign-in options first.` (Warning) and switch back off; else set `lock` on/off.
2. **Encryption**: SectionTitle; Text 13 muted (safe.encryption.body); Row(8) of Dot and Text 13.5:
   pending encrypt → amber `Encryption is turned on at the next start.`; pending decrypt → amber
   `Encryption is turned off at the next start.`; encrypted → green `Encrypted for this Windows
   account.`; else muted `Not encrypted by Red String News.`. Button (U+E72E): `Turn encryption off`
   when encrypted, else `Encrypt the newsroom's files` (primary when not encrypted and nothing pending)
   → `Protection.Request(root, !encrypted)` → toast **Set for the next start** / `Close and reopen Red
   String News to finish. The memory cannot be changed while it is open.`; redraw. When something is
   pending, Act **Undo** beside it → `Protection.Cancel(root)`. Text 12 muted `Deleted sources are
   overwritten inside the memory, not just unlinked.`
3. **Confidential sources**: SectionTitle; Text 13 muted `{n:N0} sources are marked confidential. …`
   (safe.confidential.body).
4. **Backup and moving to another PC**: SectionTitle; Text 13 muted; Flow(8):
   - **Back up everything…** (primary, U+E8F7) → save dialog, name `Red String News backup
     {yyyy-MM-dd}`, type `Backup` `.zip` → Work: `Backup.Create(desk, path, Report, ct)` off the UI
     thread; set `last-backup` = now (ISO UTC); report `Backed up {sources:N0} sources, {facts:N0} facts
     and {cases} cases ({Bytes}).`; redraw.
   - **Restore from a backup…** (U+E777) → open dialog `.zip` → `Backup.Inspect(path)` → confirm
     **Restore this backup?** / `Made {Ago(created)}: {sources:N0} sources, {facts:N0} facts, {cases}
     cases. It replaces the memory at the next start. What is here now is moved to a before-restore
     folder, not deleted.` / **Restore at next start** → `Backup.Stage(root, path)` → toast **Ready to
     restore** / `Close and reopen Red String News to finish.`; redraw.
   - Text 12.5: staged → amber `A restore is waiting for the next start.`; else muted `Last backup
     {Ago}.` or `No backup made yet.`
   - If staged: Act **Cancel the restore** → `Backup.Unstage(root)`; redraw.
5. **Copies of cited pages**: SectionTitle; Text 13 muted; toggle `Keep a dated copy of every page a
   story cites` (setting `keep-cited`, default on: anything but `off`).

### 8.13 Bringing in files

Act **Bring in files** (needs no running work; else the busy toast).
Dialog **Bring in files**, primary **Bring in**, close **Cancel**. Column(12):
- Text 13.5 soft (bringIn.body).
- Row(8): Act **Choose files…** (U+E8E5; multi-select of `Imports.Supported` types), Act **Choose a
  folder…** (U+E8B7). Chosen paths accumulate without duplicates.
- List Text 13 muted: `Nothing chosen yet.` or up to 8 file names, one per line, + `\n…and {n} more`.
- Checkbox (checked) `Confidential: never sent to web research, left out of exports unless asked`.
- Text 12 muted (bringIn.formats).

On **Bring in** with paths → Work: `Imports.Bring(desk, paths, confidential, readers, Report, ct)` off
the UI thread → report `Brought in {added} of {total} files.`; set Memory to Search tab, empty query,
mode Sources, close the pane; redraw if on Memory; then the **Brought in** dialog:
- Column(8): Text `{added} added · {notAdded} not added` 14; up to 60 rows Column(1): Row(6) of Dot
  (green added; muted already present; amber failed) and file name Text 13.5 (1 line); the note Text 12
  muted if any.
- If something was added and a model exists: primary **Read them for facts**, close **Later**;
  otherwise primary **Done** only.
- Read them → Work: `models.Ready`, for each added: report `Reading {i} of {n} for facts`,
  `Facts.Read(...)`; report `{n} new facts on file from your files.`; redraw.

Readers per OS (text in scans, PDF pages, recordings): Windows OCR / macOS Vision / Linux Tesseract.
Recording transcription: convert to 16 kHz mono 16-bit PCM WAV, cut into 30-second pieces, skip pieces
whose RMS (every 32nd sample) is below 120, send each to the model with mime `audio/wav`, prefix lines
`[mm:ss] ` from the piece's start. Progress: `Converting the recording`, `Transcribing {i} of {n}`.
Errors: see en.json `readers.*`.

### 8.14 Packs tab

What the connection finder knows (`board.md` §4). Column(18):

1. Split of Text 13.5 soft (`Packs teach the connection finder the shapes of wrongdoing in one field.
   Every pack is data only: patterns, breakers and the questions to ask. Import one a colleague
   shares, or share what this newsroom has learned.`) and Act **Import a pack…** (primary, U+E8B5) →
   folder picker → `desk.ImportPack(folder)` → toast **Pack imported** / `{name} now runs on every
   case.`; a refused pack → error toast **That pack was refused** / the message; redraw.
2. Column(10): SectionTitle `Packs` + Count; per pack of `AllPacks()` a Card(14) Split of Column(3)
   [Head(name, 16); Label 11.5 muted `{id} · version {version} · {author}`; Text 13 soft about, max 3
   lines; Label 11.5 blue `{n} pattern(s) · {n} breaker(s) · {n} lens/lenses · {n} domain(s)`
   (patterns = all patterns of its sets)] and, for a built-in pack, green Chip `Comes with the app`;
   otherwise IconButton U+E74D `Remove {name}` → `RemovePack(id)`; redraw.
3. Column(10): SectionTitle `Learned by this newsroom` + Count(named + learned); Text 13 muted
   (`Shapes taken from connections your editors accepted, and shapes they named. They run on every
   case.`); per named pattern then learned pattern a Card(12) of Column(2) [Text 13.5 its `why`, max 2
   lines; Label 11 muted its `id`]; none → Text 13 muted `Nothing yet. Accept a connection on a case
   and its shape is learned.`; Act **Export as a pack…** (U+EDE1, enabled when there are named
   patterns) → export dialog (named).
4. Column(10): SectionTitle `Harvested schemes` + Count; Text 13 muted (`Schemes read from the public
   record of enforcement: how others were caught, and what gave them away.`); per scheme of
   `HarvestLibrary()` a Card(12) of Column(3) [Head(first template's name, 15); Text 13 soft its
   summary, max 3 lines; Label 11.5 amber `{n} case(s) · {first 4 flags joined by ", "}`]; none → Text
   13 muted: when `FollowsEnforcement()` (`harvest.md` §7.1) `None yet. After each refresh, with a
   model chosen, enforcement press releases on the wire are read for the scheme they describe.`,
   else `None yet. Follow enforcement news and, after each refresh, its press releases are read for
   the scheme they describe. Cases that use such a record teach its scheme too.`; then a Row(8):
   when not `FollowsEnforcement()`, Act **Follow enforcement news** (U+E710; primary when there are
   no schemes) → `n = FollowEnforcement()` → toast **Following enforcement news** / `{n} source(s)
   added to the wire: {the feeds' names joined by ", "}.`; redraw; and Act **Export as a pack…**
   (enabled when there are schemes) → export dialog (harvest).

**Export dialog** `Export as a pack`, primary **Choose a folder…**, close **Cancel**: Column(12) of
text boxes `Pack id (lower case, words joined by -)` (`our-patterns`, or `harvested`), `Name` (`Our
named patterns`, or `Harvested schemes`), `Author`, `About`. Then a folder picker; the pack is
written to `<folder>/<id>` by `ExportPack` or `ExportHarvest` → toast **Pack written** / `{name} is in
{path}.`; a refusal → error toast **The pack could not be written** / the message.

---

## 9. Case files

Section `Case files`. Cases with status other than Published.

- None → Sheet: PageTitle `Case files` / `Drafts in review`; Empty(U+E8B7, `No open cases`,
  `Investigate a lead from the desk, or open the fictional Northbrook sample to see a full board.`,
  [**Open the desk** primary], [**Load sample case**]).
- Otherwise (not a Sheet; fills the workspace):

```
+-- list (270, bg #110E0A) --+-- case view -------------------------------------------------+
| Case files              03 | RSN-004 [REVIEW] [62% VERIFIED] [LEGAL PENDING] [5 CLAIMS..]  |
| [Case tile] (selected)     | TITLE OF THE CASE                                [⇥] [Reopen]|
| [Case tile]                | (pin) Board  (doc) Dossier  (✓) Review  (link) Connections    |
|                            | +-------------------------------------------------------------+|
|                            | |                    tab content                              ||
+----------------------------+-------------------------------------------------------------+
```

- The selected case (or the first) is shown. Left list: scroller with padding `[16, 18, 16, 18]`,
  background `#110E0A`, 1px `edge` right border, Column(8): SectionTitle `Case files` + Count, then
  Case tiles (5).
- Under 940 wide: the list is hidden; if there is more than one case a full-width combo (margin `[24,
  12, 24, 0]`, accessible name `Case`) above the view lists `RSN-{id:000}   {title}` (three spaces);
  choosing opens that case.
- A source id that no longer exists shows as title `Source no longer on the wire`, URL
  `https://unavailable.invalid/`.

### 9.1 Case view

Grid, padding `[24, 18, 24, 18]`, row gap 12: header · tabs · body (fills).

- **Header**: Split of Column(8) [chips Flow(6); Display(title, 32) max 2 lines] and actions Row(8).
  - Chips: `RSN-{id:000}` amber; status filled (Published green, Review red, else muted);
    `{FactCheck}% verified` (≥ 80 green, ≥ 50 amber, else muted); legal (any person flagged → red
    `Legal flagged`; legal clear → `Legal cleared` green if anyone is named else `No one named` muted;
    else amber `Legal pending`); `{claims} claims · {distinct sources} sources` muted; model name muted.
  - Actions: (Archive only) Act **Archive** (U+E72B) back to the grid; IconButton U+EDE1 `Export as
    Markdown` (9.10); if status is not Review: Act **Reopen** → `desk.Transition(id, "Review")`;
    OpenCase.
- **Tabs** (selector bar, margin left −10, icons): **Board** (U+E718), **Dossier** (U+E8A5), **Review**
  (U+E9D5), **Connections** (U+E71B), **Hypotheses** (U+E82F). The chosen tab is remembered across cases for the session.
- **Body**: Board fills; other tabs are in a vertical scroller with padding `[0, 4, 14, 20]` (this is
  the page scroll that is preserved across redraws).

### 9.2 Board: frame and toolbar

- Frame: 6px border `#4A3018`, radius 8. Inside, a scroll/zoom viewer (background `#2A1B0C`,
  horizontal and vertical scroll bars as needed, zoom 0.35–1.6, Ctrl+wheel/pinch zoom) holding the
  canvas: width 1210, height computed (9.5), background the cork texture (9.7) scaled to cover.
- Toolbar floating at bottom-right, margin 14: background `#0D0A07` at alpha 235, 1px `edge` border,
  radius 6, padding 8, Row(6):
  1. Act **Add subject** (U+E710), accessible name `Add a person, place or thing to the board` → 9.9.
  2. Combo (min width 120, accessible name `Show on board`): `Everything`, `Claims`, `Clippings`,
     `Exhibits`, `People`, `Places and things` → matching node kinds (claim, source, exhibit, person,
     subject) stay opacity 1, others 0.25 (`Everything` → all 1). Not persisted.
  3. IconButton U+E71F `Zoom out` (−0.1, clamped).
  4. Zoom text: Label soft, min width 42, centred, `{round(zoom×100)}%` (initial `100%`), updated on
     every view change.
  5. IconButton U+E8A3 `Zoom in` (+0.1, clamped).
  6. IconButton U+E9A6 `Fit board` → Fit.
  7. IconButton U+E777 `Reset layout` → re-run the automatic layout with no saved positions, cover, and
     save an empty layout.
  8. On an open case (Case files, not the Archive): IconButton U+E740 `Full screen (F11)`, or in
     full screen U+E73F `Leave full screen (Esc)` → toggles **full screen**.
- **Fit** (also automatically the first time the viewer has a size): zoom = clamp(viewer width / 1210,
  0.35, `top`), scroll to the top-left, instantly. Later size changes only "cover". `top` is 1.15,
  or 1.6 in full screen, so the cork fills a wide screen.
- **Cover**: canvas height = max(canvas height, viewer height / clamp(viewer width / 1210, 0.35, `top`)),
  so cork always reaches the bottom.
- **Full screen**: the window takes the whole screen (the operating system's full-screen mode) and
  shows only the board: the title bar, the sidebar, the activity bar, the case list, the case's
  header and its tabs are hidden, and the Case files page is the board alone, with its frame and
  toolbar. Leaving puts the window back as it was (maximized stays maximized) and shows everything
  again. F11 enters when the Board tab of an open case is showing, and leaves; Escape leaves. Going
  to another page, another case tab or the Archive leaves full screen first. The mode is not kept
  between runs. The board is built again on entering and leaving, so its zoom starts from Fit.

### 9.3 Board: nodes and their papers

Nodes are created in this order (ids in brackets):
1. one **clipping** per distinct cited source, in claim order [`s{articleId}`], width 278, pin
   `#2A55A8`;
2. one **claim note** per claim [`c{index}`], width 248, pin `#C8302A`; tied to its source;
3. the **open question** sticky if not blank [`q`], width 224, pin `#E8C63A`;
4. one **portrait** per named person (case meta People, in order) [`p{name}`], width 232 if a picture
   exists else 224, pin `#F0EADB`;
5. one portrait per figure that is not a person and not already named [`f{name}`], width 232/224, pin
   `#2A55A8`;
6. one **polaroid** per exhibit whose source is cited [`e{exhibitId}`], width 206, pin `#2F7A3A`; tied
   to its source.

Every node: the paper (with margin top 9 so the pin sits on it) rotated by **tilt** degrees about its
top-centre, a drop shadow (tokens `shadow.boardPaper`), and a pin head (9.6). Tilt =
`(FNV1a(id + "tilt") mod 70) / 10 − 3.5` (−3.5° … +3.4°). FNV1a: h = 2166136261; for each UTF-16 code
unit c: h = (h XOR c) × 16777619 mod 2^32.

Papers (colours are in tokens `color.paper`):

- **Claim note**: bg `#F5E29A`, padding `[18, 18, 16, 14]`, Column(9): Label `Claim {nn}` (#9A2A20);
  claim text in Typewriter bold 15, PaperInk, line height 20, max 6 lines; a stamp right-aligned,
  rotated −5° about its centre: Display 13 letter-spacing 0.06em in the tone, 2px tone border, padding
  `[7, 2, 7, 2]`, opacity 0.85: `Verified` #2F7A3A, `Disputed` #B3261E, else `Unverified` #7A6335.
  Accessible name `Claim {n}, {state}: {text}`.
- **Clipping**: bg `#F1E9D2`, padding 18, Column(7): Label 10 #6B4F2A `{domain}  ·  {first 10 chars
  of date}` (two spaces each side of the dot); Display(title, 21, #1A1612) max 4 lines; 1px rule
  #1A1612 at alpha 90; if body: Serif 12.5 #3B3225, line height 17, max 5 lines. Accessible name
  `Source, {domain}: {title}`.
- **Sticky (open question)**: bg `#F4A8C4`, padding 18, min height 160, Column(8): Label `Open
  question` #7A2450; text Hand bold 20 PaperInk max 6 lines. Accessible name `Open question: {text}`.
- **Portrait with picture**: bg `#F6EFDE`, padding `[10, 10, 10, 12]`, Column(4): photo well 196 tall
  bg `#2A221A`, image cover; if not confirmed, a badge bottom-left (margin 6) bg `#E8C63A` padding
  `[6, 2, 6, 2]` Label 10 #1A1612 `Unconfirmed match`; Row(6) with margin top 6: Label 10 #9A2A20 kind
  name (`Person`, `Organization`, `Place`, `Event`, `Thing`) and, for people, Label 10 `Legal ·
  {legal}` (#2F7A3A cleared, #B3261E flagged, #8A6A1F otherwise); Display(name, 20, PaperInk) max 2;
  role Serif 13 #3B3225 max 2; credit Label 9 #7A6A52 `Photo: {credit · license}` 1 line (if any).
  Accessible name `{Kind}: {name}[, {role}][, legal {legal}], with photo` (or `, with an unconfirmed
  photo`).
- **Portrait without picture**: bg `#1F1A14`, 1px `#3B3225` border, padding 14, Column(5): well 74 tall
  bg `#2A231B` radius 3 with the kind glyph 30 #6E6250 centred (person U+E77B, organization U+E825,
  place U+E707, event U+E787, other U+E7B8); Row(6): Label(kind name, red) and for people Label `Legal
  · {legal}` (green cleared / red flagged / amber); Display(name, 21, ink) max 2; role Text 13 soft max
  3; Label 10 muted `No picture · open to find one`. Accessible name `…, no picture yet`.
- **Polaroid (exhibit)**: bg `#F6EFDE`, padding `[12, 14, 12, 12]`, Column(8): frame 160 tall: the
  image (cover) for .png/.jpg/.jpeg files that exist, else bg `#3A3027` with glyph 34 soft (U+E8D6 for
  .wav, U+E714 otherwise); caption Hand bold 15 PaperInk centred max 2 lines: the description or
  `Awaiting analysis`. Accessible name `Exhibit: {caption}`.

### 9.4 Board: interaction

- **Hover** a node (pointer enters) or **focus** it: every string touching it becomes "hot" (main
  `#FF4A3D` fully opaque; leads their layer colour fully opaque and 1 wider), every other string dims to opacity 0.16. Leaving
  restores all strings.
- **Drag** a node (mouse or touch, translate only): on start, bring it above other papers (z-order
  increments from 10) and set opacity 0.94; while moving, X is clamped to [4, 1210 − width − 4] and Y
  to [4, canvas height − 80]; strings touching it re-hang live; on release opacity 1 and the whole
  layout (every node's X, Y) is saved through `desk.SaveMeta(case, meta with Layout)`.
- **Click/tap** a node (without dragging) → evidence dialog for that node (9.8).
- **Keyboard**: each node has an invisible focusable layer (accessible name = paper's name). Tab moves
  between nodes in creation order. Arrow keys move the focused node 16 in that direction (same clamps)
  and save. Enter/Space opens the evidence dialog.
- Zoom: Ctrl+wheel, pinch, or the toolbar.

### 9.5 Board: automatic layout

```
lanes x = [22, 306, 616, 928]
floor   = [44, 70, 44, 70]
put(node, lane, height): x = lanes[lane] + FNV1a(id) mod 13; y = floor[lane]; floor[lane] += height + 26
```
1. Sources, i = 0…: side[source] = i mod 2; put(source, 1 + i mod 2, 250).
2. Claims in order: lane = 0 if its source's side is 0, else 3; if floor[lane] > floor[3 − lane] + 300
   use 3 − lane; put(claim, lane, 218).
3. Every other node in creation order: lane = the first lane with the lowest floor; height: exhibit 250,
   question 220, node width 232 (pictured portrait) 390, else 270.
4. Saved positions override: X clamped to [4, 1210 − width − 4], Y = max(4, saved Y).
5. Canvas height = max(820, max floor + 120, max node Y + 320) (no nodes: max(820, max floor + 120)).
6. Place every node and pin; hang every string.

### 9.6 Board: strings and pins

- Ties: claim → its source; exhibit → its source; each person/subject → every claim whose `text + " " +
  quote` contains the name (case-insensitive); if none, → the first cited source whose `title + " " +
  body` contains the name.
- **Leads** (`board.md` §1): the subjects on the board are the figures and named people, each by
  `desk.Known(name)` actor id (the first name for an id). For each link of `desk.Links(case)` (not
  dismissed, in that order): its facts' subjects and objects, in order, that are on the board, each
  once; with at least two, one lead from the first to the last (matched to papers by
  `Desk.NameKey`), no duplicates either direction, never to itself. Its colour is its layer's string
  colour (`Layers.Of(facts)`), its width `Layers.Width(confidence)`; dashed unless the link is
  accepted.
- Each string = three quadratic Bézier curves from pin A to pin B with control point at the midpoint
  shifted down by `sag = clamp(0.1 × distance, 10, 46)`:
  shadow black alpha 120, width 4.2, offset (+2, +5); main `#C8302A` alpha 215, width 2.6; fiber
  `#EE857C` alpha 150, width 1.1, offset (−0.4, −0.9). Round caps. Leads: main the layer colour at alpha 230,
  width the lead's width; shadow width + 1; no fiber; unless accepted, main and shadow dashed 4 on / 3
  off (in units of the stroke width), round dash caps.
- Z-order: papers (bottom) < all strings < all pin heads (top).
- Pin centre = (X + width / 2, Y + 9). **Pin head**: 18×18 circle filled with a radial gradient,
  centre and origin at (36%, 30%) of the box, radius 75%: white at 0, the pin colour at 0.38, the pin
  colour × 2/5 (each channel, integer division) at 1.

### 9.7 Board: cork texture

Generated once per process, 1480×1000, then drawn scaled to cover the canvas. Algorithm (must use the
same pseudo-random sequence as .NET `new Random(207)`; see the appendix at the end of this section):

```
grain[w*h] = (NextDouble() - 0.5) * 20        for each pixel in order
repeat 17000 times:
  cx = Next(1480); cy = Next(1000); r = Next(1, 5)
  tone = (Next(3) == 0) ? Next(8, 26) : -Next(8, 40)
  for every pixel within the circle of radius r around (cx, cy), clipped to the image:
      grain += tone * 0.7
for each pixel (x, y):
  dx = (x - 0.42w)/w; dy = (y - 0.36h)/h; light = 1.04 - (dx² + dy²)
  R = clamp((152 + grain) * light, 0, 255) truncated; G = same with 106; B = same with 64; A = 255
```
Base colour #986A40. Recommended: generate once with this algorithm and ship it as
`shared/design/cork.png` so all three apps use the same pixels.

Appendix, .NET seeded Random (Knuth subtractive, "Net5CompatSeedImpl"):
```
MBIG = 2147483647; MSEED = 161803398; seedArray[56]
mj = MSEED - abs(seed); seedArray[55] = mj; mk = 1
for i in 1..54: ii = (21*i) % 55; seedArray[ii] = mk; mk = mj - mk; if mk < 0: mk += MBIG; mj = seedArray[ii]
for k in 1..4: for i in 1..55: seedArray[i] -= seedArray[1 + (i+30) % 55]; if seedArray[i] < 0: seedArray[i] += MBIG
inext = 0; inextp = 21
InternalSample(): inext = inext+1 (wrap 56→1); inextp = inextp+1 (wrap 56→1)
                  v = seedArray[inext] - seedArray[inextp]; if v == MBIG: v--; if v < 0: v += MBIG
                  seedArray[inext] = v; return v
Sample() = InternalSample() * (1.0 / MBIG)
NextDouble() = Sample();  Next(n) = (int)(Sample() * n);  Next(a, b) = (int)(Sample() * (b - a)) + a
```
Verify a port by comparing the first few values with .NET before relying on it.

### 9.8 Evidence dialog (click on a board node)

Dialog content: a scroller (padding right 14) with Column(14), min width 420. Close **Close**; primary
**Open source** only when the node has a link. Max width 820 for people/subjects.

| Node | Title | Content | Link |
|---|---|---|---|
| claim `c{i}` | `Claim {nn}` | Head(text, 19); Quote; Text(source title, 13.5, muted); if case in Review: ruling combo | source URL |
| source `s{id}` | domain | Head(title, 19); first 1400 chars of body, 14 soft selectable; media controls | URL |
| exhibit `e{id}` | `Exhibit` | media controls for this exhibit; Text 13 amber `Model observations are unverified. Check the original.` | none |
| person `p{name}` | name | Chip `Legal {state}` (green cleared, red flagged, amber pending); subject panel (9.9) | none |
| figure `f{name}` | name | blue Chip(kind name); subject panel | none |
| question `q` | `Open question` | Head(open question, 19) | none |

**Quote** block: Text `“{quote}”` Serif italic 15.5 soft selectable; 3px left border `yarn`; padding
`[14, 2, 0, 2]`.
**Ruling combo**: `Unverified`, `Verified`, `Disputed` (min width 130, accessible name `Ruling on
claim {n}`) → saves the claim's state into case meta (`desk.SaveMeta`).
After closing: primary → open the link. If the subject panel changed something, or the claim ruling
changed, and the case is still shown → redraw.

### 9.9 Subject panel and Add subject

**Subject panel** (`SubjectPanel`), Column(14):
1. Role Text 15 soft (if any).
2. Current picture area: if the figure has a picture: image (max height 320, fit, left-aligned,
   accessible name `Picture of {name}`); credit Text 12.5 soft selectable `{credit · license ·
   origin}`; if the page is http(s): Act **Image source and license** (U+E8A7); if not confirmed: Text 13
   amber `Matched automatically. Check that this really is the {noun} in the story before publishing.`
   and Act `This is the right {noun}` (primary, U+E73E) → `desk.ConfirmFigure`; Act **Remove picture**
   (U+E74D) → `desk.SetPicture(case, name, "", null, false)`. Otherwise Text 14 muted `No picture yet.
   Pick one below, or choose a file.` ({noun} = kind name lower-case: person, organization, place,
   event, thing.)
3. Finder Column(10): SectionTitle `Find a picture`; Split(gap 8) of a text box (prefilled with the
   name, min width 260, accessible name `Picture search`; Enter searches) and Row(8): Act **Search**
   (primary, U+E721), Act **Choose file…** (U+E8E5); note Text 13 muted; results Flow(8).
4. For non-person subjects: Act **Remove from board** (U+E74D) → `desk.RemoveFigure`; close dialog.

Search (one at a time): clear results; note `Searching Wikidata, Wikimedia Commons, Openverse and the
case's sources…` (without `, Openverse` for people); `Research.Pictures(query, kind, title + " " +
summary + " " + role, ct, problems)`; plus up to 3 cited sources mentioning the name →
`Research.LeadImage`; show a thumbnail per picture; note: none → `The picture services are busy:
{first problem}` or `Nothing found. Try other words.`; some → `Freely licensed pictures first.
Publisher photos are for reference and need permission to publish.`; error → `Search failed: {msg}`.
Runs automatically once when the panel appears and there is no picture yet.

Thumbnail: button (padding 3, bg `#17130F`) of Column(4): image 132×98 cover (loaded from the
thumbnail URL) and a tag Label 9.5 max width 132 1 line: the license in soft, or `Reference only` in
amber when the license contains "rights reserved". Tooltip `{title}\n{license}[ · {credit}]\n{origin}`;
accessible name `Use picture: {title}`. Click → pin it: note `Saving the picture…` →
`Research.Download(p, root, ct)` → ensure the figure exists → `desk.SetPicture(case, name, path, p,
true)` → note `Pinned to the board.`; failure → `That picture couldn't be saved: {msg}`.
Choose file… → open .png .jpg .jpeg .gif .webp → sniff (else `That file is not a picture.`), save to
`media/{SHA256 hex}{ext}`, pin with credit `Added by the editor`.

**Add to the board** dialog (toolbar **Add subject**): Column(12): text box `Name` placeholder `As the
sources write it`; combo `Kind` (Person, Organization, Place, Thing, Event; min width 200); text box
`Role in the story` placeholder `For example: contractor that won the bid`. Primary **Add** (default),
close **Cancel**. Blank name does nothing. Add → `desk.AddFigure(case, name, kind, role)`; a person
not yet named is also added to People as pending; redraw; open the evidence dialog for the new node.

### 9.10 Dossier tab

MainSide(main, copilot, 340). Main Column(16):
1. Summary Serif 18, line height 28, selectable.
2. SectionTitle `Claims` + Count. For each claim: Spine(tone) of Column(10): Split of Label `Claim
   {nn}` (tone) and the ruling (combo in Review, else filled Chip(state, tone)); Head(text, 18)
   selectable; Quote; Act `{source domain}` (U+E8A7) → open URL. Tone: verified green, disputed red,
   else amber. Changing a ruling redraws.
3. If an open question: Card of Column(6): Label `Open question` red; Head(question, 18).
4. If any cited source has exhibits: SectionTitle `Media`, then media controls per cited source.

**Editorial copilot** Card of Column(12): SectionTitle `Editorial copilot`; Flow(6) of small buttons
(12.5, padding `[9, 3, 9, 4]`): `Which claim is weakest?`, `What would a skeptic say?`, `Who needs
right of reply?` (each fills the question and runs Ask as Work); multi-line box placeholder `Ask about
this case` (min height 76, accessible name `Question for the copilot`); Job **Ask** (primary); answer
Text 14 soft, line height 21, selectable. Ask: blank → `Enter a question first.`; answer shows
`Reading the case…`; `models.Ready(model)`; `models.Chat(system prompt, JSON of the draft + "\nEditor:
" + question)`; report `Copilot answered.`. Question and answer are kept per case for the session
(reset when another case is shown). The system prompt text is in `shared/prompts/`.

**Media controls** (per article): Column(8) of Card(padding 12) per exhibit: Column(8) of Split [Row(8):
blue Chip(extension without dot), Text(model name, 12, muted)] [Row(8): Job **Open** (opens the file),
Job **Analyze**] then Text(description or `Awaiting analysis`, 13.5, soft).
- Analyze: needs a projector (`This model has no vision or audio projector. Choose one on the Models
  page.`); WAV over 16 MiB → `Select a WAV excerpt under 16 MiB.`; images/video → a 1024px preview
  image (OS thumbnailer; failure `… could not extract a preview image.`); `models.Ready`;
  `models.Describe(mime, bytes)`; `desk.Exhibit(source, file, description, model file name)`; redraw;
  report `Model observation saved.`
- Attach (from a story): open .png .jpg .jpeg .wav .mp4 .mov; copy to `media/` named by SHA-256 hex +
  extension (via a `.part` temp file); `desk.Exhibit(article, path, "", "")` if new; report `Exhibit
  attached to {title}`; redraw.

### 9.11 Review tab

If the case is not in Review: Column(12): Text 15 soft `This case is published. Reopen it to make
changes.` or `This case is shelved. Reopen it to continue the review.`; Card of Column(8): SectionTitle
`Editor’s notes`, Text(notes or `No notes.`, 14, soft).

Otherwise MainSide(left, right, 330):

- Left Column(16):
  1. Card: Column(4): SectionTitle `Approval checklist` with Label tally `{done} / {7}`; progress bar
     (max 7, track `edge`, accessible name `Checklist progress`); seven checkboxes (Text 14) with the
     checklist items (en.json `review.checklist.0…6`). Each click saves.
  2. Named individuals card (below).
  3. Copy editor (below).
- Right Column(16):
  1. Decision Card: Column(12): SectionTitle `Decision`; blockers Text 13 amber (hidden when none):
     `{n} checks left` and/or `{n} people not cleared` joined by ` · `; Row(8): Act **Publish**
     (primary, U+E789, enabled only with no blockers) → `desk.Review(id, notes, mask)`,
     `desk.Transition(id, "Published")`, OpenCase, toast **Published** / `{title} is in the archive.`;
     Act **Shelve** → review, `desk.Transition(id, "Shelved")`, redraw, toast **Shelved** / `Reopen it
     any time from case files.`
  2. Card: Column(10): SectionTitle `Editor’s notes`; multi-line box (min height 120, placeholder
     `Saved as you type`, accessible name `Editor’s notes`), saved on every change via
     `desk.Review(id, notes, mask)`.
- Saving (notes or checks) recalculates tally, meter and blockers in place (no redraw).

**Named individuals** Card: Column(10): SectionTitle `Named individuals` + Count. Per person: Split of
Column(1) [Head(name, 16); Text(role, 13, muted)] and Row(8) [combo `Pending`/`Cleared`/`Flagged`
(min width 120, accessible name `Legal status of {name}`) → save; IconButton U+E711 `Remove {name}` →
`desk.RemoveFigure` and remove from People]. Then Split(gap 8) of two equal text boxes (placeholders
and accessible names `Name`, `Role`) and Act **Add** (ignores blank or duplicate names, case-insensitive;
adds as pending). Then, if found: Flow(6) of Text `Possible names:` 13 muted and up to 6 small buttons
(12.5, padding `[8, 2, 8, 3]`, U+E710) with names found in claims+quotes+summary by the pattern
`\b\p{Lu}\p{Ll}+(?: \p{Lu}\p{Ll}+){1,2}\b`, excluding names containing a known person and names that
contain another found name; click adds as pending. Every change redraws.

**Copy editor** Expander `Edit case copy` (collapsed): Column(12) of wrapping text boxes `Headline`,
`Summary`, `Open question`, `Claim 1` … `Claim n`; Text 13 amber `Saving clears the checklist and every
claim ruling.`; Act **Save revisions** (primary) → `desk.Revise(case, title, summary, question,
claims)`; redraw; toast **Revisions saved** / `Review the updated claims before publishing.`

### 9.12 Connections tab

Column(18):
1. Split of Column(4) [Text 13.5 muted (connections.intro); Label 12 soft `{facts} facts from this
   case's {sources} sources · {total} facts on file in the newsroom`] and Row(8):
   - Job `Find connections` (no links at all yet; primary; U+E71B) or `Look again` (U+E71B) → model
     required → `Investigator.Connect(case, model, Report, ct)` → report `No new connections.` or `{n}
     new possible connections.`; redraw.
   - Job `Run {n} follow-up` / `Run {n} follow-ups` (U+E768; primary when links exist; disabled when
     no open follow-ups) → `Investigator.FollowUp(...)` → report `Follow-ups done. No new connections.`
     or `Follow-ups done. {n} new possible connections.`; redraw.
2. No links and no facts: Empty(U+E71B, `No connections looked for yet`, `Find connections reads this
   case's sources for facts, checks them against everything on file, and lists what ties together.`,
   [the Find button]).
3. When the case has any link (`AllLinks`): the **filter bar** (below). The links shown are
   `filter.Apply(AllLinks(case), their facts)`.
4. For each kind with shown links, Column(10): SectionTitle(title) + Count; Text(explain, 13, muted);
   link cards. Kinds in order: chain `Possible links` (red) `Chains of sourced facts that tie two
   subjects together through others.`; timing `Order of events` (amber) `Money then a favor, a warning
   then a denial, a job then oversight.`; elsewhere `Also on file` (blue) `Subjects of this case that
   turn up in other cases and other reporting.`; similar `Similar findings` (green) `Facts elsewhere in
   the newsroom that say nearly the same thing.`; brainstorm `Ideas the facts bear out` (green)
   `Imagined by the model, then found on the record. Check them like any other lead.`; any other kind
   `Other leads` (soft) `Found by patterns from packs and from what the newsroom learned.`
5. When the case has any link: the **Why not?** panel (below).
6. Follow-ups panel.
7. Facts panel (if any facts).

**Filter bar** (`board.md` §2). The filter is kept for the session and reset when another case is
shown; every change redraws. Column(8): Flow(8) of
- combo `Layer` (min width 150): `All layers`, then each layer's name → layer id;
- combo `Pattern` (150): `All patterns`, then the distinct non-empty patterns of the case's links,
  ordinal order;
- combo `Party` (150): `Anyone`, then every party of the links' facts (subjects and non-zero objects,
  each id once, by name ordinal);
- text boxes `From year` and `To year` (width 92, placeholder = name), applied on Enter or losing
  focus: a whole number 1700–2100, else empty;
- combo `Confidence` (140): `Any confidence` 0, `At least 50%` 0.5, `At least 65%` 0.65, `At least
  80%` 0.8;
- checkboxes `Show weak leads`, `Show dismissed`;

then Label 11.5 muted `Showing all {total} connections`, or `Showing {shown} of {total} connections ·
{hidden} hidden by the filters`.

**Link card**: the link's facts (its ids found, in order), `layer = Layers.Of(facts)`, tone = the
layer's string colour; a dismissed link uses muted text and an `edge` spine. Spine(tone) of an
Expander (expanded when accepted; accessible name = title):
- header Column(4) [Text(title, 15) max 2; Flow(6) of Chip(layer name, tone), then, when
  `Learned.Origin(link pattern, AllPacks())` (`learn.md` §2.1) is not empty, an amber Chip of it,
  and Label 11.5 in the tone: `{n} sourced fact(s) · strength {strong|moderate|weak} · {round(confidence × 100)}% confidence`
  (score ≥ 1 strong, ≥ 0.5 moderate, else weak), or for a dismissed link `{n} sourced fact(s) ·
  Dismissed` + `: {reason text, lower case}` when its reason is a known one];
- content Column(14):
  1. body Column(6) [first detail line (Text 13 muted) unless empty or it contains `[fact `; per
     fact: Split of Column(2) (Text(sentence, 14), Text `“{quote}”` 13 soft selectable, Label 11.5
     muted `{source title} · {domain}` + ` · official record` for records) and IconButton U+E8A7
     `Open source`];
  2. two equal columns (gap 16): Label `FOR` green 11.5 and each support line (the text after the
     tab, `· ` before it, Text 13 soft), or Text 13 muted `Nothing on record speaks for it beyond the
     facts.`; Label `AGAINST` red and each against line likewise, or `Nothing on record argues against
     it yet.`;
  3. Column(6): Label `WHAT WOULD SETTLE IT` amber 11.5; per step of `Stories.Settle(link, facts)` a
     Split of Column(2) [Text(question, 13.5); Label 11 muted `{tool} · {argument}`] and Act **Add as
     follow-up** (U+E710) → `AddFollowUp(case, link, question, tool, argument)`; redraw. When the
     case already has a follow-up with that tool and question: Act `Added` (U+E73E), disabled. No
     steps → Text 13 muted `No step is known for this kind of connection yet.`;
  4. Row(6): for a dismissed link Act **Restore** (U+E7A7) → `JudgeLink(id, "new")`; otherwise Act
     `Worth pursuing` or `Worth pursuing ✓` (primary when accepted, U+E73E) toggles `JudgeLink(id,
     accepted|new)`; when accepting stored a learned pattern (there is one more than before), the
     toast **Pattern learned** / `Connections of this shape are now looked for on every case. See
     Memory, Packs.`; and a drop-down button **Dismiss** (U+E711; accessible name `Dismiss, with a
     reason`) whose menu lists `Breakers.Reasons` texts in order → `JudgeLink(id, "dismissed",
     key)`; each redraws.

**Why not?** panel (`board.md` §3) Column(10): SectionTitle `Why not?`; Text 13 muted `Pick two
parties to see the nearest chains of facts between them, and what kept each one off the list.`;
Flow(8) of combos `First party` and `Second party` (min width 220; the parties of the links' facts and
the case's facts, each id once, by name ordinal) and Act **Ask** (U+E897): both chosen →
`WhyNotConnected(case, a, b)`; redraw. The choice and answer are kept until another case is shown.
Answer: none → Text 13.5 soft `No chain of four facts or fewer joins them on file.`; else per path a
Card(12) of Column(6): Label 11.5 amber `{n} fact(s) · {round(confidence × 100)}% confidence`; each
fact's sentence (Text 14); each line `· {line}` (Text 13, the last soft, the others muted).

**Follow-ups panel** Column(10): SectionTitle `Follow-ups` + Count(open); Text 13 muted (connections.
followUps.body); per follow-up Card(12) Split of Column(3) [Text(question, 14; ink if open else muted);
Label 11.5 `{tool} · {argument}` + ` · done` (amber if open, else muted); result Text 12 muted max 4
lines, first 300 chars + `…`] and IconButton U+E74D `Remove follow-up` → `desk.DropFollowUp`. Then
Flow(8): text box placeholder `What do you want to find out?` (min width 260), combo of tool keys (all
research tools except `images`, default `donations`, min width 140), text box placeholder `Name or
search words` (min width 200), Act **Add** (U+E710): blank argument does nothing; question defaults to
`{tool}: {argument}` → `desk.AddFollowUp(case, 0, question, tool, argument)`; redraw.
Tool key order: web, news, open, fetch, archive, search, known, read, related, timeline, quotes,
statements, mentions, figures, compare, leads, coverage, media, courts, spending, donations, lobbying,
companies, filings, offshore, sanctions, nonprofits, rules, government, documents, history, ties, wiki,
profile, domain, place, papers.

**Facts panel** Expander (collapsed): header Column(2) [Text `Facts on file for this case` 15; Label
11.5 muted `{n} sourced fact(s) · rejecting one removes it from every connection`]; content Column(6) of
up to 80 facts (dated first, by date): Card(10) Split of Column(2) [Text(sentence, 13.5); Text
`“{quote}”` 12.5 soft max 3; Label 11 `{domain} · checked|record|read by model` (green/blue/muted)] and
Row(4) of IconButtons U+E73E `The source says this` (`JudgeFact(true)`), U+E711 `The source does not
say this` (`JudgeFact(false)`), U+E8A7 `Open source`.

### 9.13 Export as Markdown

Save dialog, suggested name `RSN-{id:000}`, type `Markdown` `.md`. Content (lines):
```
# {title}

{status} · {date} · {model}

{summary}
            (per claim:)
## {claim text}

Ruling: {state}

> {quote}

{source url}

## Open question
{open question}
            (if any figure has a picture:)

## Image credits

- {name}: {credit, license, origin, page — non-empty, joined ", "}[ (identity not confirmed)]
```
Then toast **Exported** / `{file name}`.


### 9.14 Hypotheses tab

`stories.md`; `hypotheses = desk.Hypotheses(case)`. Column(18):

1. Split of Text 13.5 muted (`Connections that share parties and fit in time, told as one account and
   argued both ways. A hypothesis is a question to settle, never a finding.`) and Job **Ask the
   sceptic** (U+E9CE; enabled when some hypothesis is not yet doubted) → `models.Ready(model)`,
   `desk.Doubt(case, models)` → report `The sceptic had nothing new to check.` or `{n} doubt(s) about
   the hypotheses to check.`; redraw.
2. None: Empty(U+E82F, `No hypotheses yet`, `A hypothesis needs at least two connections that share a
   party. Find connections first, then come back.`, [Act **Open connections** → Connections tab]).
3. Per hypothesis (n from 1) a Spine(amber) of Column(16):
   - Split of Column(8) [Flow(6) of Chips `Hypothesis {nn}` amber, `score {score:0.000}`, `{links}
     connections`, `Watched` green when watched, `Sceptic asked` blue when doubted; Head(account, 18)
     selectable] and Row(6) [Act `Watch` or `Watching ✓` (primary when watched, U+E7B3) toggles
     `WatchHypothesis`/`UnwatchHypothesis`; Act **Add these steps** (U+E710) → `AddSettle(case, key)`
     → report `Those steps are already follow-ups.` or `{n} follow-up(s) added.`; redraw — shown as
     `Steps added` (U+E73E), disabled, when every settle step is already a follow-up (same tool and
     question), and disabled with no steps].
   - Column(6): Label `CAST` muted 11.5; Flow(6) of Chips `{name} · {kind} · {links}`, the first two
     red, the rest soft.
   - Column(6): Label `TIMELINE` muted 11.5; per fact Column(1) [Text(sentence, 13.5); Label 11 muted `{date or
     undated} · {source domain}`].
   - Four equal columns (gap 8), each a Card(10) of Column(3): Label 11 `MONEY`, `MOTIVE`, `MEANS`,
     `OPPORTUNITY` (amber when any, else muted) and each fact's sentence (Text 12.5 soft), or Text 12.5
     muted `The facts do not show it.`
   - Label `THE INNOCENT ACCOUNT` green 11.5 and each innocent line `· {line}` (Text 13 soft), or Text
     13 muted `No breaker found an innocent account on record yet.`
   - Label `SOMEONE ELSE GAINED` blue and each rival line, or `No one else is on record as gaining.`
   - Column(6): Label `EVIDENCE AGAINST EACH ACCOUNT` muted; the matrix: a grid of four columns (fact,
     then 92 each; gaps 12 and 6) headed Label 11 muted `Fact`, `Guilty`, `Innocent`, `Someone else`;
     per row the fact's sentence (Text 12.5 soft, max 2 lines) and three Chips with the cell's word
     (`for` green, `against` red, `neutral` muted).
   - Column(6): Label `WHAT WOULD SETTLE IT` amber; per step Column(2) [Text(question, 13.5); Label 11
     muted `{tool} · {argument}`], or Text 13 muted `No step is known for these connections yet.`
   - Expander (collapsed) header Text `Brief for the drafting desk` 14, content `Stories.Brief(h, the
     titles of its sources)` as Text 12.5 soft selectable.

---

## 10. Archive

Section `Archive`. Published cases.

- A selected case → the case view (9.1) with the **Archive** back button.
- None → Sheet: PageTitle `Archive` / `Every published investigation`; Empty(U+E7B8, `Nothing published
  yet`, `Cases appear here once they clear editorial review.`, [**Open case files** primary]).
- Else Sheet: PageTitle `Archive` / `1 published case` | `{n} published cases`; a wrapping grid of
  cells 330 × 268 (left to right), each holding a paper tile with margin right 16 and bottom 16 (so
  the tile is 314 × 252):
  - Tile colours: rest `#F1E9D2`, hover `#FBF5E4`, pressed rest, border `#D9CBA4`; padding 18; radius 2.
  - Content grid: top Column(8) [Split(Label `RSN-{id:000}` #9A2A20, Label Ago(date) #6B4F2A);
    Display(title, 23, #1A1612) max 3; 1px rule #1A1612 alpha 90; dek Serif 13.5 #3B3225 max 4]; bottom
    Label #6B4F2A `{claims} claims · {sources} sources`.
  - Click → OpenCase. Accessible name = title.

---

## 11. Models

Section `Models`. On entry, if the library has not been looked for yet, start a look (11.9.1).

Sheet of: hero, hardware strip, Column(8) of [Try it, Runtime output], download queue, tabs, tab body.
Tabs (icons): **Recommended** (U+E734), **Library** (U+E8F1), **Discover** (U+E721); remembered.
Live refresh redraws the hero only when (engine state, model path, busy) changed; updates downloads,
bench and console in place; and the tab's own refresher.

### 11.1 Hero

Banner(`processor.png`, min height 200 without a model, 220 with), content Column(10), max width 720,
left-aligned:
- Row(8): Dot and Label `Investigation model · {state}` in the tone:
  Ready with this model → green `Loaded and ready`; Loading → amber `Loading`; file exists → amber
  `Standby · loads on first use`; else red `No model selected`.
- Head(clean name or `Pick a model to start`, 34) max 2.
- No model: Text 14 soft max width 400 `Investigations run entirely on this PC. See the picks for this
  PC below, choose one of your own weights, or find one on Discover.`; Row(8): Act **See picks for
  this PC** (primary → Recommended tab), Act **Choose a GGUF file…** → import (11.9). Stop here.
- Model in the library: Flow(6) of soft chips: architecture, size label, quant, Bytes(size), `{Short(max
  context)} max context`, `Vision / audio` (if a projector is active), skipping empties; the memory
  meter (11.2); if no chat template: Text 13 amber `This weight has no chat template. Investigations need
  an instruction-tuned model.`; if an embedding model: Text 13 red `This is an embedding model. It can't
  write; choose a chat model instead.`
- Model not (yet) in the library: Text 13 muted `Reading model details…` while scanning, else the path.
- Set-up note (11.3.1) for a chat model in the library; inference settings (11.3); if `Models.GpuProblem`
  is set: Text 13 amber with it.
- A model the llama.cpp in use can't read gets the blocked card of `updates.md` 4.3 after the memory
  meter, and Load stays disabled until llama.cpp is updated.
- Primary action (disabled while any work or bench runs): engine Ready → Act **Unload** (U+E71A) →
  `models.Stop()`; else Job `Load model` / `Loading…` (primary, U+E768) → `models.Ready(model, Report)`
  → report `Model loaded in {s:0.0} s.`

### 11.2 Memory meter

Column(5), max width 560, left-aligned. Bar: height 8, radius 4, track `edge`, min width 460; three
segments by star width: weights = min(1, size/total) in the verdict tone; working = min(1 − weights,
(needed − size − reader)/total) in the tone at 45% opacity; pictures = min(1 − weights − working,
reader/total) in blue; recordings = min(the rest, R/total) in amber, where R = `Speech.Memory(speech model
size)` when recordings go to audio.cpp (models.md 2.7), else 0; rest transparent. reader = the size of the active projector file, or 0. total =
GPU memory (GPU backend) or RAM. Then Split of Text 12.5 soft `About {Bytes(needed)} of {Bytes(total)}
GPU memory|system memory at {context:N0} tokens` + `, with pictures` when reader > 0 + `, plus {Bytes(R)}
while transcribing` when R > 0, and
Label(verdict, tone).

Needed = `Advisor.Needed(size, info, context, reader)` (models.md 6.9). Verdict (`Hardware.Judge`):
limit = 0.8 × RAM + (GPU backend and not shared memory ? 0.9 × GPU memory : 0); needed > limit → red
`Too large`; CPU backend → blue `Runs on CPU`; needed < 0.94 × GPU memory → green `Fits on GPU`; else
amber `GPU + RAM`. Fit chip: filled chip with the verdict, tooltip `Estimated {Bytes} in memory at a
{context:N0}-token context.`

### 11.3 Inference settings

Column(8): Flow(12) of three combos (four for a chat model: Recordings, 11.3.2, last), then Text 12.5
muted runtime line.
- `Context window` (min width 180; tooltip `A larger context lets the investigator hold more evidence,
  and uses more memory.`): `4,096 tokens` … `131,072 tokens` (4096, 8192, 16384, 32768, 65536,
  131072), each + ` (over limit)` when above the model's max context. Change → Retune(`context`).
- `GPU offload` (min width 150; disabled on CPU): `Automatic` (none), `All layers` (999), `32 layers`,
  `16 layers`, `None` (0) → Retune(`gpu-layers`, value or empty).
- `Vision / audio` (min width 180, max 300; tooltip `The projector lets the model read images, video
  frames and WAV audio on exhibits.`): `Automatic · {first sibling file name}` or `Automatic · none
  found`; `Off`; each sibling projector file name; a custom path if set; `Choose projector file…`
  (opens a .gguf picker; cancel reverts). → Retune(`projector:{model path}`).
- Retune: needs nothing running (busy toast); stops the engine; saves; applies; report `Saved. The
  model was unloaded and will reload on next use.` (if it was loaded) or `Saved.`; redraw.
- Runtime line: `Runs on the CPU` or `Runs on {GPU names} with {CUDA|Vulkan}` + ` · llama.cpp {build}` +
  ` · {MB:N0} MB download on first load` when the runtime is not installed; then, when recordings go to
  audio.cpp, ` · recordings on audio.cpp v0.9.7 with {CPU|Vulkan|Metal}` + ` · {MB:N0} MB download on
  first recording` when that runtime is not installed (MB = asset bytes / 1,000,000).
- Recommendation marks, for a chat model in the library (s = `Advisor.Tune`, models.md 6.9): each combo
  sits in Column(6) over a mark line. Matching: Row(6) of a star (U+E735, 12, green) and Text 12.5 green
  `Recommended for this PC|Mac|computer`. Not matching: the combo's border turns amber, and Row(4) of
  Text 12.5 muted `Recommended: {value} ·` and a red 12.5 link `Use it`, which Retunes that one setting,
  sets `tuned:{model}` to `own`, and redraws. Values: `{n:N0} tokens`; the offload option name;
  `Automatic · {file}` or `Off`. GPU offload has no mark on the CPU backend. Vision / audio, when the
  model has no sibling projector and its setting resolves to none: Text 12.5 muted `This model has no
  picture reader` in place of a mark. Changing any of the three combos sets `tuned:{model}` to `own`.

#### 11.3.1 Set-up note

Nothing for embedding models or when no setting differs from the recommendation. When `tuned:{model}`
is `own`: Split of Row(6)(Text 13.5 amber `Custom settings`, Text 13 muted `· {fields} changed`) and Act
**Back to recommended**. fields = the differing names joined with `, `, in order `context window`, `GPU
offload`, `vision / audio`. Otherwise a banner: Border background #241C12, border #6B4A1E 1 px, radius 8,
padding 16,12, max width 720, left-aligned; Split(gap 20) of
- Column(8): Row(8)(star U+E735 15 amber, Head `Set up for this PC|Mac|computer` 18); Flow(6) of soft chips
  `{Context:N0}-token context`, then `Runs on the processor` (CPU backend) | `All layers on the GPU`
  (GpuLayers 999) | `Automatic GPU offload`, then a blue `Reads pictures` chip when Pictures, then an amber
  `Hears recordings · {first word of the speech model's name}` chip when recordings go to audio.cpp;
  Text 12.5 soft `About {Bytes(Needed(size, info, Context, reader))} of {Bytes(total)} GPU memory|system
  memory` + `, with pictures` when Pictures + `, and {Bytes(R)} more while transcribing` when R > 0 + `.`;
- Column(8) 200 wide: Act **Use these and load** (primary, U+E768): UseRecommended, redraw, then load the
  model as the Load button does; Act **Choose my own**: sets `tuned:{model}` to `own` and redraws.

UseRecommended: needs nothing running (busy toast); stops the engine; saves `context`, `gpu-layers`
(GPU backend only) and `projector:{model}` (`auto` when Pictures or no sibling projector, else `""`);
applies them; sets `tuned:{model}` to `recommended`; reports `Set up for this PC|Mac|computer.`

#### 11.3.2 Recordings

A combo `Recordings` (min width 220, max 340; tooltip `The speech model writes out recordings you bring
in, with times marked. It runs beside the investigation model on audio.cpp.`) over a Text 12.5 note. It
sets the `speech` setting (models.md 9). Options, in order, where found = `Speech.Rank(SpeechModels())`:
- When audio.cpp has a build here: `Automatic · {Speech.Name(found[0])}` or `Automatic · none found`
  (`""`); each found model `{Speech.Name} · {origin} · {Bytes}` (origin `Red String` for downloads)
  (its path); each pick not found, `Download {name} · {languages} · {Bytes}` (starts `Fetch(Speech.Repo,
  pick, useNow)` and keeps the old choice).
- Otherwise: `Automatic` (`""`).
- `With the model itself` (`model`), `Off` (`off`), a custom path if set (its file name).
- When audio.cpp has a build here: `Choose a speech model file…`: a .gguf picker; a file that is not
  `IsSpeech` → `That file is not a speech model audio.cpp can run.`; else it is added to `imports` and
  chosen.

Choosing: busy check; stop the speech server; save; report `Saved.`; redraw. Note, by the route
(`Speech.Choose`): audio.cpp → muted `Written out by {name} on audio.cpp`; model → muted `The
investigation model hears recordings itself`; none without a build → muted `audio.cpp has no build for
this PC; the model's audio projector is the way`; none → amber `Recordings are not written out`.

`UseForRecordings(path)` (Library row button, import of a speech model, finished speech download with
useNow): busy check; stop the speech server; set `speech` = path; redraw; toast **Recordings set** /
`{Speech.Name(path)}`.

### 11.4 Hardware strip (meters)

Equal-width tiles in a grid, gap 10; columns = clamp(floor((width + 10) / 210), 1, tile count),
reflowed on resize. Each tile is a Card(12) of Column(8): head Column(2) [Label 11 `{kind}` muted or
`{kind} · runs models` green; Text(name, 13.5, ink) 1 line] then meters. Tooltip `{name}\n{details}`
+ `\nRuns models.` when it runs models.

Meter: Column(3) of Split(Label(name, muted, 11), value Label 11.5 soft) and a progress bar (max 1,
track `edge`, min height 3, accessible name = meter name). Value starts `…`; unknown `—`.

Tiles:
1. **CPU** (name = CPU model; runs models when the backend is CPU). Details: `{n} cores` or `{n} cores
   ({p} performance, {e} efficient)`, `, {threads} threads`, `\n{Bytes(L3)} L3 cache` if known,
   `\n{arch} · {features joined ", "}`. Meter `Usage` = `{p:0}%`.
2. **Memory**: name `{Bytes(installed)} RAM`; details `Installed system memory.`; meter `In use` =
   `{Bytes(used)} / {Bytes(total)}`.
3. One per graphics adapter / NPU: kind `NPU`, `Integrated GPU` or `GPU`; runs models when the backend
   is a GPU, it is a GPU, and the runtime uses a card of that name. Meters: `Usage`; `VRAM` (discrete
   with dedicated memory) or `Reserved` (dedicated but integrated/NPU) = used / dedicated; else `Shared`
   if shared memory. NVIDIA cards with NVML: an extra Label 11 muted `{t:0} °C · {w:0} / {cap:0} W`
   (parts omitted when unknown). Details lines: `Neural processor` / `Integrated graphics` / `Graphics
   card`; `{Bytes} dedicated|reserved memory`; `{Bytes} shared system memory`; `Driver {version}`; NPU:
   `Models run on the GPU or CPU for now.`

Sampling: while the strip is on screen, read sensors off the UI thread every 1000 ms (first reading
after 1 s) and update all meters; stop when it leaves the screen. macOS: host_statistics / IOReport /
Metal `recommendedMaxWorkingSetSize` for unified memory; Linux: /proc/stat, /proc/meminfo, NVML,
`/sys/class/drm` for AMD/Intel.

### 11.5 Try it

Expander (remembered open/closed; open while a bench runs), header Row(10) of Text `Try it` 14.5 ink and
Text `Send a prompt and measure speed on this PC` 12.5 muted. Content MainSide(reply, form, 360):
- Reply Card(20), min height 220: Column(12) of SectionTitle `Reply` with stats Label (upper-cased), and
  output Text 15, line height 23, selectable: the streamed text (ink); else muted `Thinking…` (bench
  running, engine ready) / `Loading the model…` (bench running) / `The reply streams here, with speed
  measured on this PC.` (model exists) / `Pick a model first.`
- Form Column(14): text box `System` (default `You are a careful investigative editor.`); multi-line
  `Prompt` (min 90, max 220; default `In three sentences, explain how to tell an allegation from an
  established fact.`); slider `Temperature` 0–1.5 step 0.05, value 0.3; Row(8): **Run** (primary,
  U+E768; enabled when nothing runs and a model exists), **Stop** (U+E71A; visible while running).
- Run: not a Work (separate "bench"), but blocks Work while running. `models.Ready`, then
  `models.Stream(system, prompt, temperature, onPiece)`; stats `{tok/s:0.0} tok/s · {tokens} tokens ·
  first token {ms:0} ms` + ` · load {s:0.0} s` if loading took over 1 s; report `Test run finished.`;
  cancelled → stats `Stopped`; errors → Fail. System and prompt texts are kept for the session.

### 11.6 Runtime output

Expander (remembered), header `Runtime output` / `What llama.cpp and audio.cpp printed while loading and
running`. Content: Column(8) of a selector `llama.cpp` | `audio.cpp` (remembered for the session) and a
scroller height 260, padding 12, bg `chrome`, radius 4, with Mono 12 soft selectable text: the last 200
lines of that console, or `Nothing yet. Runtime output appears here when a model loads.` (llama.cpp) /
`Nothing yet. audio.cpp's output appears here while a recording is written out.` (audio.cpp).
Auto-scrolls to the bottom whenever the text changes.

### 11.7 Download queue

Shown when any transfer exists (Column(10)). Per transfer Card(13) Split(gap 18) of Column(6) [Head(clean
file name, 15) 1 line, followed by an amber chip `For recordings` for a `Speech.Repo` download; progress bar (0–100, paused look when not running); note Text 12.5 muted] and
buttons Row(8): running → **Pause** (cancels; note becomes `Paused. Resume picks up where it
stopped.`); stopped → **Resume** and IconButton U+E711 `Dismiss` (removes it from the list).
Note while running: `{Bytes(done)} of {Bytes(total)}` + `  ·  {Bytes(speed)}/s  ·  {eta} left` once a
speed is known (speed is re-measured every > 800 ms and smoothed `0.6 old + 0.4 new`; resumed bytes do
not count). ETA `{h}h {m}m` / `{m}m {s}s` / `{s}s`. Initial note `Starting`.
`Fetch(repo, weight, projector?, useNow)`: duplicate running → ignore; projector appended to the
bundle; `models.Install(...)`. On success: if useNow and it is a chat model and nothing runs → use it
and rescan; else toast **Download verified** / `{clean name}` with action **Use it now** (embedding →
set `embedding`; else UseModel); rescan. A speech model: rescan, then UseForRecordings when useNow, else
toast **Download verified** / `{Speech.Name}` with action **Use for recordings**. Errors → note =
message, Fail. Rail badge counts running ones.

### 11.8 Recommended tab

Column(16):
1. **This PC** Card: Split of Column(4) [Label `This PC`; Text 16 GPU names or `No graphics card the
   runtime can use`; Text 13 soft `{Bytes(GPU)} graphics memory · {Bytes(RAM)} system memory ·
   {backend}` or `{Bytes(RAM)} system memory · models run on the processor, so smaller ones are
   suggested`] and a 440-wide Column(6) [Split(Text 12 soft `Usable graphics memory|system memory`,
   Text 12 soft `about {Bytes(usable × 0.94)}`); bar (height 12, radius 6, track `edge`): yarn segment
   = balanced estimate / usable, and a `#8A7A68` marker from the left with width = current need /
   usable; Flow(16) legend: Row(6)[Dot #8A7A68, Text 12 muted `In use now: {name} · {Bytes}` or `No
   model in use`], Row(6)[Dot yarn, Text 12 muted `Balanced pick · about {Bytes}`]]. Bar accessible name
   `The model in use needs about {a}; the Balanced pick about {b}, of {c}.`
   GPU mode = GPU backend, GPU memory > 0 and not shared memory; usable = GPU memory, else RAM.
2. Caution banner (when there is a model in use and a sentence): bg `#241C12`, 1px `#6B4A1E`, radius 8,
   padding `[16, 12, 16, 12]`, Split of Text 14 and Job **Test it on the story** (U+E9D9). Sentence:
   `Advisor.Caution` non-empty → `You are using {name}. It {caution}`; else if the balanced estimate
   > 1.6 × current need and the share < 45% → `You are using {name}, which takes about {share}% of this
   PC. {balanced name} also fits; larger models usually catch more in long documents. Compare them on the
   test story before switching.`
3. Tier cards in 3 equal columns (gap 14; stacked when narrower than 860), order Quick, Balanced, Best:
   Card(18), border `#7A2A24` for Balanced else `edge`, stretched to equal height, Column(10):
   Label (`Quick` blue / `Balanced · recommended` red / `Best results` amber); Text(why, 12.5, muted);
   Head(family name, 26); file line Text 13 soft (`{publisher} · {quant} · {Bytes}` once resolved,
   `No trusted download found right now`, or before resolving `{quant} · about {Bytes(estimate − 900
   MiB)}`, and resolving starts in the background with a 40 s timeout; errors set the hub error);
   meter (height 8, radius 4, tone fill = need / usable); Text 12 muted fit sentence (en.json
   `advisor.fit.*`; "just fits" when GPU fit and share > 0.85); Text 14 soft strength; if a test result
   exists: Text 12.5 `Test story: {found} of {total} facts, {invented} invented` (green if none invented,
   else amber); the speech pair line (below); spacer 2; full-width action:
   - installed and in use → **In use** (disabled), or, when a pair is offered, **Download {pair name} ·
     {Bytes}** (U+E896) → `Fetch(Speech.Repo, pair, useNow)`;
   - installed → **Use both** (when a speech model is found and audio.cpp runs here: UseModel, then
     `speech` = that model when `speech` is `""`) else **Use it** (primary for Balanced, U+E73E);
   - resolved file and a pair offered → **Download both · {Bytes(weight + pair)}** (Balanced primary,
     U+E896) → FetchBoth; resolved file → **Download and use** (Balanced, primary) or **Download**
     (U+E896);
   - else **Find it on Discover** (opens Discover searching the family).

   Disabled when too large, or when in use with no pair offered.

   **Speech pair line** (only when audio.cpp has a build here and `speech` is not `off` or `model`): a
   1px top rule, padding top 9, Row(8) of a mark and Text 12.5 soft `Hears recordings with **{name}** ·
   {detail}` (name ink, semibold). A speech model found (heard = `Rank(SpeechModels())[0]`): mark `✓`
   green, detail `found in {origin}` (`Red String` for downloads). Otherwise the pair =
   `Speech.Pair(tier, GPU mode ? GPU memory : 0)`: mark `+` amber, detail `{Bytes}` + ` · 52 languages`
   for Qwen3-ASR.

   **FetchBoth(chat, pair)**: add a waiting transfer for the pair (not running, note `Next, after the
   investigation model`); Fetch the chat model; remove the waiting row; if the chat model is now in the
   library, Fetch the pair with useNow when `speech` is `""`.
4. Hub error (if any): Text 12.5 amber `Hugging Face could not be reached, so files are not shown:
   {error}`.
5. Text 12 muted footnote (advisor.footnote).
6. MainSide(test table card, search model card, 360).

**Test table card** Card(18) Column(12): SectionTitle `How each model does on a test story`; Text 13
muted `The same invented news story, with {n} facts the newsroom should find. …`; then a grid with
columns 2.2*, 1*, 1*, 1*, 0.8*, 1* (gap 12): header Labels `Model`, `Facts found`, `Invented`, `Exact
quotes`, `Time`; up to 8 chat models (tested first by facts found desc, then invented asc), each row
with a 1px top rule and cells (margin 8 vertical): name 13.5 max 2 (+ ` (in use)`); untested → Text
`not tested` 13 muted and Job **Test** in the last column; tested → `{found} of {total}` (green ≥ 75%,
ink ≥ 50%, amber), invented (green 0, amber ≤ 2, red), `{exact}%`, `{s:0} s` soft, IconButton U+E72C
`Test again` (runs as Work). No chat models → Text `Install a model to test it here.` 13 muted.
RunTrial: embedding → error `That is a search model; it does not read stories.`; report `Loading {name}
for the test story`; temporarily no projector; `models.Ready`; report `Reading the test story`;
`Trial.Run`; save result; report `{name}: {found} of {total} facts, {invented} invented, {exact}% exact
quotes, {s:0} s.`; restore projector; stop the engine if it was not the chosen model; redraw.

**Search by meaning** Card(18) Column(10): Label `Search by meaning`; Text 15 `{name} · {Bytes} ·
installed` or `bge-small-en v1.5 · downloads the first time it is needed (about 36 MB)`; Text 13 soft
`{embedded:N0} of {passages:N0} passages indexed. …`; Act **See search models** (Discover searching
`bge-m3`).

### 11.9 Library tab

The models already on this computer, grouped by the place they were found in (models.md 2.6). Files
are used where they are; nothing is copied.

#### 11.9.1 Looking (`ScanLibrary(force)`)

Off the UI thread, one at a time (a request while one runs is queued once):
1. Load `models-found.json` (first time), plan with the remembered sweep places, and show
   `Remembered(plan, imports)` at once. imports = `imports` lines + `model`, `embedding`, `speech`
   (non-empty, not `off`/`model`).
2. Sweep the roots (models.md 2.6.4), forced by **Look again**; places the editor said **Keep looking**
   for have no time limit.
3. Plan with the swept places; suggestions = swept suggestions not inside a planned place and not in
   `places-dismissed`. A sweep that ran out of time reports its root `slow`.
4. `Look(plan, imports, patient)`, updating the progress card and tiles after each place; then show its
   models, remember the number of new ones and the time.
Stopping (**Stop**) keeps what was shown. Errors: Text 13 red.

#### 11.9.2 Layout

Column(14):
1. Split of Text 14 soft summary and Row(8) [Act **Add a folder or drive** (U+E710) → Places page; Act
   **Look again** (U+E72C) → ScanLibrary(force)]. Summary: `No models on this PC yet`, or `{n models} on
   this PC · {Bytes} · found in {n places} on {n drives}` (drives = distinct path roots; places =
   distinct places, the chosen files counting as one).
2. While looking, the progress card: Card(14) of Column(8) [Split(Column(4)[Text 14 `Looking for models ·
   {done} of {total} places done`, Text 12.5 muted `{current place or "Starting"}` + ` · {n:N0} folders
   read` when sweeping + ` · {s} s`], Act **Stop** (U+E71A)); progress bar (indeterminate before the
   first place); Text 12.5 muted `You can use the app meanwhile. Models already known show at once; new
   ones are marked.`]. Updated in place.
3. One slow banner per place or drive reported `slow` (not skipped, not already patient): background
   #241C12, border #6B4A1E, radius 8, padding 16,12; Row(8)[warning glyph U+E7BA amber, Head `Slow drive`
   17]; Text 13.5 soft `{path} answers slowly, so it was paused after 15 seconds. {n models} found there so
   far {is|are} listed.`; Text 12.5 muted `Pointing at the folder that holds the models, not the whole
   drive, makes it quick.`; Row [**Keep looking** (primary: adds it to patient, looks again forced),
   **Choose a folder in it…** (folder picker: replaces that added folder or drive with the chosen
   folder, looks again), **Skip it** (hides the banner for the session)].
4. No models and not looking → the empty state (11.9.4) and stop.
5. **Where your models are**: Split of Row(8)[Head 17, Text 13 muted `· checked {Ago}, nothing new|, {n}
   new` or `· looking now`] and Act **Manage places**. Then Flow(10) of tiles (190 wide), one per planned
   place, skipping automatic places with no models unless Reading, Slow or Not connected: Tile of
   Column(3) [Split(Text 14 name (an added folder shows its last folder name), Label `Auto`|`App`
   (Red String)|`Folder`), Text 12.5 soft `{n models} · {Bytes}`, Text 12 muted where (`Downloaded here`,
   `You added it`, or `{drive} · {from its settings | last two path parts when the last is models, hub,
   exports or outputs, else the last}`), Label state]. State: `Reading` amber (being read now),
   `Waiting` (looking, not reached), `Not connected` red, `Slow` amber, `{n} new` green, `Unchanged`
   (not read again), else nothing. Tooltip = path. Clicking opens that place's group alone. A last tile
   (150 wide) `+` U+E710 red over `Add a place` → Places page.
6. Split of Row(6) of kind pills and the filter box (placeholder `Filter by name, publisher or
   architecture`, accessible name `Filter models`, filters as you type over title, publisher,
   architecture and origin). Pills (Act, the chosen one primary): `All {n}`, `Chat {n}`, `Speech {n}`,
   `Search by meaning {n}`; a kind with none is left out. Kind: speech = `IsSpeech`, search by meaning =
   `IsEmbedding`, else chat.
7. Groups, Column(14), in plan order (chosen files last). Nothing matches → Text `No models match.` 14
   muted. One group starts open: the one holding a model in use (`model`, `embedding` or `speech`), else
   the first; a filter opens every group and shows every row.
   - Head: Split of Column(2) [Head(name, 17) (`Red String downloads` for the library), Text 12.5 muted
     `{n models} · {Bytes} · {note}`] and, except for the library and chosen files, Label muted `Used
     where they are, never copied`. Note: library `only these can be deleted from here`; added folder
     `a folder you added`; chosen files `files you chose one by one`; LM Studio from its settings
     `{path}, read from LM Studio's settings`; else the path.
   - Closed group: Card(14) of Split(head, Act **Show {n}** → opens it).
   - Open group: the head, then rows (in use first, then by title, case-insensitive): 3, then Row(8)
     [Text 13 muted `+ {n} more`, Act **Show all**], or all once shown.

#### 11.9.3 Model row

Card (Spine(yarn) when in use) of Split(gap 16): Column(6) [Head(title, 17) max 2 (tooltip = path);
Flow(6) chips: `In use` (or `For recordings` for the speech model chosen) filled red; `New` filled green
(first seen in the last look); `Speech · audio.cpp` amber (speech) or `Search by meaning` blue
(embedding); architecture (speech: family), size label, quant; `Vision / audio` blue; `Unreadable header`
amber or `No chat template` amber (chat models only); Text 12.5 muted `{publisher}  ·  {origin}`] and
Row(14) [Column(5) width 118 right-aligned: Head(Bytes, 16) and fit chip (speech: for
`Speech.Memory(bytes)`); button min width 88: speech → **Use for recordings** (UseForRecordings), or
**Turn off** when chosen (sets `speech` = `off`); current embedding → **Turn off**; current chat →
**Selected** (disabled); else **Use** (accessible name `{Use|…} {title}`); IconButton U+E712 `More for
{title}` opening a menu: **Show in File Explorer** (U+E838; macOS `Show in Finder`, Linux `Show in
Files`), **Copy path** (U+E8C8; report `Path copied.`), and **Delete download…** (U+E74D, library
downloads) or **Remove from list** (U+E711, chosen files)].

- Use chat model (`UseModel`): busy check; stop engine; set `model`; set projector; redraw; toast
  **Investigation model set** / `{Models.Name}`. Use embedding: set `embedding`; toast **Semantic
  retrieval on** / `{title}`.
- Import (`Choose a GGUF file…`): pick .gguf; not readable → `That file is not a readable GGUF model.`;
  add to `imports`; look again; speech → UseForRecordings; embedding → set `embedding`, toast
  **Semantic retrieval on** / `{file name}`; else UseModel.
- Delete: confirm **Delete {title}?** / `This permanently removes {Bytes} from disk. You can download it
  again later.` / **Delete** → `models.Delete`; clear settings pointing to it; toast **Deleted** /
  `{Bytes} freed.` Only Red String's own downloads can be deleted; files in other apps' folders never.
- Remove from list: if it is the model in use (busy check) stop and clear; remove from `imports`.

#### 11.9.4 Empty state

MainSide(main, side, 340). Main Card(20) of Column(12): glyph U+E950 30 red; Head `No models found in the
usual places` 21; Text 14 muted `Red String looked on {fixed drives joined " and "} for Ollama, LM
Studio, Hugging Face and Unsloth, and in its own downloads. If you keep models somewhere else, add that
folder; otherwise download one picked for this PC.`; Row [**See picks for this PC** (primary →
Recommended), **Add a folder or drive** (→ Places page), **Choose a GGUF file…** (import)]; Column(6)
[Label muted `Where it looked · {s:0.0} s`; for Ollama, LM Studio, Hugging Face, Unsloth: Split of
Column(2)[Text 13.5 name, Text 12 muted its known place or default path] and Label muted `No GGUF files`
(a place exists) or `Not installed`; then `Drives` / `{fixed drives joined ", "} · 4 levels` / `Nothing
matching`]. Side Column(12) of two Cards: Head 16 `Already use another app?` + Text 13 soft `Ollama, LM
Studio and Unsloth keep their models in their own folders. If you moved them, Red String reads the new
place from the app's settings or OLLAMA_MODELS. If it still missed them, add the folder: the models are
used where they are and nothing is copied.`; Head 16 `Kept on a USB or network drive?` + Text 13 soft
`Those are only searched once you add them, so a sleeping disk never slows Models down. When the drive is
unplugged its models are hidden, not forgotten.`

#### 11.9.5 Places page

Shown in place of the Library tab body. MainSide(main, side, 320).
- Breadcrumb Row(6): links `Models` › `Library` (both return to the Library) › Text 13 soft `Places`;
  Head `Where to look for models` 26; Text 14 soft `Red String finds Ollama, LM Studio, Hugging Face and
  Unsloth on every fixed drive by itself. Add any other folder or drive here.`
- Card(18): Head 16 `Add a folder or a whole drive`; Split of a text box (placeholder `A folder, such as
  D:\Weights` (macOS `/Volumes/Models`, Linux `/mnt/models`), accessible name `Folder to add`; Enter
  adds) and Row [**Choose folder…**, **Add** (primary)]; Flow(8) of Text 13 muted `Or a whole drive:`,
  one Act per ready removable or network drive not yet added (`{root} · {label or "Drive"} (USB|network)`;
  macOS: `/Volumes/*`; Linux: mounts under `/media`, `/run/media`, `/mnt`), and Text 12.5 muted `{fixed
  drives} {is|are} already covered`.
  AddPlace(path): trimmed of spaces and quotes; missing → toast warning **That folder was not found** /
  path; a drive root goes to `places-drives` (swept, depth 4), any other folder to `places` (read, depth
  6); it is removed from `places-hidden`; report `Looking in {path}.`; look again (forced for a drive).
- `Folders you added` (SectionTitle with Label muted `Looked through to 6 levels deep`): `None yet.` or a
  Card(14) per added folder or drive: Split of Column(3)[Text 14 path, Text 12.5 muted `{n models} ·
  {Bytes} · {first three titles}` or amber `Drive not connected · models from the last look are hidden
  until it's back`] and **Remove** (forgets it, looks again).
- `Found by itself` (Label muted `Fixed drives {list} · 4 levels deep, system folders skipped`): a
  Card(14) per automatic place except the library: Split of Column(3)[Text 14.5 name, Text 12.5 muted
  path + ` ({why})` for an environment variable] and Row(10)[Text 13 soft `{n models} · {Bytes}` or
  `Nothing yet`, an expand IconButton (U+E70D / U+E70E, `Show what it found` / `Hide what it found`),
  **Hide** (adds to `places-hidden`, looks again)]. Expanded: Text 13 soft titles joined ` · `, and
  Text 12.5 muted: Ollama `Read from Ollama's manifests; each name points at its weight file in blobs.
  Nothing is copied or moved.`; LM Studio from settings `The folder named in LM Studio's own settings.`;
  Hugging Face `Hugging Face's download cache, read where it is.`; Unsloth `Unsloth Studio's exports, and
  unsloth repos in the Hugging Face cache.`
- `Also seen while looking` (only with suggestions): a Card(14) each: Split of Text 13.5 soft `{path} has
  {n GGUF files} ({Bytes}) that belong to no app` and Row[**Add {path}** (primary, AddPlace), **Not
  now** (adds to `places-dismissed`)].
- With hidden places: Card(14) of Text 13.5 soft `Hidden: {n places}` and per path Split(Text 12.5
  muted path, **Show again** (removes it from `places-hidden`, looks again)).
- Side: Card of Label `How looking works` and Text 13 soft lines `Each app's own folders first: its
  default, its environment variable, and the folder its settings name.`, `Then a shallow pass over every
  fixed drive for those apps' folders, skipping Windows, Program Files, recycle bins and code folders.`,
  `What it found is remembered. Next time only folders that changed are read again, so opening Models is
  instant.`, `USB and network drives are only searched when you add them.`; Card of Label `Hide vs
  remove` and Text 13 soft `Hide stops looking in a found place. Remove forgets a folder you added.
  Neither touches a file.` macOS and Linux word the second line for their own system folders.

### 11.10 Discover tab

Column(14): search box (placeholder `Search Hugging Face: model, publisher or repository`, accessible
name `Search Hugging Face`, submit on Enter/magnifier); Flow(6) of Label `Try` and small buttons
`unsloth`, `bartowski`, `ggml-org`, `LiquidAI`, `Qwen`, `embedding` (fill and search);
MainSide(left, details, 540, sideFirst = true).
- Left Column(10): Split(Head(heading, 17), progress ring 18 while searching); results in a scroller
  (max height 620, padding right 14). Heading `Popular GGUF releases` (empty query) or `{n} results
  for “{term}”`. Error → Card of Column(8) [Text 13.5 red `Couldn't reach Hugging Face. {msg}`; Act
  **Try again**]. No hits → Text `No GGUF repositories match.` Each hit Tile: Column(3) [Text(owner,
  12, muted); Head(repo name, 15) max 2; Text 12 muted `↓ {Short(downloads)}   ♥ {Short(likes)}` + `
  {Ago(updated)}` (three spaces before each)]; chosen: `#2B1B17`, border yarn. Click → inspect.
  First visit searches the stored query automatically. A new search cancels the previous one.
- Details Column(10): nothing chosen → Empty(U+E896, `Choose a repository`, `Its quantizations appear
  here with download size and whether each one fits this PC.`). Else Split of Column(2) [Label(owner);
  Head(name, 21)] and IconButton U+E8A7 `Open on Hugging Face` (`https://huggingface.co/{repo}`); while
  reading: Row(10) [ring 18, Text `Reading weights…`]; no weights → Text `No complete GGUF weights here.`;
  projector available → checkbox (checked) `Include vision / audio projector (+{Bytes})` (prefers F16,
  Q8_0 or BF16); per weight Card(12) Split of Column(5) [Row(8): Head(quant or clean name, 16), `Best
  fit` filled green chip (the largest weight that fits on the GPU, else Q4_K_M), `{n} parts` chip;
  Row(8): Text(Bytes, 13, soft), fit chip] and a button: `On this PC` (U+E73E, disabled) / `Downloading`
  (disabled) / `Download` (U+E896; primary for best fit; disabled when too large) → Fetch. Accessible name
  `Download {quant}`. Details refresh when the running-download count or library size changes.

---

## 12. Research log

Section `Research log`. Runs from `desk.Runs()`.

- PageTitle `Research log` / `Every tool call, excerpt and validation failure, as it happened`.
- None → Empty(U+E9D9, `No runs yet`, `Start an investigation and each step is recorded here.`,
  [**Open the desk** primary]).
- Else MainSide(trace card, run list, 330) (trace on the left).
- Run list Column(8): Tile per run: Column(5) [Split(Row(7): Dot(tone) + Label(state, tone); Label
  Ago(date) or empty); Head(topic, 15) max 2]; accessible name `{topic}, {state}`; chosen: `#2B1B17`,
  border yarn. Tone: Completed/Graded green, Failed red, Working amber, other muted.
- Trace Card(20) Column(10), refreshed live (only when the trace length changes): Column(6) [Row(8):
  filled Chip(state, tone), Chip(model); Head(topic, 24)]; then one element per non-empty trace line:
  - starts with `{` and parses as JSON → Card(11), margin left 20: Column(3) [Label amber `Source
    {source} · {Domain}`; Text(Title, 14); Text(excerpt, 13, muted) max 3]. If it does not parse, fall
    through.
  - `{tool} · {rest}` where tool is a research tool key → Row(10) [filled blue Chip(tool); Text(rest,
    14)].
  - starts with `Research `, `Drafting` or `Correcting` → Text 14 ink SemiBold.
  - otherwise Text 13 muted, margin left 20. All text lines selectable.

---

## 13. Platform mapping

| Windows | macOS | Linux |
|---|---|---|
| Title bar drawn by the app (`ExtendsContentIntoTitleBar`) | `titlebarAppearsTransparent`, `fullSizeContentView`, hidden title | `Gtk.HeaderBar` replaced by a custom 44-tall bar (CSD) |
| InfoBar toast | custom SwiftUI overlay matching tokens | custom `Gtk.Revealer` overlay matching tokens |
| ContentDialog | sheet-like custom modal (not NSAlert) with the same layout and colours | `Adw`-free custom `Gtk.Window` modal with the same layout |
| SelectorBar | custom segmented row with the underline indicator | custom row of toggle buttons with indicator |
| Expander | custom disclosure card | `Gtk.Expander` restyled |
| FileSavePicker / FileOpenPicker / FolderPicker | NSSavePanel / NSOpenPanel | `Gtk.FileDialog` (portal) |
| Launcher.LaunchUriAsync | NSWorkspace.open | `Gtk.UriLauncher` / `gio open` |
| explorer.exe /select | NSWorkspace.activateFileViewerSelecting | `org.freedesktop.FileManager1.ShowItems` |
| Clipboard | NSPasteboard | `Gdk.Clipboard` |
| Windows Hello | LocalAuthentication | PAM |
| Shell_NotifyIcon + balloons | NSStatusItem + UNUserNotificationCenter | StatusNotifierItem + org.freedesktop.Notifications |
| Windows OCR / Pdf / MediaTranscoder | Vision / PDFKit / AVFoundation | Tesseract / Poppler / GStreamer |
| UISettings.AnimationsEnabled | `accessibilityDisplayShouldReduceMotion` | `gtk-enable-animations` |
| Segoe Fluent Icons | SF Symbols | bundled symbolic SVGs |

Text that names Windows features ("Windows Hello", "notification area", "this PC", "File Explorer")
uses the `.macos` / `.linux` variants in en.json. Those variants are proposals (see Section 14).

---

## 14. Ambiguities and quirks found in the Windows source

These are copied faithfully above unless noted; the owner should confirm whether to keep them.

1. **Confirm dialogs default to "Keep".** The red/default button in every confirmation is **Keep**, and
   the destructive button is plain. Deliberate safety choice? Kept as is.
2. **Timer vs button wording.** Automatic refresh reports `{n} new articles` (no full stop, no singular);
   the button reports `1 new article.` / `{n} new articles.`
3. **Discover "Download" accessible name.** The code sets it to `button.Name + "Download " + quant`;
   `Name` is empty, so the name is `Download {quant}` even when the button says `On this PC` or
   `Downloading`. Specified as `Download {quant}`.
4. **Library "Use" accessible name** is built from the button's content: `Use {title}`, `Selected
   {title}`, `Turn off {title}`.
5. **Title-bar date** is computed once at startup and is formatted with the current culture on Windows;
   the spec fixes English names.
6. **Number formats** (`N0`, `0.0`) follow the Windows user locale; the spec fixes en-US.
7. **Banner clipping.** WinUI does not clip the gradient overlay to the rounded corners; ports should
   clip (visually identical except for a sub-pixel corner).
8. **Theme shadow** on board papers has no exact CSS/Core Animation equivalent; `tokens.shadow.boardPaper`
   is an approximation.
9. **Cork texture** depends on .NET's seeded Random. Shipping a PNG generated on Windows is the safest way
   to get identical pixels; the algorithm is given in 9.7.
10. **WinUI defaults** (disabled colours, pressed foreground, toggle/checkbox/progress accent
    `#E8594F`, Warning toast background `#433519`, tooltip look) are not set by the app; values in
    tokens are the WinUI 3 dark defaults as best known and should be checked against a screenshot.
11. **Toggle state text.** Most toggles show WinUI's default `On`/`Off` next to the switch; feed toggles
    show none; the Confidential toggle shows its own texts.
12. **pressroom.png** in Assets is not referenced by any code (only darkroom.png and processor.png are
    used). It need not be ported.
13. **Recommended tab "This PC" bar**: the in-use marker is drawn over the balanced segment from the left;
    when the model in use needs more than the balanced pick, the marker covers it.
14. **Platform wording** variants (`.macos`, `.linux`) in en.json were written for this spec and are
    not in the Windows app; confirm them. Where only a Windows text exists (e.g. some Safekeeping texts
    on Linux), the Windows text with "PC" is used until confirmed.
15. **New investigation** is a Job, so the spinner and Cancel show while the dialog is merely open.
16. **Investigate on a story** passes the story title as the brief; on a lead it passes the anchor words.
17. **Board drag vs click.** WinUI raises Tapped only for a press without movement; ports must not open
    the evidence dialog after a drag.
