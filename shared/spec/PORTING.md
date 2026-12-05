# How the macOS and Linux ports are built and checked

## Building in WSL (this PC)
Run scripts with `wsl -d Ubuntu -u <your-user> -- bash /mnt/.../script.sh`. Write a script file and run that; passing
`bash -c '...'` through Git Bash mangles `$` variables and paths. Set `MSYS_NO_PATHCONV=1` in Git Bash first.

- Rust: `. ~/.cargo/env; export CARGO_TARGET_DIR=~/rsn-target; cd /mnt/<drive>/<path>/redstringnews-app/linux; cargo build`
- Swift: `. ~/.local/share/swiftly/env.sh; cd /mnt/<drive>/<path>/redstringnews-app/macos; bash sync-shared.sh; swift build --scratch-path ~/rsn-swift-build`
  Only NewsroomKit and Checks build on Linux. The SwiftUI app target builds on macOS only (CI or a Mac).

## Layout
- `linux/newsroom` — core library crate. `linux/checks` — check runner. `linux/redstring` — GTK 4 app (binary `redstringnews`).
- `macos/Sources/NewsroomKit` — core library. `macos/Sources/Checks` — check runner. `macos/Sources/RedStringNews` — SwiftUI app.
- `macos/Sources/CSQLite` — SQLite 3.54.1 + sqlite-vec 0.1.9 compiled in (FTS5 on). Rust uses rusqlite `bundled` + the `sqlite-vec` crate 0.1.9.

## Module map (both ports use the same names, mirroring windows/Newsroom)
| Windows file | Rust module (newsroom::) | Swift file (NewsroomKit) |
|---|---|---|
| Desk.cs, Holdings.cs | desk, holdings | Desk.swift, Holdings.swift |
| Memory.cs, Semantic.cs | memory, semantic | Memory.swift, Semantic.swift |
| Backup.cs, Exports.cs, Snapshots.cs, Imports.cs, Protection.cs, Sample.cs | backup, exports, snapshots, imports, protection, sample | same names .swift |
| json encoding (shared/spec/json-encoding.md) | dotnet_json | DotnetJSON.swift |
| Models.cs, Gguf.cs, Machine.cs, Devices.cs, Sensors.cs, Advisor.cs, Trial.cs | models, gguf, machine, devices, sensors, advisor, trial | same names .swift |
| Wire.cs, Research.cs, Records.cs, Investigator.cs, Facts.cs, Connections.cs, Discovery.cs | wire, research, records, investigator, facts, connections, discovery | same names .swift |
| shared files loader | shared (tokens, strings, prompts, fixtures) | Shared.swift |

Every public C# type and method gets the same name in each port (snake_case in Rust, lowerCamelCase in Swift) so a reviewer can line them up.

## Rules
- Follow `shared/spec/*.md`, `shared/spec/decisions.md` and `shared/spec/json-encoding.md`. When the spec is unclear, read the C# in `windows/` — it is the reference. Never change anything under `windows/` or `shared/` except to fix a spec error (and say so).
- Load prompts, strings, tokens and fixtures from `shared/` at run time (Linux: next to the binary in `../share/redstringnews/`, or `$REDSTRING_SHARED`, falling back to the repo's `shared/` in development; macOS: the bundle's resources, `Bundle.module` for NewsroomKit).
- Same User-Agent strings, same endpoints, same pacing, same limits, same messages.
