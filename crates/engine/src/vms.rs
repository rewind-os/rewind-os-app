//! Virtual machines: what each one's disks take and when it was last used, read from each
//! program's own records.
//!
//! - VirtualBox, on every system: the machines listed in `VirtualBox.xml`; each `.vbox` names
//!   the machine, its disks and when its state last changed.
//! - VMware (Workstation, Player, Fusion): the machines in its inventory and in its default
//!   folder; when a machine last ran is when it last wrote to its folder (its log, its memory).
//! - Hyper-V, on Windows: `Get-VM` and the disks of each machine. Reading it needs administrator
//!   rights or the Hyper-V Administrators group, which is said when missing.
//! - Android emulators, on every system: the `.avd` folders of the Android SDK.
//!
//! Nothing is removed here: a machine is deleted from its own program, which knows its
//! snapshots and settings. The page opens the machine's folder.

use crate::{Result, Task};
use chrono::{DateTime, Utc};
use rewind_os_platform::Os;
use rewind_os_platform::paths::Known;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// English text; translate with `rewind_os_i18n::tr`.
pub const ABOUT: &str = "Virtual machines and emulators, what their disks take and when each was last used. A machine is deleted from its own program, which also removes its snapshots.";
pub const HYPERV_RIGHTS: &str = "Hyper-V's machines are read with administrator rights: open Rewind OS as administrator to see them.";

/// The program a machine belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    VirtualBox,
    Vmware,
    HyperV,
    Android,
}

impl Kind {
    /// The program's name (English; translate with `rewind_os_i18n::tr`).
    pub fn label(self) -> &'static str {
        match self {
            Kind::VirtualBox => "VirtualBox",
            Kind::Vmware => "VMware",
            Kind::HyperV => "Hyper-V",
            Kind::Android => "Android emulator",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Machine {
    pub kind: Kind,
    pub name: String,
    /// The machine's folder.
    pub folder: PathBuf,
    /// What its folder and its disks take.
    pub bytes: u64,
    /// When it was last used, where that can be told; unknown otherwise, never "never".
    pub last_used: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    /// Largest first.
    pub machines: Vec<Machine>,
    pub bytes: u64,
    /// What could not be read, as English text (translate with `tr`).
    pub notes: Vec<&'static str>,
}

/// The XML text with its five entities turned back into characters.
fn unescape(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The attribute `name` in one XML element's text (`<Machine name="x" …>`).
fn attribute(element: &str, name: &str) -> Option<String> {
    let mut rest = element;
    while let Some(at) = rest.find(name) {
        let before = rest.get(..at).and_then(|b| b.chars().last());
        let after = rest.get(at + name.len()..)?;
        rest = after;
        if before.is_some_and(|c| !c.is_whitespace()) {
            continue;
        }
        let Some(value) = after.trim_start().strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start().strip_prefix('"')?;
        let end = value.find('"')?;
        return value.get(..end).map(unescape);
    }
    None
}

/// Every element `<tag …>` in `xml`, as its text between `<` and `>`.
fn elements<'a>(xml: &'a str, tag: &str) -> Vec<&'a str> {
    let open = format!("<{tag}");
    let mut found = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find(&open) {
        let Some(tail) = rest.get(at + open.len()..) else {
            break;
        };
        let Some(end) = tail.find('>') else {
            break;
        };
        // `<MachineEntry` is not `<Machine`.
        if tail.starts_with(|c: char| c.is_whitespace() || c == '/' || c == '>')
            && let Some(element) = tail.get(..end)
        {
            found.push(element);
        }
        rest = tail.get(end..).unwrap_or_default();
    }
    found
}

/// The `.vbox` files `VirtualBox.xml` lists (`<MachineEntry uuid="…" src="…"/>`).
pub fn virtualbox_entries(xml: &str) -> Vec<String> {
    elements(xml, "MachineEntry")
        .into_iter()
        .filter_map(|e| attribute(e, "src"))
        .collect()
}

/// A `.vbox` file's machine: its name, when its state last changed, and its disks' files as
/// written (relative to the machine's folder, or whole).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualBoxMachine {
    pub name: String,
    pub last_change: Option<DateTime<Utc>>,
    pub disks: Vec<String>,
}

pub fn virtualbox_machine(xml: &str) -> Option<VirtualBoxMachine> {
    let machine = elements(xml, "Machine").into_iter().next()?;
    let name = attribute(machine, "name").filter(|n| !n.trim().is_empty())?;
    let last_change = attribute(machine, "lastStateChange")
        .and_then(|d| DateTime::parse_from_rfc3339(&d).ok())
        .map(|d| d.with_timezone(&Utc));
    let disks = elements(xml, "HardDisk")
        .into_iter()
        .filter_map(|e| attribute(e, "location"))
        .collect();
    Some(VirtualBoxMachine {
        name,
        last_change,
        disks,
    })
}

/// The value of `key` in a VMware `.vmx` or inventory text (`key = "value"`, any case).
pub fn vmx_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        if !name.trim().eq_ignore_ascii_case(key) {
            return None;
        }
        let value = value.trim().trim_matches('"').trim();
        (!value.is_empty()).then(|| value.to_owned())
    })
}

/// The `.vmx` files VMware's inventory lists (`vmlist1.config = "…\machine.vmx"`).
pub fn vmware_inventory(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let (name, value) = line.split_once('=')?;
            let name = name.trim().to_lowercase();
            let value = value.trim().trim_matches('"').trim();
            (name.starts_with("vmlist")
                && name.ends_with(".config")
                && value.to_lowercase().ends_with(".vmx"))
            .then(|| value.to_owned())
        })
        .collect()
}

/// Hyper-V's machines from the script's JSON (one object, or a list): name and disk files.
pub fn hyperv_machines(json: &str) -> Vec<(String, Vec<PathBuf>)> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json.trim()) else {
        return Vec::new();
    };
    let items = match value {
        serde_json::Value::Array(items) => items,
        object @ serde_json::Value::Object(_) => vec![object],
        _ => Vec::new(),
    };
    items
        .iter()
        .filter_map(|item| {
            let name = item.get("Name")?.as_str()?.to_owned();
            let disks = match item.get("Disks") {
                Some(serde_json::Value::Array(d)) => d
                    .iter()
                    .filter_map(|p| p.as_str())
                    .map(PathBuf::from)
                    .collect(),
                Some(serde_json::Value::String(p)) => vec![PathBuf::from(p)],
                _ => Vec::new(),
            };
            Some((name, disks))
        })
        .collect()
}

/// When the newest file right inside `folder` changed.
fn newest_change(folder: &Path) -> Option<DateTime<Utc>> {
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .filter_map(|m| m.modified().ok())
        .max()
        .map(DateTime::<Utc>::from)
}

fn changed(path: &Path) -> Option<DateTime<Utc>> {
    std::fs::symlink_metadata(path)
        .ok()?
        .modified()
        .ok()
        .map(DateTime::<Utc>::from)
}

fn file_size(path: &Path) -> u64 {
    std::fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.is_file())
        .map_or(0, |m| m.len())
}

/// What `folder` takes, never following links.
fn measured(folder: &Path, task: &Task) -> u64 {
    crate::walk::measure(folder, &crate::walk::Filter::default(), task).bytes
}

/// What the folder takes, plus the disks kept outside it.
fn with_outside_disks(folder: &Path, disks: &[PathBuf], task: &Task) -> u64 {
    let outside: u64 = disks
        .iter()
        .filter(|d| !d.starts_with(folder))
        .map(|d| file_size(d))
        .sum();
    measured(folder, task) + outside
}

fn virtualbox(task: &Task) -> Vec<Machine> {
    let home = Known::Home.path();
    let settings = std::env::var_os("VBOX_USER_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            let home = home.clone()?;
            Some(match Os::current() {
                Os::Windows => home.join(".VirtualBox"),
                Os::MacOs => home.join("Library/VirtualBox"),
                Os::Linux => home.join(".config/VirtualBox"),
            })
        });
    let Some(settings) = settings else {
        return Vec::new();
    };
    let Ok(xml) = std::fs::read_to_string(settings.join("VirtualBox.xml")) else {
        return Vec::new();
    };
    let mut machines = Vec::new();
    for src in virtualbox_entries(&xml) {
        let file = settings.join(&src);
        let Some(folder) = file.parent().map(Path::to_path_buf) else {
            continue;
        };
        let Some(machine) = std::fs::read_to_string(&file)
            .ok()
            .and_then(|x| virtualbox_machine(&x))
        else {
            continue;
        };
        let disks: Vec<PathBuf> = machine.disks.iter().map(|d| folder.join(d)).collect();
        machines.push(Machine {
            kind: Kind::VirtualBox,
            name: machine.name,
            bytes: with_outside_disks(&folder, &disks, task),
            last_used: machine.last_change.or_else(|| changed(&file)),
            folder,
        });
    }
    machines
}

fn vmware(task: &Task) -> Vec<Machine> {
    let Some(home) = Known::Home.path() else {
        return Vec::new();
    };
    let (inventory, default) = match Os::current() {
        Os::Windows => (
            Known::RoamingAppData
                .path()
                .map(|d| d.join("VMware").join("inventory.vmls")),
            home.join("Documents").join("Virtual Machines"),
        ),
        Os::MacOs => (
            Some(home.join("Library/Application Support/VMware Fusion/vmInventory")),
            home.join("Virtual Machines.localized"),
        ),
        Os::Linux => (
            Some(home.join(".vmware").join("inventory.vmls")),
            home.join("vmware"),
        ),
    };
    let mut files: Vec<PathBuf> = inventory
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|text| {
            vmware_inventory(&text)
                .into_iter()
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default();
    // Machines in the default folder, one folder deep (`<name>/<name>.vmx`, or a Fusion bundle).
    for entry in std::fs::read_dir(&default).into_iter().flatten().flatten() {
        for inner in std::fs::read_dir(entry.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = inner.path();
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("vmx"))
            {
                files.push(path);
            }
        }
    }
    let mut machines: Vec<Machine> = Vec::new();
    for file in files {
        let Some(folder) = file.parent().map(Path::to_path_buf) else {
            continue;
        };
        if machines
            .iter()
            .any(|m| crate::kept::same(&m.folder, &folder))
        {
            continue;
        }
        let Ok(vmx) = std::fs::read_to_string(&file) else {
            continue;
        };
        let name = vmx_value(&vmx, "displayName").unwrap_or_else(|| {
            file.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        machines.push(Machine {
            kind: Kind::Vmware,
            name,
            bytes: measured(&folder, task),
            last_used: newest_change(&folder),
            folder,
        });
    }
    machines
}

/// Hyper-V's machines, or `Err` when they could not be read for lack of rights.
fn hyperv() -> std::result::Result<Vec<Machine>, &'static str> {
    if Os::current() != Os::Windows {
        return Ok(Vec::new());
    }
    // Exit 3: no Hyper-V here. Exit 5: not allowed to read it.
    let script = "if (-not (Get-Command Get-VM -ErrorAction SilentlyContinue)) { exit 3 }; \
         try { Get-VM -ErrorAction Stop | ForEach-Object { [pscustomobject]@{ Name = $_.Name; \
         Disks = @(Get-VMHardDiskDrive -VM $_ -ErrorAction Stop | ForEach-Object { $_.Path }) } } \
         | ConvertTo-Json -Depth 3 -Compress } catch { exit 5 }";
    let Ok(done) = rewind_os_platform::process::run(
        "powershell",
        &["-NoProfile", "-NonInteractive", "-Command", script],
    ) else {
        return Ok(Vec::new());
    };
    match done.code {
        Some(0) => {}
        Some(5) => return Err(HYPERV_RIGHTS),
        _ => return Ok(Vec::new()),
    }
    Ok(hyperv_machines(&done.stdout)
        .into_iter()
        .filter_map(|(name, disks)| {
            let folder = disks.first()?.parent()?.to_path_buf();
            Some(Machine {
                kind: Kind::HyperV,
                name,
                bytes: disks.iter().map(|d| file_size(d)).sum(),
                last_used: disks.iter().filter_map(|d| changed(d)).max(),
                folder,
            })
        })
        .collect())
}

/// Where the Android emulator keeps its virtual devices.
fn avd_home() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("ANDROID_AVD_HOME") {
        return Some(PathBuf::from(dir));
    }
    if let Some(dir) = std::env::var_os("ANDROID_USER_HOME") {
        return Some(PathBuf::from(dir).join("avd"));
    }
    Known::Home.path().map(|h| h.join(".android").join("avd"))
}

fn android(task: &Task) -> Vec<Machine> {
    let Some(home) = avd_home() else {
        return Vec::new();
    };
    let mut machines = Vec::new();
    for entry in std::fs::read_dir(home).into_iter().flatten().flatten() {
        let folder = entry.path();
        let real_folder = entry.file_type().is_ok_and(|t| t.is_dir());
        if !real_folder || folder.extension().is_none_or(|e| e != "avd") {
            continue;
        }
        let name = std::fs::read_to_string(folder.join("config.ini"))
            .ok()
            .and_then(|c| vmx_value(&c, "avd.ini.displayname"))
            .or_else(|| {
                folder
                    .file_stem()
                    .map(|s| s.to_string_lossy().replace('_', " "))
            })
            .unwrap_or_default();
        machines.push(Machine {
            kind: Kind::Android,
            name,
            bytes: measured(&folder, task),
            last_used: newest_change(&folder),
            folder,
        });
    }
    machines
}

/// Every virtual machine found on this computer, largest first.
pub fn list(task: &Task) -> Result<Report> {
    let mut report = Report::default();
    task.set_stage("Reading virtual machines");
    report.machines.extend(virtualbox(task));
    report.machines.extend(vmware(task));
    match hyperv() {
        Ok(found) => report.machines.extend(found),
        Err(note) => report.notes.push(note),
    }
    report.machines.extend(android(task));
    report
        .machines
        .sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    report.bytes = report.machines.iter().map(|m| m.bytes).sum();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtualbox_s_list_and_a_machine_s_name_date_and_disks_are_read() {
        let list = r#"<VirtualBox><Global><MachineRegistry>
            <MachineEntry uuid="{1}" src="C:\Users\me\VirtualBox VMs\Debian &amp; co\Debian.vbox"/>
            <MachineEntry uuid="{2}" src="Win11/Win11.vbox"/>
        </MachineRegistry></Global></VirtualBox>"#;
        assert_eq!(
            virtualbox_entries(list),
            [
                r"C:\Users\me\VirtualBox VMs\Debian & co\Debian.vbox",
                "Win11/Win11.vbox"
            ]
        );
        let vbox = r#"<VirtualBox><Machine uuid="{1}" name="Debian 12" OSType="Debian_64" lastStateChange="2025-03-01T10:20:30Z">
            <MediaRegistry><HardDisks>
              <HardDisk uuid="{a}" location="Debian 12.vdi" format="VDI" type="Normal"/>
              <HardDisk uuid="{b}" location="D:\disks\data.vdi" format="VDI"/>
            </HardDisks></MediaRegistry></Machine></VirtualBox>"#;
        let machine = virtualbox_machine(vbox);
        assert_eq!(machine.as_ref().map(|m| m.name.as_str()), Some("Debian 12"));
        assert!(machine.as_ref().is_some_and(|m| m.last_change.is_some()));
        assert_eq!(
            machine.map(|m| m.disks),
            Some(vec![
                "Debian 12.vdi".to_owned(),
                r"D:\disks\data.vdi".to_owned()
            ])
        );
        // Without a name there is no machine.
        assert_eq!(
            virtualbox_machine("<VirtualBox><Machine uuid=\"{1}\"/>"),
            None
        );
    }

    #[test]
    fn vmware_s_inventory_lists_only_machines() {
        let inventory = ".encoding = \"UTF-8\"\nvmlist1.config = \"C:\\VMs\\Ubuntu\\Ubuntu.vmx\"\nvmlist1.DisplayName = \"Ubuntu\"\nvmlist2.config = \"folder0\"\nindex0.field0.name = \"x.vmx\"\n";
        assert_eq!(vmware_inventory(inventory), [r"C:\VMs\Ubuntu\Ubuntu.vmx"]);
        let vmx = "config.version = \"8\"\ndisplayName = \"Ubuntu 24.04\"\n";
        assert_eq!(
            vmx_value(vmx, "displayname").as_deref(),
            Some("Ubuntu 24.04")
        );
    }

    #[test]
    fn hyper_v_s_machines_are_read_whether_one_or_many() {
        let one = r#"{"Name":"Dev","Disks":"C:\\VMs\\Dev.vhdx"}"#;
        assert_eq!(
            hyperv_machines(one),
            [("Dev".to_owned(), vec![PathBuf::from(r"C:\VMs\Dev.vhdx")])]
        );
        let many = r#"[{"Name":"A","Disks":["C:\\a.vhdx","C:\\b.vhdx"]},{"Name":"B","Disks":[]}]"#;
        let machines = hyperv_machines(many);
        assert_eq!(machines.len(), 2);
        assert_eq!(machines.first().map(|m| m.1.len()), Some(2));
        assert!(hyperv_machines("").is_empty());
    }
}
