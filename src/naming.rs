//! Output naming rules. A source file is never a destination.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

pub const OUTPUT_EXT: &str = ".mp4";
pub const PART_SUFFIX: &str = ".av1part";

pub const VIDEO_EXTS: &[&str] = &[
    ".mp4", ".mov", ".mkv", ".avi", ".wmv", ".flv", ".webm", ".m4v", ".mts", ".m2ts",
];

pub fn is_video_path(path: &Path) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => {
            let dotted = format!(".{}", ext.to_ascii_lowercase());
            VIDEO_EXTS.contains(&dotted.as_str())
        }
        None => false,
    }
}

/// Python's `os.path.splitext` for a bare file name: a leading dot does not
/// start an extension, and the split is at the last dot.
pub fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(idx) if idx > 0 => {
            let before = &name[..idx];
            if before.chars().any(|c| c != '.') {
                (&name[..idx], &name[idx..])
            } else {
                (name, "")
            }
        }
        _ => (name, ""),
    }
}

fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// `<name>.mp4` without clobbering a `.mp4` source or another planned output.
/// `reserved` holds names this batch is already going to produce.
pub fn default_output_name(source: &str, reserved: Option<&HashSet<String>>) -> String {
    let name = Path::new(source)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (base, ext) = split_ext(&name);
    let mut candidate = format!("{base}{OUTPUT_EXT}");
    if ext.eq_ignore_ascii_case(OUTPUT_EXT) && same_name(&name, &candidate) {
        candidate = format!("{base}.av1{OUTPUT_EXT}");
    } else if let Some(reserved) = reserved {
        let lower = candidate.to_lowercase();
        if reserved.iter().any(|r| r.to_lowercase() == lower) {
            candidate = format!("{base}.av1{OUTPUT_EXT}");
        }
    }
    candidate
}

fn os_append(path: &Path, suffix: &str) -> PathBuf {
    let mut s: OsString = path.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

/// A free `<final>.av1part` (or `<final> (2).av1part`) to encode into.
pub fn unique_work_path(final_path: &Path) -> PathBuf {
    let raw = final_path.to_string_lossy();
    let (stem, ext) = split_ext(&raw);
    let mut work = os_append(final_path, PART_SUFFIX);
    let mut index = 2;
    while work.exists() {
        work = PathBuf::from(format!("{stem} ({index}){ext}{PART_SUFFIX}"));
        index += 1;
    }
    work
}

/// `(final path, path free for writing)` - `x (2).mp4` when `x.mp4` exists.
/// The writing path is always a distinct `.av1part`, so the final file only
/// ever appears through a rename of a finished encode.
pub fn unique_output_path(output_dir: &Path, name: &str) -> (PathBuf, PathBuf) {
    let (stem, ext) = split_ext(name);
    let mut candidate = name.to_string();
    let mut index = 2;
    loop {
        let final_path = output_dir.join(&candidate);
        if !final_path.exists() {
            let work = unique_work_path(&final_path);
            return (final_path, work);
        }
        candidate = format!("{stem} ({index}){ext}");
        index += 1;
    }
}

/// Case-insensitive folder key, the way `os.path.normcase(normpath(...))` is
/// used on Windows.
fn folder_key(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

fn parent_string(path: &str) -> String {
    match Path::new(path).parent() {
        Some(p) => p.to_string_lossy().into_owned(),
        None => String::new(),
    }
}

fn join_string(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_string()
    } else {
        Path::new(folder).join(name).to_string_lossy().into_owned()
    }
}

/// Map each source to its final destination before a batch starts. The plan is
/// fixed up front so no two files in one batch share a destination, an existing
/// file is never replaced, and the queue can show exactly what will be made.
pub fn plan_outputs(sources: &[String], output_dir: &str) -> Vec<(String, String)> {
    let mut folder_for: HashMap<String, HashSet<String>> = HashMap::new();
    for source in sources {
        let folder = if output_dir.is_empty() { parent_string(source) } else { output_dir.to_string() };
        let key = folder_key(&folder);
        folder_for.entry(key).or_insert_with(|| {
            let mut names = HashSet::new();
            if let Ok(entries) = fs::read_dir(&folder) {
                for entry in entries.flatten() {
                    names.insert(entry.file_name().to_string_lossy().to_lowercase());
                }
            }
            names
        });
    }
    let mut used: HashSet<String> = HashSet::new();
    let mut planned = Vec::with_capacity(sources.len());
    for source in sources {
        let folder = if output_dir.is_empty() { parent_string(source) } else { output_dir.to_string() };
        let taken = folder_for.get(&folder_key(&folder));
        let name = default_output_name(source, None);
        let (stem, ext) = split_ext(&name);
        let mut candidate = name.clone();
        let mut index = 2;
        while used.contains(&candidate.to_lowercase())
            || taken.map(|t| t.contains(&candidate.to_lowercase())).unwrap_or(false)
        {
            candidate = format!("{stem} ({index}){ext}");
            index += 1;
        }
        used.insert(candidate.to_lowercase());
        planned.push((source.clone(), join_string(&folder, &candidate)));
    }
    planned
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_ext_matches_python() {
        assert_eq!(split_ext("ep1.mkv"), ("ep1", ".mkv"));
        assert_eq!(split_ext("ep.1.mkv"), ("ep.1", ".mkv"));
        assert_eq!(split_ext("noext"), ("noext", ""));
        assert_eq!(split_ext(".hidden"), (".hidden", ""));
        assert_eq!(split_ext("..mp4"), ("..mp4", ""));
    }

    #[test]
    fn video_extensions() {
        assert!(is_video_path(Path::new(r"D:\a\ep.M2TS")));
        assert!(is_video_path(Path::new("clip.webm")));
        assert!(!is_video_path(Path::new("list.txt")));
        assert!(!is_video_path(Path::new("noext")));
    }
}