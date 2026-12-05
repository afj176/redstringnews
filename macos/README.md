# Red String News for macOS

The native macOS app is written in Swift with SwiftUI, for macOS 14 or later. It follows `../shared/` exactly; the Windows app is the reference.

- `Sources/NewsroomKit` is the core: memory, models, research and investigations.
- `Sources/RedStringNews` is the SwiftUI app.
- `Sources/RedStringUI` holds the plain-Swift parts of the interface.
- `Sources/Checks` runs the shared checks.
- `Sources/CSQLite` compiles in SQLite 3.54.1 and sqlite-vec 0.1.9.

## Build and run (on a Mac with Xcode 16 or later)

```sh
bash sync-shared.sh                 # copy ../shared into the package resources
swift run Checks                    # the 52 shared checks
swift run RedStringNews             # the app
./build.sh 1.0.0 dist               # universal .app in a .dmg
```

- NewsroomKit and Checks also build on Linux (Swift 6), which is how they are checked without a Mac.
- Data is kept in `~/Library/Application Support/RedStringNews`, or in `REDSTRING_HOME` if that is set.
