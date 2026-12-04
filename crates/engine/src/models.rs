//! AI models downloaded to this computer, on every system: Ollama's (a manifest per model,
//! `<models>/manifests-v2/<registry>/<namespace>/<name>/<tag>` since 2026, `manifests` before,
//! naming its layers in `blobs`) and
//! those in Hugging Face's download cache (`<hub>/models--<org>--<name>`).
//!
//! Neither records when a model was last used, so only when it was downloaded is shown.
//! Removing an Ollama model removes its manifest and the layers no other model uses, as
//! `ollama rm` does; removing a Hugging Face model removes its folder in the cache. Both are
//! downloaded again when wanted.

use crate::{EngineError, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Ollama,
    HuggingFace,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Ollama => "Ollama",
            Source::HuggingFace => "Hugging Face",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Model {
    /// Stable id for `models.remove`: `ollama:<name>:<tag>` or `hf:<org>/<name>`.
    pub id: String,
    /// As its tool names it (`llama3.1:8b`, `meta-llama/Llama-3.2-1B`).
    pub name: String,
    pub source: Source,
    /// What it takes, layers it shares with other models included.
    pub bytes: u64,
    /// What removing it gives back: what no other model uses.
    pub frees: u64,
    pub downloaded: Option<DateTime<Utc>>,
}

/// Ollama's models folder: `OLLAMA_MODELS`, or `~/.ollama/models`.
fn ollama_root() -> Option<PathBuf> {
    std::env::var_os("OLLAMA_MODELS")
        .map(PathBuf::from)
        .or_else(|| {
            rewind_os_platform::paths::Known::Home
                .path()
                .map(|h| h.join(".ollama").join("models"))
        })
}

/// Hugging Face's download cache: `HF_HUB_CACHE`, `HF_HOME/hub`, or `~/.cache/huggingface/hub`.
fn hub_root() -> Option<PathBuf> {
    if let Some(hub) = std::env::var_os("HF_HUB_CACHE") {
        return Some(PathBuf::from(hub));
    }
    if let Some(home) = std::env::var_os("HF_HOME") {
        return Some(PathBuf::from(home).join("hub"));
    }
    rewind_os_platform::paths::Known::Home
        .path()
        .map(|h| h.join(".cache").join("huggingface").join("hub"))
}

/// The layer digests an Ollama manifest names, with their sizes.
pub fn manifest_layers(json: &str) -> Vec<Layer> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let one = |v: &serde_json::Value| {
        Some((
            v.get("digest")?.as_str()?.to_owned(),
            v.get("size")?.as_u64()?,
        ))
    };
    value
        .get("layers")
        .and_then(|l| l.as_array())
        .into_iter()
        .flatten()
        .chain(value.get("config"))
        .filter_map(one)
        .filter(|(digest, _)| crate::safety::is_ollama_digest(digest))
        .collect()
}

/// The name Ollama shows for the manifest at `rel` under `manifests`: `name:tag` for its own
/// library, `namespace/name:tag` or `registry/namespace/name:tag` otherwise.
pub fn ollama_name(rel: &Path) -> Option<String> {
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let [registry, namespace, name, tag] = parts.as_slice() else {
        return None;
    };
    // `manifests-v2` writes a host's `:` as `%3A`, and Ollama's own registry as `ollama.com`.
    let registry = registry.replace("%3A", ":").replace("%3a", ":");
    let own = registry == "registry.ollama.ai" || registry == "ollama.com";
    Some(match (own, namespace.as_str()) {
        (true, "library") => format!("{name}:{tag}"),
        (true, _) => format!("{namespace}/{name}:{tag}"),
        _ => format!("{registry}/{namespace}/{name}:{tag}"),
    })
}

/// A layer: its digest and size.
type Layer = (String, u64);
/// A manifest: its path, the model's name and its layers.
type Manifest = (PathBuf, String, Vec<Layer>);

/// Where Ollama keeps its manifests under its models folder: `manifests-v2` since 2026, and
/// `manifests` before (still read; a model can be in both while it moves).
pub const MANIFEST_FOLDERS: [&str; 2] = ["manifests-v2", "manifests"];

/// Every Ollama manifest under `root`: its path, its name and its layers.
fn ollama_manifests(root: &Path) -> Vec<Manifest> {
    let mut found = Vec::new();
    for folder in MANIFEST_FOLDERS {
        found.extend(manifests_in(&root.join(folder)));
    }
    found
}

fn manifests_in(manifests: &Path) -> Vec<Manifest> {
    let mut found = Vec::new();
    let mut stack = vec![manifests.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file()
                && let Some(name) = path.strip_prefix(manifests).ok().and_then(ollama_name)
                && let Ok(json) = std::fs::read_to_string(&path)
            {
                found.push((path, name, manifest_layers(&json)));
            }
        }
    }
    found
}

/// The blob file of a layer digest (`sha256:…` is stored as `sha256-…`).
fn blob(root: &Path, digest: &str) -> PathBuf {
    root.join("blobs").join(digest.replace(':', "-"))
}

fn modified(path: &Path) -> Option<DateTime<Utc>> {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .map(DateTime::<Utc>::from)
}

/// What Ollama's models take on the disk, each layer counted once.
fn ollama_bytes(root: &Path) -> u64 {
    let mut seen = HashSet::new();
    ollama_manifests(root)
        .into_iter()
        .flat_map(|(_, _, layers)| layers)
        .filter(|(d, _)| blob(root, d).is_file() && seen.insert(d.clone()))
        .map(|(_, size)| size)
        .sum()
}

fn ollama_models(root: &Path) -> Vec<Model> {
    let all = ollama_manifests(root);
    let mut seen = HashSet::new();
    all.iter()
        // A model in both folders is one model.
        .filter(|(_, name, _)| seen.insert(name.clone()))
        .map(|(path, name, layers)| {
            let present: Vec<&Layer> = layers
                .iter()
                .filter(|(d, _)| blob(root, d).is_file())
                .collect();
            let shared = |digest: &str| {
                all.iter()
                    .any(|(_, other, l)| other != name && l.iter().any(|(d, _)| d == digest))
            };
            Model {
                id: format!("ollama:{name}"),
                name: name.clone(),
                source: Source::Ollama,
                bytes: present.iter().map(|(_, s)| s).sum(),
                frees: present
                    .iter()
                    .filter(|(d, _)| !shared(d))
                    .map(|(_, s)| s)
                    .sum(),
                downloaded: modified(path),
            }
        })
        .collect()
}

/// `models--org--name` as `org/name`.
pub fn hub_name(folder: &str) -> Option<String> {
    let rest = folder.strip_prefix("models--")?;
    let name = rest.replace("--", "/");
    (!name.is_empty() && !name.contains("..")).then_some(name)
}

fn hub_models(root: &Path) -> Vec<Model> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = hub_name(&entry.file_name().to_string_lossy())?;
            std::fs::symlink_metadata(&path)
                .ok()?
                .is_dir()
                .then_some(())?;
            let bytes =
                crate::walk::measure(&path, &crate::walk::Filter::default(), &crate::Task::new())
                    .bytes;
            Some(Model {
                id: format!("hf:{name}"),
                name,
                source: Source::HuggingFace,
                bytes,
                frees: bytes,
                downloaded: modified(&path.join("snapshots")).or_else(|| modified(&path)),
            })
        })
        .collect()
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    /// Largest first.
    pub models: Vec<Model>,
    /// What they take on the disk, layers shared between Ollama models counted once.
    pub bytes: u64,
}

/// Every AI model downloaded with Ollama or into Hugging Face's cache.
pub fn list() -> Report {
    let ollama = ollama_root();
    let mut models: Vec<Model> = ollama.as_deref().map(ollama_models).unwrap_or_default();
    let hub = hub_root().map(|r| hub_models(&r)).unwrap_or_default();
    let bytes =
        ollama.as_deref().map(ollama_bytes).unwrap_or(0) + hub.iter().map(|m| m.bytes).sum::<u64>();
    models.extend(hub);
    models.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    Report { models, bytes }
}

/// What removing a model did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Removed {
    pub name: String,
    pub bytes: u64,
    /// Files that could not go (in use while Ollama runs the model), with why.
    pub failed: Vec<(PathBuf, String)>,
}

/// Removes the model with this id (from `list()`).
pub fn remove(id: &str) -> Result<Removed> {
    if let Some(name) = id.strip_prefix("ollama:") {
        let root = ollama_root().ok_or_else(|| EngineError::NotFound(id.to_owned()))?;
        return remove_ollama(&root, name);
    }
    if let Some(name) = id.strip_prefix("hf:") {
        let root = hub_root().ok_or_else(|| EngineError::NotFound(id.to_owned()))?;
        return remove_hub(&root, name);
    }
    Err(EngineError::NotFound(id.to_owned()))
}

/// Removes an Ollama model under `root`: its manifests (in either folder), then each of its
/// layers no other model's manifest names.
pub fn remove_ollama(root: &Path, name: &str) -> Result<Removed> {
    let all = ollama_manifests(root);
    let mine: Vec<&Manifest> = all.iter().filter(|(_, n, _)| n == name).collect();
    if mine.is_empty() {
        return Err(EngineError::NotFound(name.to_owned()));
    }
    let mut done = Removed {
        name: name.to_owned(),
        ..Removed::default()
    };
    let gone = |path: &Path, bytes: u64, done: &mut Removed| {
        if !crate::safety::is_ollama_part(root, path) {
            done.failed
                .push((path.to_path_buf(), crate::safety::OUTSIDE_MODELS.to_owned()));
            return false;
        }
        match std::fs::remove_file(path) {
            Ok(()) => {
                done.bytes += bytes;
                true
            }
            Err(err) => {
                done.failed.push((path.to_path_buf(), err.to_string()));
                false
            }
        }
    };
    // The manifests first: if one cannot go, the model's layers stay.
    for (manifest, _, _) in &mine {
        if !gone(manifest, 0, &mut done) {
            return Ok(done);
        }
        // Its folders, once empty (the model's name, then its namespace), go too, as
        // `ollama rm` does; `remove_dir` never removes a folder with anything in it.
        let Some(base) = MANIFEST_FOLDERS
            .iter()
            .map(|f| root.join(f))
            .find(|base| manifest.starts_with(base))
        else {
            continue;
        };
        for folder in manifest.ancestors().skip(1) {
            if folder == base || std::fs::remove_dir(folder).is_err() {
                break;
            }
        }
    }
    let still_used: HashSet<&str> = all
        .iter()
        .filter(|(_, n, _)| n != name)
        .flat_map(|(_, _, l)| l.iter().map(|(d, _)| d.as_str()))
        .collect();
    let mut layers: Vec<&Layer> = mine.iter().flat_map(|(_, _, l)| l.iter()).collect();
    layers.sort();
    layers.dedup();
    for (digest, size) in layers {
        let file = blob(root, digest);
        if !still_used.contains(digest.as_str()) && file.is_file() {
            gone(&file, *size, &mut done);
        }
    }
    Ok(done)
}

/// Removes a Hugging Face model's folder from the cache at `root`.
pub fn remove_hub(root: &Path, name: &str) -> Result<Removed> {
    let folder = root.join(format!("models--{}", name.replace('/', "--")));
    if hub_name(
        &folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    )
    .as_deref()
        != Some(name)
        || !std::fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir())
    {
        return Err(EngineError::NotFound(name.to_owned()));
    }
    if let Some(reason) = crate::safety::Guard::current().cleanup_refusal(&folder) {
        return Err(EngineError::Refused(reason));
    }
    let tally = crate::walk::delete(
        &folder,
        &crate::walk::Filter::default(),
        &crate::Task::new(),
    );
    let mut done = Removed {
        name: name.to_owned(),
        bytes: tally.bytes,
        failed: Vec::new(),
    };
    if tally.failed > 0 {
        done.failed.push((
            folder,
            format!("{} files could not be deleted", tally.failed),
        ));
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest(c: char) -> String {
        format!("sha256:{}", c.to_string().repeat(64))
    }

    fn manifest(layers: &[(char, u64)]) -> String {
        let list: Vec<String> = layers
            .iter()
            .map(|(c, s)| format!(r#"{{"digest":"{}","size":{s}}}"#, digest(*c)))
            .collect();
        format!(r#"{{"schemaVersion":2,"layers":[{}]}}"#, list.join(","))
    }

    fn put(root: &Path, name: &[&str], layers: &[(char, u64)]) -> std::io::Result<()> {
        let path = name
            .iter()
            .fold(root.join("manifests"), |p, part| p.join(part));
        std::fs::create_dir_all(path.parent().unwrap_or(root))?;
        std::fs::write(&path, manifest(layers))?;
        std::fs::create_dir_all(root.join("blobs"))?;
        for (c, size) in layers {
            let size = usize::try_from(*size).unwrap_or(0);
            std::fs::write(blob(root, &digest(*c)), vec![0u8; size])?;
        }
        Ok(())
    }

    #[test]
    fn names_are_shown_as_ollama_and_hugging_face_show_them() {
        assert_eq!(
            ollama_name(Path::new("registry.ollama.ai/library/llama3.1/8b")).as_deref(),
            Some("llama3.1:8b")
        );
        assert_eq!(
            ollama_name(Path::new("hf.co/bartowski/model-GGUF/Q4_K_M")).as_deref(),
            Some("hf.co/bartowski/model-GGUF:Q4_K_M")
        );
        assert_eq!(ollama_name(Path::new("too/short")), None);
        assert_eq!(
            hub_name("models--meta-llama--Llama-3.2-1B").as_deref(),
            Some("meta-llama/Llama-3.2-1B")
        );
        assert_eq!(hub_name("datasets--x--y"), None);
        // A digest that is not one never names a file to remove.
        let odd = r#"{"layers":[{"digest":"sha256:../../etc","size":1}]}"#;
        assert!(manifest_layers(odd).is_empty());
    }

    #[test]
    fn removing_a_model_keeps_the_layers_another_model_uses() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        put(
            root,
            &["registry.ollama.ai", "library", "big", "7b"],
            &[('a', 900), ('c', 50)],
        )?;
        put(
            root,
            &["registry.ollama.ai", "library", "small", "1b"],
            &[('b', 300), ('c', 50)],
        )?;
        std::fs::write(root.join("blobs").join("notes.txt"), "mine")?;

        let models = ollama_models(root);
        // The shared layer counts once in all.
        assert_eq!(ollama_bytes(root), 1250);
        let big = models.iter().find(|m| m.name == "big:7b");
        // It takes its own layer and the shared one; removing it gives back only its own.
        assert_eq!(big.map(|m| (m.bytes, m.frees)), Some((950, 900)));

        let done = remove_ollama(root, "big:7b").map_err(std::io::Error::other)?;
        assert_eq!(done.bytes, 900);
        assert!(done.failed.is_empty());
        assert!(!blob(root, &digest('a')).exists());
        assert!(blob(root, &digest('c')).exists());
        assert!(blob(root, &digest('b')).exists());
        assert!(root.join("blobs").join("notes.txt").exists());
        assert_eq!(
            ollama_models(root)
                .iter()
                .map(|m| m.name.as_str())
                .collect::<Vec<_>>(),
            ["small:1b"]
        );
        assert!(remove_ollama(root, "big:7b").is_err());
        // Its emptied folder went; the other model's and the shared ones stayed.
        let library = root.join("manifests/registry.ollama.ai/library");
        assert!(!library.join("big").exists());
        assert!(library.join("small/1b").is_file());
        Ok(())
    }

    #[test]
    fn models_in_the_newer_manifest_folder_are_read_and_removed_too() -> std::io::Result<()> {
        assert_eq!(
            ollama_name(Path::new("ollama.com/library/qwen3/8b")).as_deref(),
            Some("qwen3:8b")
        );
        assert_eq!(
            ollama_name(Path::new("localhost%3A5000/team/model/v1")).as_deref(),
            Some("localhost:5000/team/model:v1")
        );
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        // Moving to the new folder: the same model in both, and one only in the new one.
        let v2 = |name: &[&str], layers: &[(char, u64)]| -> std::io::Result<()> {
            let path = name
                .iter()
                .fold(root.join("manifests-v2"), |p, part| p.join(part));
            std::fs::create_dir_all(path.parent().unwrap_or(root))?;
            std::fs::write(&path, manifest(layers))?;
            std::fs::create_dir_all(root.join("blobs"))?;
            for (c, size) in layers {
                std::fs::write(
                    blob(root, &digest(*c)),
                    vec![0u8; usize::try_from(*size).unwrap_or(0)],
                )?;
            }
            Ok(())
        };
        put(
            root,
            &["registry.ollama.ai", "library", "qwen3", "8b"],
            &[('a', 700)],
        )?;
        v2(&["ollama.com", "library", "qwen3", "8b"], &[('a', 700)])?;
        v2(&["ollama.com", "library", "gemma3", "4b"], &[('b', 300)])?;
        let names: Vec<String> = ollama_models(root).into_iter().map(|m| m.name).collect();
        assert_eq!(names.iter().filter(|n| *n == "qwen3:8b").count(), 1);
        assert!(names.contains(&"gemma3:4b".to_owned()));
        // Its layer is its own in both folders, so removing it gives it back.
        let done = remove_ollama(root, "qwen3:8b").map_err(std::io::Error::other)?;
        assert_eq!((done.bytes, done.failed.len()), (700, 0));
        assert!(
            !root
                .join("manifests/registry.ollama.ai/library/qwen3")
                .exists()
        );
        assert!(!root.join("manifests-v2/ollama.com/library/qwen3").exists());
        assert!(
            root.join("manifests-v2/ollama.com/library/gemma3/4b")
                .is_file()
        );
        assert!(blob(root, &digest('b')).exists());
        assert!(crate::safety::is_ollama_part(
            root,
            &root.join("manifests-v2/ollama.com/library/gemma3/4b")
        ));
        Ok(())
    }

    #[test]
    fn only_ollama_s_own_files_are_ever_removed() {
        let root = Path::new("/home/a/.ollama/models");
        assert!(crate::safety::is_ollama_part(
            root,
            &root
                .join("blobs")
                .join(format!("sha256-{}", "a".repeat(64)))
        ));
        assert!(crate::safety::is_ollama_part(
            root,
            &root.join("manifests/registry.ollama.ai/library/x/latest")
        ));
        for outside in [
            root.join("blobs/notes.txt"),
            root.join("manifests/../../../.bashrc"),
            root.join("id_ed25519"),
            PathBuf::from("/home/a/.bashrc"),
        ] {
            assert!(
                !crate::safety::is_ollama_part(root, &outside),
                "{}",
                outside.display()
            );
        }
    }
}
