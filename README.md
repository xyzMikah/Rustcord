<p align="center"><img src="assets/icons/rustcord-logo.png" width="128" alt="Rustcord"></p>

<h1 align="center">Rustcord</h1>

<p align="center">The Discord mod for Discord's new desktop app, written in Rust.</p>

<p align="center"><a href="https://xyzmikah.github.io/Rustcord/download.html"><b>Download</b></a> · <a href="https://xyzmikah.github.io/Rustcord/plugins.html">Plugins</a> · <a href="https://xyzmikah.github.io/Rustcord/faq.html">Support &amp; FAQ</a></p>

## What it does

- **Settings inside Discord:** a Rustcord category in Discord's settings with Rustcord, Plugins, Themes, Updater and Backup & Restore pages, laid out like Vencord's.
- **Themes:** Rustcord Red is built in and on by default; more themes go in `%LOCALAPPDATA%\Rustcord\themes`.
- **Plugins:** each turned on with a switch, with its own settings.
- **Easy install:** one small installer with Install, Repair, Reinstall and Uninstall. If a Discord update undoes Rustcord, it puts itself back.

Rustcord works with Discord's new desktop app on Windows. It doesn't work with the old Electron app, in a browser, or on mobile.

## Install

Download `RustcordInstaller.exe` from the [download page](https://xyzmikah.github.io/Rustcord/download.html) or the [latest release](https://github.com/xyzMikah/Rustcord/releases/latest), run it, and press **Install**.

## Build

Needs Rust 1.85 or newer on Windows (MSVC).

```powershell
.\scripts\make-release.ps1
```

This builds Rustcord, then the installer that carries it, into `dist\RustcordInstaller.exe`. For development, `cargo build --release --workspace` builds everything, and the command-line tool can install a build directly:

```powershell
.\target\release\rustcord.exe install     # undo with `rustcord uninstall`
rustcord doctor                           # find Discord, the loader and logs
rustcord sigs scan                        # what Rustcord finds in this Discord build
```

| Crate | What it is |
|---|---|
| `rustcord-loader` | The DLL loaded into Discord: settings pages, plugins, themes |
| `rustcord-launcher` | Finds Discord, injects the loader, installs the launcher shim |
| `rustcord-shim` | Stands in for Discord's launcher so Discord starts through Rustcord |
| `rustcord-installer` | The installer window |
| `rustcord-cli` | The `rustcord` command-line tool |
| `rustcord-sigs` | Finds what Rustcord needs inside each Discord build |
| `rustcord-hook` | Function hooks |
| `rustcord-shared` | Paths, logs, settings and theme parsing used by the rest |

## Badges

People who make plugins or themes for Rustcord, or help build it, get their own badge on their Discord profile. Badges are listed in [`docs/badges.json`](docs/badges.json).

## Credits

- Layout, settings pages and icons follow [Vencord](https://github.com/Vendicated/Vencord) (GPL-3.0); the sidebar icons in `assets/icons` are Vencord's.
- Reverse-engineering strategies were informed by reading Sunbird (EUPL-1.2); no code is shared.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).

Client mods are against Discord's Terms of Service, and injecting code into Discord can trigger antivirus software. Use Rustcord at your own risk. Rustcord is not affiliated with or endorsed by Discord Inc.
