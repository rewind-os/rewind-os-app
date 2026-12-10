<p align="center">
  <img src="assets/app-icon/hicolor/256x256/apps/io.github.rewind_os.rewind_os_app.png" width="128" height="128" alt="Rewind OS icon: a rewound cassette tape, its left reel full of blue tape, on a navy tile">
</p>

<h1 align="center">Rewind OS</h1>

<p align="center">
  <a href="README.es.md">Español</a>
</p>

<p align="center">
  <b>See what is using your disk and take your computer back to clean.</b><br>
  A small, fast, native app written only in Rust. Windows first; Linux and macOS on the way.
</p>

It removes what you do not need: temporary files, caches, leftovers of programs you uninstalled,
large forgotten files and programs that start with the system for no reason.

- **Home**: recommendations for this computer (a drive almost full, junk worth cleaning, too
  many startup programs, duplicates in Downloads, leftovers of removed programs…), each with a
  button that does it; drives (SSD/HDD), memory, and Windows' own large files (`hiberfil.sys`,
  `pagefile.sys`). After a couple of weeks of use, each drive shows how fast it fills up and,
  when it would be full within two months, Home says so (one figure a day per drive, free and
  total space only, stays on this computer in the app's data folder). At the bottom, what Rewind OS did and what it freed so far
  (`rewind-os-cli history`; only the action, its date and the space, also in the data folder).
  What went to the recycle bin can be put back from there with one click (Windows and Linux;
  `rewind-os-cli history --undo N --yes`); for that, its paths are kept too.
- **Disk analyzer**: scans a drive or folder in parallel; folder list, treemap, largest files and
  size per file type. Run as administrator on Windows, it reads an NTFS drive's master file table
  in one pass, in seconds. "What changed" names the folders that grew or shrank most since the
  last scan of the same folder (a short summary of folder sizes stays on this computer, in the
  app's data folder). "Old large files" lists files of 50 MB or more that nobody changed in over
  a year, leaving out the system's and programs' own files. "Empty folders" lists folders with
  nothing in them (or only other empty folders), without hidden, system, program or project
  folders, each checked again before it goes. Anything can be shown in the file manager or moved
  to the recycle bin.
- **Reports**: a scan (largest folders and files, old files, file types) or the record of what
  Rewind OS did, saved as one HTML page or a CSV table (analyzer and Home: "Export…";
  `rewind-os-cli report scan PATH OUT.html` or `report activity OUT.csv`; `x`/`X` in the terminal
  interface writes it to Downloads).
- **Duplicate files**: files with exactly the same contents (size, then first block, then a full
  BLAKE3 hash). Hard links are not counted as copies and cloud-only files are not downloaded. One
  copy of each file always stays; the others go to the recycle bin. If you like, **similar
  photos** too: JPEG and PNG pictures that look alike (bursts, edited or resized copies), found
  by a perceptual hash. Which one to keep is your choice: none is picked for you.
- **Build folders**: `node_modules`, Rust's `target`, Python virtual environments, Gradle, Maven,
  .NET, Flutter and CMake output, and web framework caches in your projects. A folder counts only
  beside the file that proves what it is (`package.json` with its lockfile, `Cargo.toml` with
  Cargo's cache tag), never inside hidden folders, app data or programs. Deleted for good, since
  each project makes them again (`npm install`, `cargo build`).
- **Virtual disks** (Windows): the disk files of WSL distributions and Docker Desktop, which grow
  and never shrink by themselves. Each shows what it takes on Windows and, while its distribution
  runs, what Linux uses inside. Compacting one (as administrator, after asking) trims it from
  inside, stops WSL and runs diskpart's `compact vdisk`; nothing inside is deleted.
- **Junk cleanup**: temporary files, update downloads, crash reports, browser and app caches,
  package manager caches, old installers in Downloads, the recycle bin, and what programs leave
  after updating: older versions kept by self-updating apps, editors' older extension versions,
  apps' update downloads, graphics driver installers, Stremio's video cache. Each category says
  how safe it is and whether it needs administrator rights, and shows its files before cleaning.
- **AI models**: the models downloaded with Ollama or into Hugging Face's cache, what each takes
  and what removing it gives back (files shared between models counted once), removed one at a
  time after asking.
- **SDKs and toolchains**: Rust toolchains, Node.js versions of nvm, Python versions of pyenv, conda
  environments, Android system images, Xcode simulators without their runtime and .NET SDKs a
  newer patch replaces, next to what is in use, what each takes, each removed with the tool's own
  command after asking (a .NET SDK with its own uninstaller on Windows, to the Trash from a
  dotnet-install folder elsewhere); the version in use is never offered.
- **Virtual machines** of VirtualBox, VMware, Hyper-V (Windows) and the Android emulator: what
  each one's disks take and when it was last used, with its folder. A machine is deleted from its
  own program, which also removes its snapshots.
- **Device backups** (Windows, macOS): iPhone and iPad backups of Apple Devices, iTunes or
  Finder, each with its device, date and size, moved to the recycle bin after asking.
- **OneDrive** (Windows): files you have not opened or changed in six months, kept on this
  computer, made online-only after asking. They stay in OneDrive and download again when opened;
  files you keep on this device are never offered.
- **Program leftovers**: folders in Program Files, ProgramData and AppData that no installed
  program, Store app, service, driver, running program, startup entry, tool on the PATH,
  Steam or Battle.net game or audio plugin (VST, CLAP, AAX) refers to. They go to the recycle
  bin. On Linux and macOS the same, with packages, AppImages, LV2 and Audio Units.
  Registry keys of removed programs are reported too, never removed.
- **Installed programs** with their icons, search and their own uninstaller, apps installed from
  the Microsoft Store included, when each was last opened (where the system records it), and
  what each really takes on the disk when measured.
- **Games** of each launcher: Steam on every system, Epic Games on Windows and macOS, and GOG,
  the EA app and Battle.net on Windows. What each takes and when it was last played, where the
  launcher records it, uninstalled through the launcher that installed it.
- **Startup programs** on and off, using the system's own records, including the scheduled tasks
  programs add for themselves and the services they install (Windows' own are never shown;
  services are set to start when needed, never disabled).
- **Startup speed**: how long the computer takes to start, its last starts, and what slowed them
  down (Windows' own performance log, as administrator; `systemd-analyze` on Linux), with a
  switch for the startup program behind a delay.
- **Running programs**: what each program takes of the processor and memory right now (its
  processes counted together), closing one after asking (forcing only when it does not close),
  and a switch for the ones that start with the system. The system's own programs, other
  accounts' programs and Rewind OS itself are never closed. The power plan is switched on the
  same page (Windows' power mode is shown, and changed in Settings).
- **Disk health**: whether each drive reports problems, with its temperature, wear, hours and
  errors (Windows' own storage reports, the figures as administrator; udisks on Linux), a warning
  on Home when one is failing, and the system's own optimization (TRIM on SSDs, defragmentation
  of hard drives on Windows) run on request.
- **Scheduled cleanup** (off until you turn it on): every week or every four weeks, the
  system's own scheduler cleans the safe categories that need no administrator rights, and the
  app shows how the last run went. After each run, a system notification tells you when a drive
  is almost full.
- **Battery health**: how much charge the battery still holds against what it was made to hold,
  and its charge cycles, with a tip on Home when it is worn (below 80 %).
- **Make Windows lighter**: turn off ads, suggestions, tracking and extras you do not use. A
  closed list of documented settings, each of which can be undone, and optional removal of
  preinstalled Store apps (News, Tips, Clipchamp…) for your account; the Store can install
  them again.
- **Maintenance**: the system's own tools (component store, hibernation, Compact OS, reserved storage and old restore
  points on Windows, the journal on Linux).

Nothing is deleted without asking. Files a program has open are skipped and reported. The app
starts as a normal user and, on Windows, offers to restart as administrator when a task needs it.

## Systems

| Feature | Windows | Linux | macOS |
|---|:-:|:-:|:-:|
| Overview, disk analyzer, duplicate files, build folders | ✓ | ✓ | ✓ |
| Junk cleanup, recycle bin | ✓ | ✓ | ✓ |
| Virtual disks of WSL and Docker | ✓ (compacting as administrator) | — | — |
| Startup programs | ✓ | ✓ (XDG autostart) | ✓ (LaunchAgents) |
| Startup speed | ✓ (as administrator) | ✓ (systemd, last start) | — |
| Running programs | ✓ | ✓ | — |
| Power plan | ✓ | ✓ (power-profiles-daemon) | — |
| Disk health and optimization | ✓ (figures as administrator) | ✓ (udisks; TRIM with the password) | — |
| Battery health | ✓ (battery report) | ✓ (`/sys/class/power_supply`) | ✓ (`ioreg`) |
| Recommendations | ✓ | ✓ | ✓ |
| Installed programs | ✓ (and Store apps) | ✓ (APT, RPM, pacman, Flatpak, Snap) | ✓ (apps, to the Trash) |
| When each program was last opened | ✓ | ✓ (GNOME) | ✓ (Spotlight) |
| Games (Steam; Epic Games on Windows and macOS; GOG, EA app, Battle.net on Windows), AI models (Ollama, Hugging Face) | ✓ | ✓ | ✓ |
| Virtual machines (VirtualBox, VMware, Android emulator; Hyper-V on Windows) | ✓ | ✓ | ✓ |
| iPhone and iPad backups | ✓ | — | ✓ |
| Developer tools: older Rust toolchains, Node.js (nvm), Python (pyenv), conda, Android images, Xcode simulators | ✓ (no pyenv, no Xcode) | ✓ (no Xcode) | ✓ |
| Program leftovers | ✓ | ✓ (`~/.config`, `~/.local/share`) | ✓ (`~/Library`) |
| OneDrive files made online-only | ✓ | — | — |
| Make Windows lighter | ✓ | — | — |
| Maintenance | component store, hibernation, Compact OS, reserved storage, restore points, old driver packages, previous Windows installation, Docker | journal, old kernels (APT), old Snap revisions, unused Flatpak runtimes, Docker | Time Machine's local snapshots, Docker |

A tool that is not available yet says so, in the app and in the CLI; it never pretends to work.

The window draws its own title bar in the app's colours (on macOS the system keeps its three
buttons). If a desktop handles a window without the system's bar badly, start the app with
`REWIND_OS_NATIVE_TITLE_BAR=1` to keep the system's.

## Download

Ready-made builds are on the [releases page](../../releases); check them against
`SHA256SUMS.txt`, which is signed with the key in [packaging/minisign.pub](packaging/minisign.pub)
(see [packaging/README.md](packaging/README.md#release-signature)).

- **Windows** x64 and ARM64: run `rewind-os-<version>-windows-<arch>.msi` to install it (Start
  menu, `rewind-os-cli` on the PATH in new terminals, uninstall from Settings), or unzip `rewind-os-<version>-windows-<arch>-portable.zip` and
  run `rewind-os.exe` without installing.
- **Linux** x64 and ARM64 (glibc 2.35 or newer: Debian 12, Ubuntu 22.04, Fedora 36 and later):
  unpack `rewind-os-<version>-linux-<arch>.tar.gz` and run
  `bin/rewind-os`. Copy its `share/` folder into `~/.local/share` for the launcher entry and icon.
  On Debian and Ubuntu, add the APT repository once and `sudo apt upgrade` keeps it up to date:

  ```sh
  curl -fsSL https://rewind-os.github.io/rewind-os-app/rewind-os.gpg | sudo tee /usr/share/keyrings/rewind-os.gpg >/dev/null
  echo "deb [signed-by=/usr/share/keyrings/rewind-os.gpg] https://rewind-os.github.io/rewind-os-app stable main" | sudo tee /etc/apt/sources.list.d/rewind-os.list
  sudo apt update && sudo apt install rewind-os
  ```

  On Fedora, `sudo curl -fsSL -o /etc/yum.repos.d/rewind-os.repo https://rewind-os.github.io/rewind-os-app/rpm/rewind-os.repo`
  then `sudo dnf install rewind-os`; on openSUSE, `sudo zypper addrepo` with the same file, then
  `sudo zypper install rewind-os`.
  Or install the package: `sudo apt install ./rewind-os_<version>_amd64.deb` (Debian, Ubuntu)
  or `sudo dnf install ./rewind-os-<version>-1.x86_64.rpm` (Fedora, openSUSE); `arm64` and
  `aarch64` for ARM. The window's graphics libraries are recommended, not required, so a
  computer without a desktop can install the package for `rewind-os-cli` alone (with
  `--no-install-recommends`).
  Or install the Flatpak bundle: `flatpak install --user ./rewind-os-<version>-linux-<arch>.flatpak`
  (it needs the host filesystem to see the disk, and runs the system's own tools on the host).
- **macOS** 11 or newer, Apple silicon and Intel: open
  `rewind-os-<version>-macos-universal.dmg` and drag Rewind OS to Applications. The app is not
  signed with an Apple Developer ID yet, so the first time macOS asks to confirm it: Control-click
  the app and choose Open (or System Settings → Privacy & Security → Open Anyway). The
  command-line tool is inside the app: `/Applications/Rewind OS.app/Contents/MacOS/rewind-os-cli`.

### New versions

Each time it starts, the app asks GitHub whether a newer version is out and, if so, shows a card
at the foot of the navigation. Without a connection it keeps what it knew. The request carries
only the app's name and version. Turn it off with `rewind-os-cli update off`;
`rewind-os-cli update check` asks at once.

The MSI, the portable builds and the macOS app update themselves with one click ("Update", `U` on
the terminal interface's Home, or
`rewind-os-cli update install --yes`): the app downloads the new version, installs it only when
its checksum is in the release's signed `SHA256SUMS.txt`, and opens again. A copy installed with
APT, dnf or zypper is updated the same way by that package manager, from the signed repository
it came from and only the `rewind-os` package, after one password. Flatpak updates the Flatpak.

## Build

With [Rust](https://rustup.rs) (on Windows, also the Visual Studio C++ Build Tools):

```sh
cargo build --release
target/release/rewind-os        # desktop app
target/release/rewind-os-cli    # command line
```

On Linux the build needs the X11/Wayland development headers (`libxkbcommon-dev libwayland-dev
libx11-dev libgl1-mesa-dev` or your distribution's equivalent).

## Command line

Every feature of the app is also a command:

```sh
rewind-os-cli commands                       # every tool and its id
rewind-os-cli overview
rewind-os-cli scan C:\ --top 30
rewind-os-cli duplicates C:\Users\me --min-mb 10
rewind-os-cli dev find                       # build folders of your projects
rewind-os-cli clean analyze
rewind-os-cli clean run --defaults --yes     # the categories marked safe
rewind-os-cli leftovers
rewind-os-cli drivers list                   # Windows: old driver packages no device uses
rewind-os-cli drivers problems               # Windows: devices with a driver problem
rewind-os-cli schedule on --yes              # clean the safe caches every week
rewind-os-cli battery                        # how much charge the battery still holds
rewind-os-cli kernels list                   # Linux (APT): old kernels; the running one and the newest stay
rewind-os-cli snaps list                     # Linux: old Snap revisions; the one each snap uses stays
rewind-os-cli docker report                  # Docker's build cache and images without a name
rewind-os-cli startup list
rewind-os-cli recommend
rewind-os-cli tweaks list
rewind-os-cli tweaks apply --recommended --yes
sudo rewind-os-cli clean run --defaults --yes   # Linux/macOS: system-wide categories too
rewind-os-cli --json run '{"tool":"cleanup.analyze"}'
```

### In the terminal, full screen

`rewind-os-cli tui` opens full-screen views in the terminal, for computers without a desktop or
reached over SSH: Home (drives, memory, what is worth doing), the disk scan (folders by size,
opened with Enter and left with Backspace, `f` for the largest files) cleanup (Space picks
a category, Enter asks before cleaning; `s` schedules it every week or every four weeks, or turns that off), startup programs (Space turns one off or on) and
installed programs (`u` uninstalls, after asking), duplicate files, program leftovers and the
build folders of your projects (Space picks, Enter asks before removing; one copy of each file
always stays), running programs (`x` closes one, `F` forces it, after asking) and maintenance
(the system's own tools), health (drives and the battery; `o` optimizes the drives after
asking) and speed (how long the computer takes to start and what slowed it, and the power plan:
Enter switches to the plan under the cursor) and, on Windows, Windows (Space turns a setting off or
back on, `a` applies the recommended ones after asking, `x` removes the picked Store apps after asking) and virtual disks (`c` compacts a WSL or Docker
disk after asking). Views a system does not have are left out. `/` filters a list. `1`–`9` and `0`, Tab or a view's name after `:`
(`:disk`, `:processes`…) switch views, Esc stops what is running, `?` lists
the keys and `q` quits. Without a desktop, start it with `sudo` to uninstall Linux packages:
the password is otherwise asked in a window. The mouse works too: click a tab or a row, scroll
with the wheel, double-click a folder to open it (hold Shift to select text). Running programs
are measured again every few seconds while their view is open.

```sh
rewind-os-cli tui              # the disk view scans your home folder
sudo rewind-os-cli tui /       # the whole system, with the categories that need rights
```

### Assistants (MCP)

`rewind-os-cli mcp` serves the same tools to an assistant over the Model Context Protocol
(stdin/stdout). By default it offers only tools that change nothing; folders and changes are
opened up one flag at a time, and a refused call says which flag would allow it. Nothing that
opens a window on your desktop (settings pages, Device Manager, the file manager) is offered:

```sh
# Claude Code: read-only, may scan your Downloads folder
claude mcp add rewind-os -- rewind-os-cli mcp --automation-read-root ~/Downloads
# also allow moving files to the recycle bin inside Downloads
rewind-os-cli mcp --automation-write-root ~/Downloads
# also allow cleanup, startup, settings, apps and uninstall tools
rewind-os-cli mcp --allow-system-changes
# what assistants did: each session, the client that connected and every tool call
rewind-os-cli mcp --log
```

Every session is logged on stderr (MCP clients keep it in their own logs) and in `mcp.log` in
the app's data folder: the limits it ran with, the client that connected, and each tool call with
its arguments, how it went and how long it took. Changes an assistant made show in the activity
record (Home, `rewind-os-cli history`) as done by an assistant.

`--json` prints the engine's response for scripts. `--lang es` switches the language. In a
terminal, headings, sizes, warnings and errors are coloured; output to a pipe or a file, and
`NO_COLOR=1`, have no colours.
While a scan or a cleanup runs, a line shows what it counted and the time taken. The first
Ctrl+C stops it and prints what it did so far, marked as stopped (exit code 130); the second quits.

## Development

Rules for contributors and coding agents: [AGENTS.md](AGENTS.md). Plan: [docs/ROADMAP.md](docs/ROADMAP.md).
The app icon and how to regenerate it: [assets/app-icon/README.md](assets/app-icon/README.md).

## Licence

MIT OR Apache-2.0, at your option. See [NOTICE](NOTICE).
