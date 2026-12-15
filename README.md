<p align="center">
  <img src="crates/app/assets/loftbar.png" width="112" alt="Loftbar">
</p>

<h1 align="center">Loftbar</h1>

<p align="center">
  A folder panel for the Windows 11 desktop: your folders live at the edge of the screen, and the desktop stays clean.
</p>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9PFFZ0F0TV2S?mode=direct"><img src="https://get.microsoft.com/images/en-us%20dark.svg" width="200" alt="Get Loftbar from Microsoft Store"></a>
</p>

<p align="center">
  <a href="https://github.com/Kushisusumita/loftbar/actions/workflows/ci.yml"><img src="https://github.com/Kushisusumita/loftbar/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/Kushisusumita/loftbar/releases/latest"><img src="https://img.shields.io/github/v/release/Kushisusumita/loftbar?label=release" alt="Latest release"></a>
  <a href="https://github.com/Kushisusumita/loftbar/releases"><img src="https://img.shields.io/github/downloads/Kushisusumita/loftbar/total" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/Windows-11-0078D4" alt="Windows 11">
  <img src="https://img.shields.io/badge/Rust-1.100%2B-orange" alt="Rust 1.100+">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Kushisusumita/loftbar" alt="MIT License"></a>
</p>

---

Loftbar puts the folders you use on a slim glass panel at the top (or the left, or the right) of the
screen. The panel hides itself and slides out when the pointer rests at the edge. Click a folder and a
small window shows what is inside: open, rename, move and delete without ever opening File Explorer.
It runs in the background: no main window, no taskbar button, nothing in Alt+Tab.

<p align="center">
  <img src=".github/screenshots/gallery.webp" alt="The panel at the top of the screen, with a folder of pictures open in large tiles">
</p>

<table>
  <tr>
    <td width="33%"><img src=".github/screenshots/details.webp" width="100%" alt="A folder shown as a table, with the menu that chooses how it is shown"></td>
    <td width="33%"><img src=".github/screenshots/side.webp" width="100%" alt="The panel at the left edge of the screen, in another tint"></td>
    <td width="33%"><img src=".github/screenshots/icons.webp" width="100%" alt="Choosing an icon for a folder, or a picture of one's own"></td>
  </tr>
</table>

## Features

- **A panel that stays out of the way.** Hides by itself, comes out when the pointer rests at the screen
  edge (for how long is yours to set, so reaching for a browser tab does not summon it), and steps aside
  for full-screen games and presentations, on whichever monitor they run. It can be told to come out
  only while the desktop is in front. Top, left or right; flush with the edge or floating. Long names
  are cut short on the panel, and a tooltip says them in full.
- **Every monitor.** The panel comes out on the monitor whose edge the pointer rests on, and keeps
  off an edge that another monitor lies beyond, so the pointer crosses from screen to screen freely.
- **Folder windows.** Nested navigation with breadcrumbs, the icons File Explorer shows for your files
  and programs, thumbnails for pictures and videos, rename in place, move, delete into the Windows
  Recycle Bin, and the Windows Properties window one click away. Pick several entries with Ctrl or
  Shift and copy, move or delete them together. Rest the pointer on an entry for its whole name, kind,
  size and date, or on a place in the path for the whole way to it; a button after the path copies it.
- **Copy, cut and paste.** Ctrl+C, Ctrl+X and Ctrl+V work through the clipboard Windows itself uses,
  so a file copied in a folder window is pasted in File Explorer and the other way round. What was cut
  is shown paler until it is pasted.
- **A look without opening.** The space bar shows the entry the keyboard is on in a window of its own:
  a picture whole, the first lines of a text, or what is known of anything else. The arrows go on to
  the next entry and the look goes with them. No program is started for it, and nothing of another
  program's is asked to draw your files.
- **Drag and drop, the way Windows does it.** Drag entries out of a folder window to the desktop, into
  File Explorer or onto any program that takes files. Drop files on a folder of the panel, on a folder
  in a folder window or on the window itself, and they go there: Windows moves or copies them, with
  its own Ctrl, Shift and right-button rules. A copy that is still under way is seen through when the
  program is closed. Hold files over a folder of the panel for a moment and it opens under them.
- **Five ways to look at a folder.** Icons of any size, where pictures and videos show a picture of
  themselves; a list, names in columns that run down and on to the right, the most names in the least
  room; a table with the date, kind and size of every entry, whose column titles order the folder;
  columns, as in the Finder of a Mac, where every folder on the way down keeps a column of its own
  beside what is in it; or a mosaic, a wall of pictures in which each keeps its own proportions. The
  menu of views holds the size of the icons or of the pictures, and how close the lines stand; Ctrl
  and the wheel change the same. A folder of thousands of entries opens at once and scrolls smoothly:
  only what is in view is drawn and fetched. Hidden items can be shown (Ctrl+H) and file name
  extensions put away.
- **Keeps up with the disk.** A folder window shows what its directory holds now, not what it held
  when it was opened. A panel folder whose directory was renamed or moved on its drive is followed
  there, by whatever program it was moved. One whose directory has been deleted leaves the panel and
  the list; one on a drive that is not connected waits for the drive.
- **Find and sort.** Search a folder and everything below it as you type, and get the answer at once:
  the names are read one time, kept ready, and kept true by the change journal of NTFS itself, which
  says where something changed, so nothing is walked twice. No administrator rights are asked for.
  A search worth repeating can be kept on the panel, as a folder that opens already searched.
  Sort the way File Explorer does: by name, date modified, type, size, date created, extension,
  attributes or the dimensions of pictures, either way round, with folders before the files, always
  first, or among them. Gather the entries into groups by any of the same, each under its name, with
  folders in a group of their own if you like.
- **From the keyboard, from anywhere.** Choose a shortcut in the settings, and it brings back the
  folder that was open last with the search ready to be typed into, whatever program you are in.
- **Make it yours.** Drag folders along the panel to reorder them, drop a folder (or a file, for the
  folder it lies in) on a free spot of the panel to add it, pick one of nearly two hundred icons
  for any folder or give it a picture of your own (an image, or the icon of a program). The buttons of
  a folder window, the counts on the panel and the notifications can each be put away.
- **Looks like Windows.** The default theme follows the Windows accent colour, dark or light mode and
  the transparency switch, so whatever recolours the taskbar (Wallpaper Engine included) recolours the
  panel too. A glass theme of your own is there as well: any tint, any accent and any icon colour,
  chosen in a colour picker or typed as HEX.
- **Any font.** One of those installed in Windows, or one from Google Fonts: paste a link to it, and
  it is fetched once and kept beside the settings.
- **Eight languages.** English, Russian, Kazakh, Ukrainian, Japanese, Chinese, Korean and German; follows
  Windows unless told otherwise.
- **Updates itself.** Checks GitHub once a day; installs a new version by itself if you allow it.
  Settings are never touched by an update, and can be exported to a file and imported again.
- **Light.** One executable of about 1.3 MB, around 10 MB of memory, no per-frame work: every
  animation runs in the system compositor on the GPU, and can be switched off.

## Install

### From Microsoft Store

Get Loftbar from [its page in Microsoft Store](https://apps.microsoft.com/detail/9PFFZ0F0TV2S), or
open the Microsoft Store app and search for LoftBar. The Store copy is signed by Microsoft, so
Windows installs it without a SmartScreen warning, and the Store keeps it up to date. Removing it is
the same as for any Store app: **Settings → Apps**.

### From GitHub

Download `loftbar-setup.exe` from the [latest release](https://github.com/Kushisusumita/loftbar/releases/latest)
and run it. It installs for your user only, asks for no administrator rights, adds Loftbar to the Start
menu and to **Settings → Apps**, where it is also removed. On the first start the settings window opens;
after that the panel waits at the top edge of the screen.

Prefer no installer? Download `loftbar.exe` from the same page, put it in a folder of its own that you
can write to (for example `Documents\Loftbar`) and run it. To remove such a copy, quit it and delete the
file. In both cases your settings live in `%LOCALAPPDATA%\Loftbar` and stay until you delete them.

To have Loftbar start with Windows: **Settings → General → Start with Windows**. The Store copy
starts through its own startup task, which Windows also lists in **Settings → Apps → Startup**.

Windows SmartScreen may warn about a program it has not seen before; choose **More info → Run anyway**.
The files on GitHub are not signed with a code-signing certificate yet (see the
[code signing policy](#code-signing-policy)); the Store copy is. GitHub shows the SHA-256 of every
file on the release page, if you want to be sure of what you downloaded.

> Lost the panel? Start `loftbar.exe` again: the copy that is already running opens its settings.

## Updating

A copy from Microsoft Store is updated by the Store, like any other Store app, and does not look for
releases on GitHub. What follows is about the copies downloaded from GitHub.

Loftbar looks for a new release once a day (**Settings → About**). When there is one, the About tab says
so and offers to install it. With **Update automatically** switched on, the new version installs itself
and the panel restarts at a moment when nothing is open, which takes a fraction of a second.

An update replaces `loftbar.exe` in place, whether it was installed or just copied. Your settings and
folders live elsewhere and stay as they are.

Every release is described by a manifest signed with the project's own key, whose public half is
built into the program. A download is installed only if that signature, the version, the size and
the SHA-256 all check out, wherever it was downloaded from.

## Keyboard

While a folder window, the settings or a menu has the keyboard:

| Keys | What they do |
| --- | --- |
| Arrows, Home, End, Page Up, Page Down | Move from entry to entry in a folder window; scroll the settings |
| A letter | Go to the next entry whose name begins with it |
| Enter | Open the entry; take the menu item; say yes to a question |
| Backspace, Alt+Left, Alt+Up | Up one level |
| F2, Delete | Rename the entry, delete it |
| Menu key, Shift+F10 | The entry's menu; arrows and Enter work in every menu |
| Alt+Enter, Ctrl+Enter | Windows Properties of the entry; show it in File Explorer |
| Space | Look at the entry without opening it; again, or Esc, puts the look away |
| Ctrl+C, Ctrl+X, Ctrl+V | Copy, cut, paste: the same clipboard File Explorer uses |
| Ctrl+Shift+C | Copy the path of the entry, or of the folder when the keyboard is on none |
| Ctrl+A, Ctrl+H | Pick everything; show or hide hidden items |
| Ctrl and the wheel | Larger or smaller icons and pictures; lines further apart or closer |
| Ctrl+F, F3 | Search this folder and everything below it |
| Ctrl+Shift+N | New folder |
| F5 | Read the folder again |
| Ctrl+Tab, Ctrl+Shift+Tab | The next folder on the panel, the previous one; in settings, the next and previous tab |
| Ctrl+, | Settings |
| Esc | Put away one thing at a time: a menu, a search, the window |

## Where things are kept

| What | Where |
| --- | --- |
| Settings | `%LOCALAPPDATA%\Loftbar\config.toml` |
| Pictures of your own for folders | `%LOCALAPPDATA%\Loftbar\icons\` |
| Fonts fetched from Google Fonts | `%LOCALAPPDATA%\Loftbar\fonts\` |
| Error log | `%LOCALAPPDATA%\Loftbar\loftbar.log` |
| New panel folders | `%USERPROFILE%\Loftbar\` |

The Store copy keeps the same files in its own place, which Windows gives every Store app
(`%LOCALAPPDATA%\Packages\…\LocalCache\Local\Loftbar`), and removes them when the app is removed.

A folder on the panel is an ordinary directory on disk. Renaming it on the panel changes only its name
on the panel. What you delete goes to the Windows Recycle Bin.

Exported settings name the font by its family. Imported on another machine, a font that came from
Google Fonts is fetched there again.

Portable mode keeps everything in a folder you name and leaves the user profile alone:

```powershell
.\loftbar.exe --data-dir D:\Loftbar
```

## Build from source

Rust 1.100 or newer with the `x86_64-pc-windows-msvc` target.

```powershell
cargo build --release
```

```powershell
cargo test --workspace
```

```powershell
cargo clippy --workspace --all-targets -- -D warnings
```

The installer is built with Inno Setup (`installer/build.ps1`). The package for Microsoft Store is
built with the Windows SDK from `target\release\loftbar.exe`:

```powershell
./installer/msix.ps1 -IdentityName <Package/Identity/Name> -Publisher '<Package/Identity/Publisher>' -PublisherDisplayName <Publisher display name>
```

The three values are the app's identity in Partner Center (**Product management → Product
identity**). Without them the package gets a stand-in identity: it builds and installs for a test,
and the Store refuses it. The release workflow builds `loftbar.msix` with the real identity when the
repository variables `MSIX_IDENTITY_NAME`, `MSIX_PUBLISHER` and `MSIX_PUBLISHER_DISPLAY_NAME` are set,
and attaches it to the release. It then sends that package to Microsoft Store as a new submission
(`.github/workflows/store.yml`), once Partner Center has let the repository in: a Microsoft Entra
application with the Manager role (**Account settings → User management → Microsoft Entra
applications**), whose details are kept as the repository secrets `PARTNER_CENTER_TENANT_ID`,
`PARTNER_CENTER_SELLER_ID`, `PARTNER_CENTER_CLIENT_ID` and `PARTNER_CENTER_CLIENT_SECRET`. Without
them a release still has its package, to upload by hand. **Actions → Microsoft Store → Run workflow**
sends the package of any release.

## Code signing policy

- **Microsoft Store.** The package in the Store is signed by Microsoft after it passes the Store's
  certification. That signature is what Windows checks when it installs the app.
- **GitHub.** The program and the installer on the release page carry no code-signing signature yet.
  What protects them is described under [Updating](#updating): every release is described by a
  manifest signed with the project's own key, and a copy that updates itself installs nothing else.

Every release is built by GitHub Actions from the tagged commit of this repository, and only after
formatting, lints and the whole test suite have passed on that commit. Nothing built anywhere else is
signed or published.

- Committers and reviewers: [Kushisusumita](https://github.com/Kushisusumita)
- Approvers: [Kushisusumita](https://github.com/Kushisusumita)
- Privacy policy: [Privacy](#privacy)

## Privacy

Loftbar collects nothing about you, your files or how you use it, and has nowhere to send it: there are
no accounts, no telemetry and no crash reports. Your settings stay on your computer.

It contacts the network in two cases, both over HTTPS:

- **Updates.** Once a day it asks GitHub whether there is a newer release and, if you agree or have
  switched on automatic updates, downloads it. The requests carry nothing but what any download carries.
  **Settings → About → Check for updates once a day** switches this off.
- **Fonts.** Only when you ask for a font from Google Fonts, it is fetched from Google's servers, once.

Beyond that, this program will not transfer any information to other networked systems unless
specifically requested by the user or the person installing or operating it.

## Disclaimer

Loftbar is an independent open-source project. It is not affiliated with, endorsed by or supported by
Microsoft; Windows and File Explorer are trademarks of Microsoft Corporation and are named here only
to say what the program works with.

The program is provided "as is", without warranty of any kind, as the [MIT license](LICENSE) says in
full: you use it at your own risk. It renames, moves and deletes files when you ask it to. What it
deletes goes to the Windows Recycle Bin, but no software can be promised free of defects, so keep
backups of what matters to you.

Loftbar collects nothing and sends nothing about you. The only thing it does on the network is ask
GitHub whether a newer version exists and, if you allow it, download that version; both can be
switched off in **Settings → About**.

## License

[MIT](LICENSE)
