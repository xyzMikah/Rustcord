<p align="center"><img src="assets/showoff.png" width="760" alt="Rustcord's settings inside Discord"></p>

<h1 align="center"><img src="assets/icons/rustcord-logo.png" width="40" alt=""> Rustcord</h1>

<p align="center">The Discord mod for Discord's new desktop app, written in Rust.<br>
<a href="https://github.com/xyzMikah/Rustcord/releases/latest/download/RustcordInstaller.exe"><b>Download</b></a> · <a href="https://xyzmikah.github.io/Rustcord/plugins.html">Plugins</a> · <a href="https://xyzmikah.github.io/Rustcord/faq.html">Support &amp; FAQ</a></p>

## Features

- **Settings inside Discord**, laid out like Vencord's: Rustcord, Plugins, Themes, Updater and Backup & Restore.
- **Themes**: Rustcord Red built in, or drop your own into `%LOCALAPPDATA%\Rustcord\themes`.
- **Plugins**, each with a switch and its own settings.
- **One small installer** to install, repair, reinstall or uninstall. Rustcord puts itself back after Discord updates.

## Install

1. Download [`RustcordInstaller.exe`](https://github.com/xyzMikah/Rustcord/releases/latest/download/RustcordInstaller.exe).
2. Run it and press **Install**. Discord closes and reopens with Rustcord.
3. Find Rustcord in Discord's settings.

To remove it, run the installer again and press **Uninstall**.

<details>
<summary><b>Building from source</b> (for developers; most people should use the installer)</summary>

<br>

Needs Windows and Rust 1.85 or newer with the MSVC toolchain.

```powershell
git clone https://github.com/xyzMikah/Rustcord
cd Rustcord
.\scripts\make-release.ps1
```

This builds Rustcord, then the installer that carries it, into `dist\RustcordInstaller.exe`. For quick testing, `cargo build --release --workspace` and then `.\target\release\rustcord.exe install` puts a build straight into Discord (`rustcord uninstall` undoes it).

</details>

## Supported

Discord's new desktop app on Windows. Not the old Electron app, the browser or mobile.

## Badges

Badges show on your Discord profile for everyone using Rustcord.

| | Badge | Who gets it |
|:---:|---|---|
| <img src="docs/badges/contributor.png" width="24" alt=""> | **Contributor** | People whose code is added to Rustcord itself |
| <img src="docs/badges/addon.png" width="24" alt=""> | **Add-on Maker** | Anyone whose plugin or theme is approved and added |
| | **Supporter** | People who [support Rustcord](https://github.com/sponsors/xyzMikah) get a badge with a picture they choose; send it with a [badge request](https://github.com/xyzMikah/Rustcord/issues/new?template=badge.yml) |

## Credits

Layout and sidebar icons follow [Vencord](https://github.com/Vendicated/Vencord) (GPL-3.0). Rustcord is licensed under [GPL-3.0-or-later](LICENSE).

> [!WARNING]
> Client mods are against Discord's Terms of Service. Discord doesn't usually act on them, but use Rustcord at your own risk.
>
> Rustcord loads itself into Discord, so some antivirus software may flag it. Only download Rustcord from this repository or its website.
>
> Rustcord is not affiliated with or endorsed by Discord Inc.
