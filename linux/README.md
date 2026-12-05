# Red String News for Linux

The native Linux app is written in Rust with GTK 4. It follows `../shared/` exactly; the Windows app is the reference.

- `newsroom/` is the core: memory, models, research and investigations.
- `redstring/` is the GTK 4 app (binary `redstringnews`).
- `checks/` runs the shared checks.

## Build and run

You need Rust and the GTK 4, SQLite and OpenSSL development files (Ubuntu: `libgtk-4-dev libsqlite3-dev libssl-dev pkg-config`).

```sh
cargo run -p checks          # the 52 shared checks
cargo run -p redstring       # the app
./build.sh 1.0.0 dist        # AppImage, .deb and .tar.gz
```

- Data is kept in `$XDG_DATA_HOME/RedStringNews` (`~/.local/share/RedStringNews`), or in `REDSTRING_HOME` if that is set.
- In development, the shared files are read from `../shared` (`REDSTRING_SHARED` overrides this).
