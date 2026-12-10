# Roadmap

Ids are `R<milestone>.<n>`. `- [ ]` is pending, `- [x]` is done.

## R0 — First version

- [x] R0.1 Engine with one `Request` per tool and a CLI that reaches every tool
- [x] R0.2 Overview: drives (SSD/HDD), memory, `hiberfil.sys` / `pagefile.sys` / `swapfile.sys`
- [x] R0.3 Disk analyzer: parallel scan, folder tree, treemap, largest files, size per extension
- [x] R0.4 Junk cleanup by category, with minimum age, admin detection and honest reports
- [x] R0.5 Program leftovers: folders nothing on the system refers to, moved to the recycle bin
- [x] R0.6 Installed programs with search, sort and their own uninstaller
- [x] R0.7 Startup programs on/off using Windows' own "startup approved" records
- [x] R0.8 Maintenance: component store analysis and cleanup, hibernation on/off
- [x] R0.9 Spanish translation; light and dark themes following the system

## R1 — Next

- [ ] R1.1 Verify every feature on a real Windows 11. Done on one (0.58 to 0.60.8): every read-only tool; every page of the app in English and Spanish, dark and light, at full size and at the smallest window; every view of the terminal interface at 80×24; and, with the person's permission, reversible actions with the system checked after each (a Windows setting applied and undone, files to the recycle bin and put back from the history, duplicates, empty folders, build folders, a startup entry and a scheduled task off and on, kept leftovers, closing a program, a real junk cleanup, the update check off and on, a portable copy updating itself). Still to do: what needs an administrator session (cleanup categories and settings for administrators, restore points, driver packages, compacting virtual disks, the MSI update) and uninstalling
- [x] R1.2 Duplicate files finder (size, then partial hash, then full hash)
- [x] R1.3 Size on disk (compressed and sparse files) next to logical size
- [x] R1.4 Count hard links once, so WinSxS shows its real size in the analyzer
- [x] R1.5 Leftover registry keys of uninstalled programs (report only, export before removing)
- [x] R1.6 Scheduled tasks in the startup page (programs' own tasks; Windows' tasks are never listed)
- [x] R1.13 Third-party services in the startup page (set to manual start, never disabled)
- [x] R1.7 MCP server (`rewind-os-cli mcp`) with `--automation-read-root` / `--automation-write-root`
- [x] R1.8 Live-region announcements when a background job finishes
- [x] R1.9 GitHub Actions: CI on Linux and Windows, release workflow with portable zips (x64, arm64)
- [x] R1.11 MSI installer (WiX) next to the portable zip
- [ ] R1.12 Code signing certificate (Azure Trusted Signing or a .pfx) so SmartScreen does not warn
- [x] R1.10 Faster scans via the NTFS master file table when elevated (drives and the folders right below them; anything else walks the folders)
- [x] R1.15 Build folders of software projects (`node_modules`, `target`, virtual environments, Gradle/Maven/.NET/Flutter/CMake output), recognised by the file that proves them
- [x] R1.16 Updates: signed releases (minisign signature of `SHA256SUMS.txt`), a notice in the app when a new version is out, and one-click install for the MSI and the portable builds
- [x] R1.17 Startup speed: how long the computer takes to start and what slowed it down (Windows' own performance log, `systemd-analyze` on Linux), with a switch for the startup programs behind it
- [x] R1.18 Disk health: what each drive reports about itself (health, temperature, wear, hours, errors) from Windows' storage reports or udisks, a warning on Home when one is failing, and the system's own optimization (`defrag /O`, `fstrim`) on request
- [x] R1.19 Running programs: processor and memory per program (processes grouped), closing one after asking (forcing only if it does not close), never the system's own, other accounts' or the app's; a switch for those that start with the system
- [x] R1.20 Power plan: switch between the system's plans (`powercfg`, `powerprofilesctl`), Windows' power mode shown with a way to its Settings page, and a tip on Home when the plan saves energy at the cost of speed
- [x] R1.21 Virtual disks of WSL and Docker Desktop: what each `.vhdx` takes on Windows against what Linux uses inside, and compacting it (fstrim, `wsl --shutdown`, diskpart `compact vdisk`) as administrator after asking
- [x] R1.22 Old large files: files of 50 MB or more not changed in over a year, found during the scan, without the system's or programs' own files
- [x] R1.23 Restore points: how many and what they take (CIM, in any language), and deleting all but the newest on each drive, as Disk Cleanup does, after asking
- [x] R1.24 Empty folders: found during the scan and checked on the disk (links count as content), without hidden, system, program or project folders; to the recycle bin, each checked again first
- [x] R1.25 Old driver packages: older versions of each driver in the driver store that no device uses, measured and removed with `pnputil` (never `/force`); the newest and every one in use stay
- [x] R1.26 Devices with a driver problem (the yellow mark of Device Manager) named on Home, without changing anything
- [x] R1.27 Home's recommendations gathered in parallel, so Home is ready about as soon as its slowest check (a minute on Windows before)
- [x] R1.14 What changed since the last scan of a folder: the folders that grew or shrank most, as deep as the change goes (summaries kept on this computer)

## R2 — Rewind OS on every system

- [x] R2.1 Rename to Rewind OS (`rewind-os-*`, app id `io.github.rewind_os.rewind_os_app`)
- [x] R2.2 App icon: a rewound cassette tape in the app's navy and blue (was a disk gauge around a rewind symbol, a retro cassette, and before that an engraved raccoon), generated by `assets/app-icon/draw.py`, rendered by `cargo xtask icons`
- [x] R2.3 Every tool declares its systems; unsupported tools say so in the GUI and the CLI
- [x] R2.4 Known folders per system (XDG on Linux, `~/Library` on macOS)
- [x] R2.5 Cleanup categories for Linux and macOS; recycle bin on Linux and macOS
- [x] R2.6 Linux startup programs (XDG autostart, user overrides only)
- [x] R2.7 Linux maintenance: journal size and vacuum
- [x] R2.8 CI on Linux, Windows and macOS; Linux x64/arm64 tar.gz in releases
- [x] R2.9 Linux: installed programs (dpkg, rpm, pacman, Flatpak, Snap), without libraries and the base system
- [x] R2.15 Linux: uninstall through the package manager (APT simulated first, never taking other packages along; pacman, Flatpak, Snap)
- [x] R2.16 Linux: leftovers of removed programs in `~/.config`, `~/.local/share`
- [x] R2.17 Linux: RPM uninstall (`rpm -e`, checked with `--test` first, never taking dependents along)
- [x] R2.10 macOS: installed apps (`/Applications`, `~/Applications`), uninstalled to the Trash
- [x] R2.18 macOS: leftovers of removed apps in `~/Library/Application Support` and `~/Library/Containers`
- [x] R2.11 macOS: LaunchAgents on and off through launchd's own record (`launchctl disable`), never Apple's
- [x] R2.20 macOS: login items ("Open at Login"), which need permission to control System Events
- [x] R2.12 macOS release: a universal `.app` (Apple silicon and Intel) with its `.icns`, signed ad hoc, in a `.dmg`
- [ ] R2.21 macOS: sign with an Apple Developer ID and notarize, so the app opens without a confirmation (needs a paid Apple Developer account)
- [x] R2.13 Linux: `.deb` and `.rpm` packages next to the tar.gz
- [x] R2.19 Linux: Flatpak bundle (host filesystem; system tools run on the host)
- [x] R2.22 Linux: signed apt, dnf and zypper repositories on GitHub Pages, updated by every release and installed from in clean containers first, so `apt`/`dnf`/`zypper install rewind-os` and system updates work
- [x] R2.23 Linux: old kernels in `/boot` removed with the package manager, always keeping the running one and the newest
- [x] R2.24 Leftovers on every system know what no package manager lists: Steam games, audio plugins (VST, CLAP, AAX, LV2, Audio Units), AppImages and `/opt`; checked end to end on each system in CI
- [x] R2.14 Linux and macOS: administrator rights for one action at a time (pkexec / authorization dialog), never a root window

## R3 — Easier and lighter

- [x] R3.1 Sidebar grouped by goal (Free up space, Programs, System)
- [x] R3.2 Lists with row shading, a highlighted row under the pointer and visible row actions
- [x] R3.3 Recommendations on Home, each leading to the action
- [x] R3.4 Make Windows lighter: reversible settings for ads, suggestions, privacy, extras, effects
- [x] R3.5 Optional removal of preinstalled Store apps (reinstallable from the Store)
- [x] R3.6 Recommendations from leftovers and duplicate files (duplicates in Downloads only, to stay quick)
- [x] R3.7 A Termius-like look: navy layers, a tool band on every page, semibold names, list rows as cards, icons on coloured tiles
- [x] R3.8 Installed and startup programs as a grid of cards, with the selected one's details in a panel on the right
- [x] R3.9 A rail of groups (Home, Free up space, Programs, System) with only the current group's pages listed next to it; each group reopens the page last used in it
- [x] R3.10 Recommendations on Home for virtual disks of WSL and Docker that compacting would shrink, and for restore points that take a lot of space (with administrator rights)
- [x] R3.11 Colours in the CLI after the app's look (bold headings, sizes in the accent blue, yellow warnings, red errors), only in a terminal and never with NO_COLOR
- [x] R3.12 CLI progress with the time taken; the first Ctrl+C stops a scan or cleanup and prints what it did so far, marked as stopped (exit code 130), the second quits
- [x] R3.13 The window's own title bar in the app's colours (Windows and Linux: drag, double click to maximize, minimize, maximize and close, resizing from the edges; macOS keeps its own buttons); `REWIND_OS_NATIVE_TITLE_BAR=1` keeps the system's
- [x] R3.14 A dark theme in neutral near-black and greys as in VS Code instead of navy, and a test that text, accents and controls keep their contrast on every layer of both themes
- [x] R3.15 Battery health: the charge each battery still holds against what it was made to hold, and its cycles (Windows' battery report, `/sys/class/power_supply`, `ioreg`), on the health page, in the CLI and as a tip on Home when it is worn
- [x] R3.16 Optional scheduled cleaning of the categories marked safe (Task Scheduler, a systemd timer, launchd), off until turned on, with a report of each run
- [x] R3.17 Each system sees only its own: the app hides pages and the CLI hides commands of other systems, texts say Trash and Finder outside Windows, and the CLI reaches the Linux journal too
- [x] R3.18 A larger first window (1360 × 880) that opens next time at the size, place and state it was closed with; never larger than the screen
- [x] R3.19 Home suggests the scheduled cleanup while it is off and safe junk keeps coming (300 MB or more), leading to junk cleanup where it is turned on
- [x] R3.20 Linux: a copy installed with APT, dnf or zypper updates from the app through that package manager, only the `rewind-os` package, with one password
- [x] R3.21 macOS: the app updates itself from the signed `.dmg` (first tried on a Mac with 0.44 → 0.45) (mounted read-only, the bundle copied with `ditto` and swapped by renaming, the old one kept until the next start)
- [x] R3.22 The terminal interface shows a newer version on Home and installs it with `U` after asking, as the app does

## R4 — A terminal interface

For computers without a desktop, or reached over SSH: full-screen views in the terminal, driven
by keys like k9s, through the same engine requests as the app and the CLI.

- [x] R4.1 `rewind-os-cli tui`: Home (drives, memory, recommendations), disk scan (folders by size, into and out of them, largest files, stopped with a key) and cleanup (categories to pick, a confirmation, what was freed and kept); views switched with `1`–`3` or `:name`
- [x] R4.2 Startup programs and installed programs, with their details and on/off
- [x] R4.3 Duplicates, program leftovers and build folders: picked one by one, moved to the recycle bin (or, for build folders, deleted) after a confirmation, never the last copy of a file
- [x] R4.4 Running programs (closed or forced after a confirmation, turned off at startup) and maintenance (the system's own tools; what changes the system asks first and needs its rights)
- [x] R4.5 The mouse in the terminal interface (tabs, rows, the wheel, a double click opens a folder) and running programs measured again every few seconds, the cursor staying on the same program
- [x] R4.6 Health in the terminal interface (each drive's health and figures, the battery, optimizing after a confirmation); views of other systems are left out, and views past the tenth are reached with Tab or `:`
- [x] R4.7 Speed in the terminal interface: the start's figures, recent starts and what slowed them (Windows: as administrator), and the power plan, switched with Enter (Windows' power mode opens in Settings with `s`)
- [x] R4.8 The scheduled cleanup in the terminal interface's cleanup view: how often and how its last run went; `s` goes round off, every week and every four weeks
- [x] R4.9 Windows in the terminal interface (Windows only): each setting turned off or undone with Space, the recommended ones after a confirmation, one at a time; preinstalled Store apps removed after a confirmation
- [x] R4.10 Virtual disks in the terminal interface (Windows only): what each WSL or Docker disk takes and could give back, compacted after a confirmation, as administrator and with Docker closed

## R5 — More space back on each system

Places that keep gigabytes no category reaches yet.

- [x] R5.1 Linux: old Snap revisions (snapd keeps two or three of every snap), removed after a confirmation with one password; the revision in use always stays
- [x] R5.2 Linux: Flatpak runtimes no installed app uses (`flatpak uninstall --unused` has no dry run, so the candidates are found from `flatpak list`: only base runtimes, `*.Platform` and `*.Sdk`, that no app names and nothing pins; extensions never), removed one at a time with `flatpak uninstall`, which refuses one an app needs; Home names them from 500 MB
- [x] R5.3 macOS: Time Machine's local snapshots, listed with their dates (macOS does not say what each holds) and deleted after a confirmation with one password; Home names them when the startup disk is tight
- [x] R5.4 Home recommends old kernels, Snap revisions and driver packages when they take 500 MB or more, sooner when the system drive is tight
- [x] R5.5 Free space over time: each drive's free space recorded when the app runs, a trend on Home and when the drive would fill up at that pace
- [x] R5.6 Docker, on every system: its build cache and images without a name (what it makes again), removed after a confirmation with Docker's own commands; containers, volumes and tagged images never; Home names it from 2 GB
- [x] R5.7 Windows: what the last feature update left (`Windows.old`, `$Windows.~BT`, `$Windows.~WS`, `$WinREAgent`), measured and named on Home from 1 GB; Windows' own cleanup removes it (Settings → Storage → Temporary files), which the app opens
- [x] R5.8 Caches of older IDE versions (JetBrains IDEs, Android Studio) on Windows and Linux: a cleanup category that keeps the newest version of each product; settings and plugins live elsewhere and stay

## R6 — Trust

What Rewind OS did, and what it keeps, in plain sight.

- [x] R6.1 Activity record: every change that finished (from the app, the CLI, the terminal interface or a scheduled run) kept with when, what and the space it freed; shown on Home with what was freed so far, and with `rewind-os-cli history`
- [x] R6.2 Put back what Rewind OS moved to the recycle bin (Windows and Linux), from the activity record: the newest copy of each item goes back to its place, never over something that is there again, and what came back no longer counts as freed
- [x] R6.3 See the files a cleanup category would remove before cleaning, largest first, found exactly as cleaning finds them (`clean show <id>`, "See the files" in the app, `f` in the terminal interface)
- [x] R6.4 MCP sessions logged (stderr, which clients keep, and `mcp.log` in the data folder): limits, the client that connected, each tool call with its arguments, outcome and time; `rewind-os-cli mcp --log`; changes an assistant made are marked in the activity record
- [x] R6.5 Folders the person keeps are never offered as leftovers again, until offered again ("Keep" in the app, `i`/`I` in the terminal interface, `leftovers --keep/--unkeep/--kept`)

## R7 — What you use

- [x] R7.1 When each program was last opened (Windows' UserAssist, Spotlight on macOS; unknown, never "never", where the system does not record it): shown with each program, a "least recently opened" order, and Home names those not opened in a year when they take 1 GB or more
- [x] R7.2 Linux on GNOME: when each program was last in use, from GNOME Shell's own record, matched to its package through the desktop file (a Flatpak's id, a Snap's name, or the package that owns the file); other desktops keep no record, so it stays unknown there
- [x] R7.3 Windows: what each program really takes on the disk, its own folder measured (never Program Files, a drive or a folder several programs share) where installers report no size or an old one; kept until the program changes version, and used by the list, its order and Home ("Measure sizes" in the app, `m` in the terminal interface, `programs --measure`)
- [x] R7.4 Games installed with Steam, on every system: what each takes and when it was last played (Steam's own records in every library; unknown where Steam has none), a "least recently played" order, Home names those not played in a year from 1 GB, and uninstalling through Steam, which asks again and can install them back
- [x] R7.5 Windows: apps the person installed from the Microsoft Store (in Start, not Microsoft's own) among the installed programs, with when each was last opened (Explorer records them by package family) and removal for the person's account; never an app whose data holds a virtual disk, as a WSL distribution's does
- [x] R7.6 Windows: older versions and update packages kept by self-updating (Squirrel) apps such as Discord, Slack and Postman, as cleanup categories; only where Squirrel's `Update.exe` is, and the newest version of each app always stays (versions compared within each app's folder, which also fixes that for older IDE versions)
- [x] R7.7 Windows: graphics driver installers AMD and the NVIDIA app keep after installing a driver (`C:\AMD`, the NVIDIA app's downloaded and unpacked driver), as a cleanup category for administrators; the installed driver and the NVIDIA app's own folders stay
- [x] R7.8 Video streaming cache (Stremio keeps what it played; 4 GB on the test machine) as a cleanup category on every system; its settings stay
- [x] R7.9 Windows: Chrome's and Edge's on-device AI models (Chrome's takes about 4 GB) as reversible settings in Lighter Windows, through the browsers' own policy, which stops the download and removes the model; Home names Chrome's from 1 GB
- [x] R7.10 Older versions of editor extensions that VS Code and the editors built on it (Cursor, VSCodium, Windsurf, Antigravity) keep after updating, as a cleanup category on every system, read from each editor's own list of installed extensions
- [x] R7.11 AI models downloaded with Ollama or into Hugging Face's cache, on every system: what each takes and what removing it gives back (layers shared between Ollama models counted once), removed one at a time after asking ("AI models" in the app, `:models` in the terminal interface, `models` in the CLI)
- [x] R7.12 Windows: update downloads of apps built with Electron (the last installer and the pending update in `<app>-updater`; 2.7 GB on the test machine), as a cleanup category; files from the last day stay
- [x] R7.13 Linux: update downloads of apps built with Electron (the pending update in `~/.cache/<app>-updater`), as the same cleanup category as on Windows; files from the last day stay. On macOS the app caches already include them

## R8 — More room, less effort

- [x] R8.1 Windows: OneDrive files not opened or changed in six months made online-only (Files On-Demand) with Windows' own `attrib +U -P`, never one the person keeps on this device; they stay in the cloud and come back when opened ("OneDrive" in the app, `:onedrive` in the terminal interface, `onedrive` in the CLI; Home names them from 1 GB)
- [x] R8.2 Windows: Compact OS (Windows' own `compact /CompactOS`) on and off from Maintenance, both reversible: its state read from Windows' own programs (what `compact` says is in the system's language), what the system drive gained once on, and Home suggests it while a drive is tight (`maintenance compact-os` in the CLI)
- [x] R8.3 Windows: reserved storage (the space Windows keeps for its updates) on and off from Maintenance with DISM (`/English`, so its answer is read in any language), both reversible: its state from DISM for an administrator and otherwise from the mark Windows keeps in the registry, its size from Windows' own reserve sizes; suggested on Home while the system drive is tight
- [x] R8.4 Older versions of developer tools (.NET SDKs, Node versions of nvm, rustup toolchains, conda and pyenv environments, Android system images, unavailable Xcode simulators), each removed with the tool's own command
  - [x] Rust toolchains (rustup), Node.js versions (nvm, nvm-windows) and Python versions (pyenv on Linux and macOS) on an SDKs and toolchains page: what each takes, the one in use (rustup's default, nvm's default alias or NVM_SYMLINK, pyenv's global) shown and never offered, each removed with the tool's own uninstall command and checked to be gone
  - [x] conda environments (never base nor the active one), Android system images (never one an emulator uses, removed with sdkmanager) and Xcode simulators whose runtime is gone (`xcrun simctl delete`)
  - [x] .NET SDKs (.NET has no uninstall command of its own): from `dotnet --list-sdks`, only an SDK a newer patch of the same feature band replaces is offered (a `global.json` rolls forward to it), never the one `dotnet --version` gives; on Windows the SDK's own uninstaller is started, elsewhere only an installation in the home folder (dotnet-install) is offered and moved to the Trash
- [x] R8.5 iPhone and iPad backups (Apple Devices, iTunes, Finder) on Windows and macOS: each with its device, iOS version, date and size from its `Info.plist`, the newest of each device marked, moved to the recycle bin after asking (a stronger warning for the newest); on macOS, backups that cannot be read without Full Disk Access are reported
- [x] R8.6 Games from other launchers next to Steam's: Epic Games (its `.item` manifests, Windows and macOS), GOG, the EA app and Battle.net (the uninstall entries each writes for its games, Windows; Battle.net's last play from its `Battle.net.config`). What each takes and when it was last played where the launcher records it; uninstalling through the launcher: the uninstaller GOG, the EA app or Battle.net registered for the game, or the Epic Games Launcher's library, which has no link that uninstalls one
- [x] R8.7 Virtual machines (VirtualBox from `VirtualBox.xml` and each `.vbox`, VMware from its inventory and default folder, Hyper-V from `Get-VM` with its rights reported when missing, Android emulators from the `.avd` folders): what each one's folder and disks take and when it was last used, on a Virtual machines page with each folder; deleting is left to each program
- [x] R8.8 A system notification when a drive runs low on space, checked by the scheduled task: after each scheduled run, each fixed drive almost full (the same rule as Home's tip) is told with a toast on Windows, Notification Center on macOS or `notify-send` on Linux; the run's record says which drives were notified, or why a notification could not be shown
- [x] R8.9 Similar photos (bursts, edited copies) next to exact duplicates: on request, JPEG and PNG photos whose difference hash (9 × 8 grey pixels, 64 bits) differs by a few bits are grouped through their neighbours, each exact duplicate compared once; shown with their size and pixels after the identical files, never picked for the person ("all but the oldest" leaves them alone), one of each set always kept; photos that cannot be decoded are counted
- [x] R8.10 A report of a scan or of the activity record, exported as HTML or CSV: one self-contained page (largest folders with their share, largest and old files, file types; or each action with what it freed) or a CSV table in bytes (with its byte order mark, and no field a spreadsheet would run as a formula), in the app's language; a scan's report comes from the last scan of the folder in the app, or scans first in the CLI; a file already there is replaced only when the save dialog or `--yes` says so
