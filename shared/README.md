# Parity: one product, three native apps

Red String News ships as three separate native apps that must look and behave the same:

| Platform | Folder | Language and toolkit |
|---|---|---|
| Windows | `windows/` | C# (.NET 10), WinUI 3 |
| macOS | `macos/` | Swift, SwiftUI with AppKit where needed |
| Linux | `linux/` | Rust, GTK 4 with the app's own CSS (no system theme) |

Each app is written in its own language and shares no code with the others. What they share is this folder. Anything here is the single source of truth. Each app either loads it at build time or follows it exactly.

| Path | What it is | How the apps use it |
|---|---|---|
| `design/tokens.json` | Colours, fonts, sizes, spacing, radii, control states | Generated into each app's theme. Never hard-code a colour. |
| `design/layers.json` | The layers strings are drawn in on the board: each layer's colour and the relation families in it (spec/board.md 1) | Loaded as-is (Windows embeds it). |
| `strings/en.json` | Every visible word in the interface | Loaded by macOS and Linux. Windows is the reference the file was taken from. |
| `prompts/*.txt` | Every prompt, system message and tool description sent to a model | Embedded byte-for-byte. A model must see the same words on every OS. |
| `ontology/*.json` | The relation tree, the wordings that name relations, kinds of party and industries | Loaded as-is (Windows embeds them). Facts are stated in these terms. |
| `patterns/*.json` | The connection patterns: what each kind of connection looks like, as data (spec/patterns.md) | Loaded as-is (Windows embeds them). Every engine runs them the same way. |
| `fixtures/patterns/*.json` | Facts each pattern is proven on, with the links it must find | Read by the check runners (checks.md 3a). |
| `breakers/*.json` | The breakers: reasons a connection may not hold, with their weights, words and dismissal reasons; some written in code, most as rules in the pattern language (spec/breakers.md) | Loaded as-is (Windows embeds them). |
| `fixtures/breakers/*.json` | Facts, sources and rulings each breaker is proven on, with the lines it must write | Read by the check runners (checks.md 3b). |
| `lenses/*.json` | The questions an investigator asks (lenses) and the institutions, kinds of ownership and places they are asked of (domains) (spec/packs.md 5) | Loaded as-is. A case's questions become its follow-ups. |
| `guide/guide.json` | Know your desk: the things the app can do, in groups, and the tips shown once (spec/guide.md) | Loaded as-is (Windows embeds it). |
| `packs/<id>/` | The domain packs that come with the app: patterns, breaker rules, domains and lenses for one field, with their fixtures (spec/packs.md) | Loaded as-is, like the patterns. Editors import more packs of the same form. |
| `fixtures/packs/<name>/` | Sample pack folders, one good and some that break a rule | Imported by the check runners (checks.md 3c). |
| `fixtures/predict/*.json`, `fixtures/brainstorm/*.json` | Small graphs with the ties expected to be predicted, and a model's brainstorm with what the facts bear out (spec/learn.md 5) | Read by the check runners. |
| `stories/settle.json` | The steps that would settle a connection, by pattern and by relation family (spec/stories.md 5) | Loaded as-is. |
| `fixtures/stories/*.json` | Links of a case with the hypotheses, competing accounts, settle steps and sceptic's doubts expected (spec/stories.md 8) | Read by the check runners. |
| `fixtures/whynot/*.json` | Facts and sources with the paths between two parties and what stopped each one (spec/board.md 5) | Read by the check runners. |
| `harvest/sources.json` | The hosts of the public record of enforcement whose sources the scheme harvester reads (spec/harvest.md 2) | Loaded as-is. |
| `fixtures/harvest/*.json` | Fictional enforcement records with the model's answer and the scheme template expected (spec/harvest.md 9) | Read by the check runners. |
| `schema/desk.sql` | The SQLite database | Created identically, so a backup made on one OS restores on another. |
| `fixtures/` | The sample case, the test story and the check data | Loaded as-is. |
| `spec/*.md` | Exact behaviour: data, models, research, interface, checks | Followed exactly. |

## Rules

1. **Windows is the reference.** If Windows changes, the same change goes into `shared/`, macOS and Linux in the same pull request. A pull request that changes behaviour on one platform only is incomplete.
2. **Same words and same numbers.** Text, limits, thresholds, scoring formulas, pacing intervals, User-Agent strings and file formats come from `shared/` or the spec, never from memory.
3. **Same data.** Same database schema, same settings keys, same backup and export formats, same folder layout (adjusted only for where each OS keeps app data).
4. **Same checks.** Every app has a check runner that prints the same `PASS <name>` lines in the same order (`spec/checks.md`). CI runs all three on every pull request.
5. **Native where the OS differs, same in what the user sees.** Platform services are swapped for their native equivalents and keep the same behaviour:

| Area | Windows | macOS | Linux |
|---|---|---|---|
| Notification area | Shell tray icon | Menu bar extra | StatusNotifierItem (tray) |
| Lock | Windows Hello | Touch ID or the login password (LocalAuthentication) | The account password (PAM) |
| File encryption | EFS | Data protection keychain key plus encrypted files | An encrypted folder keyed to the user keyring (libsecret) |
| Text in scans | Windows.Media.Ocr | Vision framework | Tesseract, when installed |
| Model runtime | llama.cpp CUDA / Vulkan / CPU | llama.cpp Metal | llama.cpp CUDA / Vulkan / CPU |
| Data folder | `%LOCALAPPDATA%\RedStringNews` | `~/Library/Application Support/RedStringNews` | `$XDG_DATA_HOME/RedStringNews` (`~/.local/share/RedStringNews`) |

When a native equivalent cannot match exactly, `spec/` records the difference and why. Nothing differs silently.
