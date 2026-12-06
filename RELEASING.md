# Releases and the website

## Releasing

Every pull request needs exactly one version label. The **Checks** workflow creates the labels the first time it runs.

| Label | When merged |
|---|---|
| `version:major` | 1.4.2 → 2.0.0, for changes that break something |
| `version:minor` | 1.4.2 → 1.5.0, for new features |
| `version:patch` | 1.4.2 → 1.4.3, for fixes |
| `version:none` | no release, for the website, docs and pipelines |

When a labelled pull request is merged into `main`, the **Release** workflow does the following:

1. Raises the newest `v*` tag. The first release is `v0.0.1`, `v0.1.0` or `v1.0.0`, depending on the label.
2. Builds every platform with that version.
3. Publishes a GitHub release with `SHA256SUMS.txt`.

You can also run **Release** by hand from the Actions tab.

The file names never change between releases, so the website can always link to `/releases/latest/download/<file>`:

| Platform | Files | Built by |
|---|---|---|
| Windows | `RedStringNews-windows-x64-setup.exe` (installer), `RedStringNews-windows-x64.zip` | `windows/package.ps1 -Version <version> -Out <out-dir>` (needs Inno Setup 6) |
| macOS | `RedStringNews-macos-universal.dmg` | `macos/build.sh <version> <out-dir>` |
| Linux | `RedStringNews-linux-x86_64.AppImage`, `RedStringNews-linux-amd64.deb`, `RedStringNews-linux-x86_64.tar.gz` | `linux/build.sh <version> <out-dir>` |

The macOS and Linux jobs skip themselves until their `build.sh` exists. While a file is missing from the latest release, the website shows that platform as "Coming soon".

The Windows installer (`windows/installer/RedStringNews.iss`) installs for the current user without an administrator prompt, into `%LOCALAPPDATA%\Programs\Red String News`, with a Start menu entry and an uninstaller. A newer installer replaces an older version, and neither it nor the uninstaller touches the newsroom's data in `%LOCALAPPDATA%\RedStringNews`. The installer is not signed yet, so Windows SmartScreen warns the first time it runs; signing it needs a code-signing certificate.

To sign and notarize the macOS build, add these repository secrets:

- `MACOS_CERTIFICATE` (a base64 .p12)
- `MACOS_CERTIFICATE_PASSWORD`
- `APPLE_ID`
- `APPLE_TEAM_ID`
- `APPLE_APP_PASSWORD`

## The website (redstringnews.com)

`sites/` is a static site. The **Website** workflow publishes it to GitHub Pages on every push to `main` that changes it, and fills in the repository name for the download links.

One-time setup:

1. **GitHub:** go to Settings → Pages and set **Source** to **GitHub Actions**. Set the custom domain to `redstringnews.com` (`sites/CNAME` already holds it), then tick **Enforce HTTPS** once the certificate is issued. To keep anyone else from claiming the domain, verify it under your account's Settings → Pages.
2. **Namecheap:** go to Domain List → redstringnews.com → Advanced DNS. Remove the parking records and add these:

| Type | Host | Value |
|---|---|---|
| A | @ | 185.199.108.153 |
| A | @ | 185.199.109.153 |
| A | @ | 185.199.110.153 |
| A | @ | 185.199.111.153 |
| AAAA | @ | 2606:50c0:8000::153 |
| AAAA | @ | 2606:50c0:8001::153 |
| AAAA | @ | 2606:50c0:8002::153 |
| AAAA | @ | 2606:50c0:8003::153 |
| CNAME | www | `<your-github-user>.github.io.` |

DNS can take up to a day to spread. GitHub issues the HTTPS certificate after the records resolve.
