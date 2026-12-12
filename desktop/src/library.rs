// SPDX-License-Identifier: MIT
use crate::proof::{hash, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
#[derive(Clone, Serialize, Debug)]
pub struct Model {
    pub id: String,
    pub label: String,
    pub provider: String,
    pub bytes: u64,
    pub parts: usize,
    #[serde(skip)]
    pub path: PathBuf,
}
#[cfg(windows)]
fn local_attributes(attributes: u32) -> bool {
    // REPARSE_POINT, OFFLINE, RECALL_ON_OPEN, UNPINNED, RECALL_ON_DATA_ACCESS.
    attributes & (0x400 | 0x1000 | 0x40000 | 0x100000 | 0x400000) == 0
}

// On Windows a junction is a reparse point but need not be reported as a symlink.
fn local(m: &fs::Metadata) -> bool {
    if m.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if !local_attributes(m.file_attributes()) {
            return false;
        }
    }
    true
}

fn metadata(path: &Path) -> Option<fs::Metadata> {
    fs::symlink_metadata(path).ok().filter(local)
}

fn directory(dir: &Path) -> bool {
    if !dir.is_absolute()
        || dir
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return false;
    }
    let mut parents: Vec<_> = dir.ancestors().collect();
    #[cfg(windows)]
    if !parents
        .last()
        .is_some_and(|root| crate::audit::directory(root).is_ok())
    {
        return false;
    }
    // Inspect parents from the drive root down. Never query a child through an
    // already unsafe junction, symlink or cloud-placeholder directory.
    while let Some(path) = parents.pop() {
        if !metadata(path).is_some_and(|m| m.is_dir()) {
            return false;
        }
    }
    true
}

fn size(path: &Path) -> Option<u64> {
    let m = metadata(path)?;
    (m.is_file() && m.len() != 0).then_some(m.len())
}

fn list(dir: &Path) -> Vec<PathBuf> {
    if !metadata(dir).is_some_and(|m| m.is_dir()) {
        return Vec::new();
    }
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .take(2048)
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect()
}

// The opaque model ID commits to every ordered member, including its own
// length. A stale ID cannot survive a refresh just because the path or the
// total size stayed the same. This is a metadata snapshot, not a weight hash.
#[derive(Default)]
struct Snapshot {
    bytes: u64,
    parts: usize,
    members: Vec<u8>,
}

impl Snapshot {
    fn add(&mut self, file: &Path) -> Option<()> {
        use std::time::UNIX_EPOCH;
        let m = metadata(file)?;
        if !m.is_file() || m.len() == 0 {
            return None;
        }
        let name = file.to_str()?.to_lowercase();
        self.members.extend((name.len() as u64).to_le_bytes());
        self.members.extend(name.as_bytes());
        self.members.extend(m.len().to_le_bytes());
        for stamp in [Some(m.modified().ok()?), m.created().ok()] {
            let nanos = stamp.map_or(i128::MIN, |t| {
                t.duration_since(UNIX_EPOCH).map_or_else(
                    |e| -(e.duration().as_nanos() as i128),
                    |d| d.as_nanos() as i128,
                )
            });
            self.members.extend(nanos.to_le_bytes());
        }
        self.bytes = self.bytes.checked_add(m.len())?;
        self.parts += 1;
        Some(())
    }

    fn id(&self) -> String {
        hash(&self.members)
    }
}

fn record(files: &mut Vec<Model>, file: &Path, provider: &str, label: String, snapshot: Snapshot) {
    let id = snapshot.id();
    if !files.iter().any(|m| m.id == id) {
        files.push(Model {
            id,
            label,
            provider: provider.into(),
            bytes: snapshot.bytes,
            parts: snapshot.parts,
            path: file.to_path_buf(),
        })
    }
}

// Preserve the original path. Ambiguous case-folded duplicates cannot identify a shard.
type Index<'a> = std::collections::BTreeMap<String, Option<&'a Path>>;
fn index(paths: &[PathBuf]) -> Index<'_> {
    let mut entries = Index::new();
    for path in paths {
        if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf"))
            {
                entries
                    .entry(name.to_ascii_lowercase())
                    .and_modify(|v| *v = None)
                    .or_insert(Some(path.as_path()));
            }
        }
    }
    entries
}

fn gguf_entry(file: &Path, siblings: &Index<'_>) -> Option<(String, Snapshot)> {
    if !file.extension()?.eq_ignore_ascii_case("gguf")
        || matches!(
            siblings.get(&file.file_name()?.to_str()?.to_ascii_lowercase()),
            Some(None)
        )
    {
        return None;
    }
    let title = file.file_stem()?.to_str()?;
    let lower = title.to_ascii_lowercase();
    if title.is_empty()
        || title.contains(':')
        || lower.contains("mmproj")
        || lower.contains("vocab-")
        || lower.contains("qwen-image")
        || lower.starts_with("z-image")
        || lower.contains("clip-vit")
        || lower.contains("projector")
    {
        return None;
    }
    let mut snapshot = Snapshot::default();
    snapshot.add(file)?;
    if let Some((front, count)) = lower.rsplit_once("-of-") {
        let (stem, current) = front.rsplit_once('-').unwrap_or(("", front));
        // Ordinary names such as mixture-of-experts are not split declarations.
        if current.starts_with(|c: char| c.is_ascii_digit())
            || count.starts_with(|c: char| c.is_ascii_digit())
        {
            if stem.is_empty()
                || current != "00001"
                || count.len() != 5
                || !count.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            let parts = count.parse::<usize>().ok()?;
            if !(1..=128).contains(&parts) {
                return None;
            }
            for i in 2..=parts {
                let key = format!("{stem}-{i:05}-of-{count}.gguf");
                let shard = siblings.get(&key)?.as_ref()?;
                snapshot.add(shard)?;
            }
            return Some((title[..stem.len()].into(), snapshot));
        }
    }
    Some((title.into(), snapshot))
}

/// Revalidate a trusted catalog entry immediately before dispatch. This checks
/// filesystem metadata only. Identical timestamps and lengths can hide altered
/// bytes, and a loader reopening by path can still race a later replacement.
/// API catalog entries describe only the shape of a pinned loopback endpoint.
/// The server's identity, availability and weights are not verified here.
pub(crate) fn verify_selection(m: &Model) -> Result<()> {
    const STALE: &str = "Model files changed or became unavailable. Refresh the model library.";
    const ENDPOINT: &str = "Invalid loopback endpoint. Refresh the local server catalog.";
    if m.provider == "Ollama API" {
        // The explicit endpoint registry owns the port. Model supplies no path.
        return m
            .path
            .as_os_str()
            .is_empty()
            .then_some(())
            .ok_or_else(|| ENDPOINT.into());
    }
    if m.provider == "Local API" {
        let text = m.path.to_str().ok_or(ENDPOINT)?;
        let port = text.parse::<u16>().map_err(|_| ENDPOINT)?;
        return (port >= 1024 && port.to_string() == text)
            .then_some(())
            .ok_or_else(|| ENDPOINT.into());
    }
    let dir = m.path.parent().filter(|p| directory(p)).ok_or(STALE)?;
    let current = if m.provider == "Ollama" {
        let digest = m
            .path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|name| name.strip_prefix("sha256-"))
            .ok_or(STALE)?;
        if !dir.file_name().is_some_and(|s| s == "blobs")
            || digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(STALE.into());
        }
        let mut snapshot = Snapshot::default();
        snapshot.add(&m.path).ok_or(STALE)?;
        snapshot
    } else {
        let children = list(dir);
        let (title, snapshot) = gguf_entry(&m.path, &index(&children)).ok_or(STALE)?;
        if title != m.label {
            return Err(STALE.into());
        }
        snapshot
    };
    if current.bytes != m.bytes || current.parts != m.parts || current.id() != m.id {
        return Err(STALE.into());
    }
    Ok(())
}

fn gguf(dir: &Path, level: u8, origin: &str, out: &mut Vec<Model>, left: &mut usize) {
    if level == 0 || *left == 0 || !directory(dir) {
        return;
    }
    *left -= 1;
    let children = list(dir);
    let siblings = index(&children);
    for file in siblings.values().flatten() {
        if let Some((title, snapshot)) = gguf_entry(file, &siblings) {
            record(out, file, origin, title, snapshot);
        }
    }
    if level <= 1 {
        return;
    }
    for f in &children {
        if *left == 0 {
            break;
        }
        if metadata(f).is_some_and(|m| m.is_dir())
            && !f.file_name().is_some_and(|name| {
                ["blobs", "refs", ".git", ".cache", "manifests"]
                    .iter()
                    .any(|s| name.eq_ignore_ascii_case(s))
            })
        {
            gguf(f, level - 1, origin, out, left)
        }
    }
}

// Typed fields reject duplicate keys. A missing size is allowed for older
// manifests, but an explicitly supplied size must be a non-null integer.
#[derive(Deserialize)]
struct Manifest {
    layers: Vec<Layer>,
}
#[derive(Deserialize)]
struct Layer {
    #[serde(rename = "mediaType")]
    media_type: String,
    digest: String,
    #[serde(default, deserialize_with = "declared_size")]
    size: Option<u64>,
}
fn declared_size<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> std::result::Result<Option<u64>, D::Error> {
    u64::deserialize(de).map(Some)
}

fn manifest(path: &Path, blobs: &Path) -> Option<(PathBuf, Snapshot)> {
    use std::io::Read;
    const MAX: u64 = 1024 * 1024;
    if size(path)? >= MAX
        || path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf"))
    {
        return None;
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_FLAG_OPEN_REPARSE_POINT. Refuse replacement or writes while reading.
        options.custom_flags(0x00200000).share_mode(1);
    }
    let handle = options.open(path).ok()?;
    let m = handle.metadata().ok()?;
    if !local(&m) || !m.is_file() || m.len() >= MAX {
        return None;
    }
    let mut buf = Vec::new();
    handle.take(MAX).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 != m.len() {
        return None;
    }
    let v: Manifest = serde_json::from_slice(&buf).ok()?;
    let mut found = None;
    for layer in v.layers {
        if layer.media_type != "application/vnd.ollama.image.model" {
            continue;
        }
        let digest = layer.digest.strip_prefix("sha256:")?;
        if found.is_some() || digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let file = blobs.join(format!("sha256-{digest}"));
        let mut snapshot = Snapshot::default();
        snapshot.add(&file)?;
        if layer
            .size
            .is_some_and(|declared| declared != snapshot.bytes)
        {
            return None;
        }
        found = Some((file, snapshot));
    }
    found
}

fn ollama(root: &Path, out: &mut Vec<Model>) {
    let blobs = root.join("blobs");
    let manifests = root.join("manifests");
    if !directory(root) || !directory(&blobs) || !directory(&manifests) {
        return;
    }
    let mut queue = vec![manifests.clone()];
    for _ in 0..768 {
        let Some(f) = queue.pop() else { break };
        let Some(m) = metadata(&f) else { continue };
        if m.is_dir() {
            queue.extend(list(&f).into_iter().take(768 - queue.len()));
            continue;
        }
        let Some(parent) = f.parent().filter(|p| p != &manifests) else {
            continue;
        };
        let Some((file, snapshot)) = manifest(&f, &blobs) else {
            continue;
        };
        let model = parent.file_name().unwrap_or_default().to_string_lossy();
        let tag = f.file_name().unwrap_or_default().to_string_lossy();
        record(out, &file, "Ollama", format!("{model}:{tag}"), snapshot)
    }
}
pub fn discover() -> Vec<Model> {
    let mut out = vec![];
    let mut hubs = BTreeSet::new();
    let here = std::env::current_exe().unwrap_or_default();
    if let Some(p) = here.parent() {
        gguf(&p.join("models"), 2, "Bundled", &mut out, &mut 64)
    }
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        let oroot = home.join(".ollama/models");
        ollama(&oroot, &mut out);
        hubs.insert(home.join(".cache/huggingface/hub"));
        for (name, path) in [
            ("LM Studio", ".lmstudio/models"),
            ("Unsloth", ".unsloth/studio/models"),
            ("Downloads", "Downloads"),
        ] {
            gguf(
                &home.join(path),
                if name == "Downloads" { 1 } else { 4 },
                name,
                &mut out,
                &mut 180,
            )
        }
    }
    for var in ["OLLAMA_MODELS", "HF_HOME", "HF_HUB_CACHE"] {
        if let Some(d) = std::env::var_os(var).map(PathBuf::from) {
            if !d.is_absolute() || d.to_string_lossy().starts_with('\\') {
                continue;
            }
            match var {
                "OLLAMA_MODELS" => ollama(&d, &mut out),
                "HF_HOME" => {
                    hubs.insert(d.join("hub"));
                }
                _ => {
                    hubs.insert(d);
                }
            }
        }
    }
    for h in hubs {
        gguf(&h, 6, "Hugging Face", &mut out, &mut 480)
    }
    out.sort_by_key(|m| {
        (
            m.provider != "Bundled",
            m.provider != "Ollama",
            m.label.to_lowercase(),
        )
    });
    out
}
pub fn browse(folder: bool, stop: &std::sync::atomic::AtomicBool) -> Result<Vec<Model>> {
    let mut out = vec![];
    if folder {
        if let Some(dir) = crate::windows::focus::pick(stop, || {
            rfd::FileDialog::new()
                .set_title("Locate the Ollama models folder or a GGUF library")
                .pick_folder()
        })? {
            crate::audit::directory(&dir)?;
            ollama(&dir, &mut out);
            gguf(&dir, 6, "Folder", &mut out, &mut 512);
        }
    } else if let Some(file) = crate::windows::focus::pick(stop, || {
        rfd::FileDialog::new()
            .add_filter("GGUF", &["gguf"])
            .pick_file()
    })? {
        let parent = file.parent().ok_or("Pick a local model")?;
        crate::audit::directory(parent)?;
        if directory(parent) {
            let siblings = list(parent);
            if let Some((title, snapshot)) = gguf_entry(&file, &index(&siblings)) {
                record(&mut out, &file, "Selected", title, snapshot);
            }
        }
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Only tiny synthetic files. Never use discover(), a user's catalog or a model loader.
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            let root = std::env::temp_dir().join(crate::audit::token());
            fs::create_dir(&root).unwrap();
            Self(root)
        }
        fn file(&self, name: &str, contents: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, contents).unwrap();
            path
        }
        fn scan(&self) -> Vec<Model> {
            let mut models = vec![];
            ollama(&self.0, &mut models);
            gguf(&self.0, 3, "Test", &mut models, &mut 10);
            models
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn inventory_does_not_load() {
        let root = Scratch::new();
        let digest = "a".repeat(64);
        let blob = root.file(&format!("blobs/sha256-{digest}"), b"metadata-only");
        let layer = json!({"mediaType":"application/vnd.ollama.image.model","digest":format!("sha256:{digest}")});
        root.file(
            "manifests/registry.ollama.ai/library/example/test",
            &serde_json::to_vec(&json!({"layers":[layer]})).unwrap(),
        );
        root.file("example-00001-of-00002.gguf", b"metadata");
        root.file("example-00002-of-00002.gguf", b"metadata");
        let found = root.scan();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].label, "example:test");
        assert_eq!(found[0].path, blob);
        assert_eq!(found[1].bytes, 16);
        for model in &found {
            verify_selection(model).unwrap();
        }
        assert!(!serde_json::to_value(&found).unwrap()[0]
            .as_object()
            .unwrap()
            .contains_key("path"));
    }

    #[test]
    fn local_snapshot_rejects_same_length_new_time_and_missing_files() {
        use std::time::{Duration, UNIX_EPOCH};
        let root = Scratch::new();
        let file = root.file("single.gguf", b"abc");
        let model = root.scan().remove(0);
        verify_selection(&model).unwrap();
        assert_eq!(model.id, root.scan()[0].id);
        let handle = fs::OpenOptions::new().write(true).open(&file).unwrap();
        handle
            .set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000))
            .unwrap();
        drop(handle);
        assert!(verify_selection(&model).is_err());
        let updated = root.scan().remove(0);
        assert_ne!(model.id, updated.id);
        verify_selection(&updated).unwrap();
        fs::remove_file(&file).unwrap();
        assert!(verify_selection(&updated).is_err());
    }

    #[test]
    fn local_snapshot_checks_each_member_even_if_total_stays_equal() {
        let root = Scratch::new();
        let first = "parts/Test-00001-of-00002.GGUF";
        let second = "parts/TEST-00002-OF-00002.gguf";
        root.file(first, b"x");
        root.file(second, b"yz");
        let original = root.scan().remove(0);
        verify_selection(&original).unwrap();
        root.file(first, b"xy");
        let tail = root.file(second, b"z");
        let changed = root.scan().remove(0);
        assert_eq!(original.bytes, changed.bytes);
        assert_ne!(original.id, changed.id);
        assert!(verify_selection(&original).is_err());
        verify_selection(&changed).unwrap();
        let mut bad = changed.clone();
        bad.parts = 1;
        assert!(verify_selection(&bad).is_err());
        fs::remove_file(tail).unwrap();
        assert!(verify_selection(&changed).is_err());
    }

    #[test]
    fn ollama_selection_rechecks_pinned_blob_without_relying_on_tag() {
        let root = Scratch::new();
        let digest = "a".repeat(64);
        let file = format!("blobs/sha256-{digest}");
        let layer = json!({"mediaType":"application/vnd.ollama.image.model","digest":format!("sha256:{digest}"),"size":3});
        let tag = root.file(
            "manifests/example/model/latest",
            &serde_json::to_vec(&json!({"layers":[layer]})).unwrap(),
        );
        root.file(&file, b"abc");
        let m = root.scan().remove(0);
        fs::remove_file(tag).unwrap();
        verify_selection(&m).unwrap();
        let mut changed = m.clone();
        changed.path = root.file("blobs/sha256-short", b"abc");
        assert!(verify_selection(&changed).is_err());
        changed = m.clone();
        changed.bytes = 2;
        assert!(verify_selection(&changed).is_err());
        root.file(&file, b"longer");
        assert!(verify_selection(&m).is_err());
        fs::remove_file(&m.path).unwrap();
        assert!(verify_selection(&m).is_err());
    }

    #[test]
    fn endpoints_check_shape_only_without_connecting() {
        let mut m = Model {
            provider: "Ollama API".into(),
            path: PathBuf::new(),
            label: "test".into(),
            bytes: 0,
            parts: 1,
            id: String::new(),
        };
        verify_selection(&m).unwrap();
        m.path = "11434".into();
        assert!(verify_selection(&m).is_err());
        m.provider = "Local API".into();
        for value in ["1024", "11434", "65535"] {
            m.path = value.into();
            verify_selection(&m).unwrap();
        }
        for value in [
            "",
            "0",
            "1023",
            "65536",
            "01024",
            "+1024",
            " 1234",
            "127.0.0.1:8080",
            "https://host.invalid",
        ] {
            m.path = value.into();
            assert!(verify_selection(&m).is_err());
        }
    }

    #[test]
    fn split_matrix_checks_each_member_and_preserves_path() {
        for (first, second) in [
            ("Model-00001-of-00002.gguf", "Model-00002-of-00002.gguf"),
            ("Model-00001-of-00002.GGUF", "Model-00002-of-00002.GGUF"),
            ("Model-00001-OF-00002.gguf", "Model-00002-OF-00002.gguf"),
            ("Model-00001-Of-00002.GgUf", "model-00002-oF-00002.gGuF"),
        ] {
            for (a, b) in [(1, 2), (0, 2), (1, 0), (0, 0), (-1, 2), (1, -1)] {
                let root = Scratch::new();
                for (name, len) in [(first, a), (second, b)] {
                    if len >= 0 {
                        root.file(name, &vec![1; len as usize]);
                    }
                }
                let found = root.scan();
                if a == 1 && b == 2 {
                    assert_eq!(found.len(), 1);
                    let model = &found[0];
                    assert_eq!(
                        (model.label.as_str(), model.bytes, model.parts),
                        ("Model", 3, 2)
                    );
                    assert_eq!(model.path, root.0.join(first));
                } else {
                    assert!(found.is_empty(), "{first} {a} {b} {found:?}");
                }
            }
        }
    }

    #[test]
    fn single_files_and_hidden_auxiliary_inputs() {
        let root = Scratch::new();
        for name in [
            "mmproj.gguf",
            "test-mmproj-F16.GGUF",
            "QWEN-IMAGE.gguf",
            "clip-vit.gguf",
            "foo-projector.gguf",
            "z-image.gguf",
            "vocab-test.gguf",
            "file.gguf.partial",
            "BLOBS/wrong.gguf",
            "MANIFESTS/wrong.gguf",
            ".CACHE/wrong.gguf",
            "refs/wrong.gguf",
            ".git/wrong.gguf",
        ] {
            root.file(name, b"a");
        }
        root.file("empty.gguf", b"");
        root.file("Mixture-of-Experts.GGUF", b"xyz");
        let mut found = root.scan();
        gguf(&root.0, 3, "Again", &mut found, &mut 10);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].label, "Mixture-of-Experts");
        assert_eq!(found[0].bytes, 3);
        assert_eq!(found[0].parts, 1);
    }

    #[test]
    fn reject_bad_counts_incomplete_sets_and_nonfiles() {
        let root = Scratch::new();
        for name in [
            "zero-00001-of-00000",
            "invalid-00000-of-00001",
            "huge-00001-of-00129",
            "bad-0000a-of-00002",
            "bad-00001-of-0000b",
            "bad-1-of-2",
            "gap-00001-of-00003",
            "gap-00003-of-00003",
            "dir-00001-of-00002",
            "wrong-00001-of-00002",
            "wrong-00002-of-00003",
        ] {
            root.file(&format!("{name}.gguf"), b"x");
        }
        fs::create_dir(root.0.join("dir-00002-of-00002.gguf")).unwrap();
        assert!(root.scan().is_empty());
        root.file("gap-00002-OF-00003.GGUF", b"xx");
        let models = root.scan();
        assert_eq!(models.len(), 1);
        assert_eq!((models[0].parts, models[0].bytes), (3, 4));
    }

    #[test]
    fn manifest_requires_one_valid_declaration_and_matching_blob() {
        let root = Scratch::new();
        let d = "c".repeat(64);
        let tag = "manifests/registry.example/library/test/latest";
        let blob = format!("blobs/sha256-{d}");
        let model = json!({"mediaType":"application/vnd.ollama.image.model","digest":format!("sha256:{d}"),"size":3});
        let valid = json!({"layers":[model]});
        root.file(tag, &serde_json::to_vec(&valid).unwrap());
        assert!(root.scan().is_empty());
        root.file(&blob, b"");
        assert!(root.scan().is_empty());
        root.file(&blob, b"xx");
        assert!(root.scan().is_empty());
        root.file(&blob, b"xyz");
        assert_eq!(root.scan().len(), 1);
        let mut invalid = vec![
            json!({}),
            json!({"layers":false}),
            json!({"layers":[]}),
            json!({"layers":[model,model]}),
            json!({"layers":[model,{"mediaType":"application/vnd.ollama.image.model"}]}),
        ];
        for (key, value) in [
            ("size", json!(0)),
            ("size", json!(-1)),
            ("size", json!("3")),
            ("size", json!(null)),
            ("digest", json!("sha256:../bad")),
            ("digest", json!(format!("sha256:{}", "g".repeat(64)))),
            ("digest", json!(format!("sha512:{d}"))),
            ("digest", json!("sha256:c")),
            ("mediaType", json!("application/vnd.ollama.image.projector")),
        ] {
            let mut changed = valid.clone();
            changed["layers"][0][key] = value;
            invalid.push(changed);
        }
        for bad in invalid {
            root.file(tag, &serde_json::to_vec(&bad).unwrap());
            assert!(root.scan().is_empty(), "{bad}");
        }
        root.file(tag, b"not a manifest");
        assert!(root.scan().is_empty());
        let duplicate = format!(r#"{{"layers":[],"layers":[{model}]}}"#);
        root.file(tag, duplicate.as_bytes());
        assert!(root.scan().is_empty());
        let duplicate = valid
            .to_string()
            .replace(r#""size":3"#, r#""size":1,"size":3"#);
        root.file(tag, duplicate.as_bytes());
        assert!(root.scan().is_empty());
    }

    #[test]
    fn aliases_cannot_satisfy_a_missing_shard() {
        let root = Scratch::new();
        let first = root.file("m-00001-of-00002.gguf", b"a");
        let second = root.file("M-00002-of-00002.gguf", b"b");
        // Simulate a case-sensitive directory on a case-insensitive test host.
        let aliases = [first.clone(), second, root.0.join("m-00002-OF-00002.GGUF")];
        assert!(gguf_entry(&first, &index(&aliases)).is_none());
    }

    #[test]
    fn largest_allowed_set_checks_even_the_last_shard() {
        let root = Scratch::new();
        for i in 1..=128 {
            root.file(&format!("Max-{i:05}-of-00128.gguf"), b"x");
        }
        let models = root.scan();
        assert_eq!(models.len(), 1);
        assert_eq!((models[0].parts, models[0].bytes), (128, 128));
        root.file("Max-00128-of-00128.gguf", b"");
        assert!(root.scan().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn reject_windows_reparse_and_placeholder_flags() {
        assert!(local_attributes(0x20));
        assert!(local_attributes(0x10));
        for flag in [0x400, 0x1000, 0x40000, 0x100000, 0x400000] {
            assert!(!local_attributes(0x20 | flag));
            assert!(!local_attributes(0x10 | flag));
        }
    }
}
