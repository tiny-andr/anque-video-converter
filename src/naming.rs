//! Output naming rules. A source file is never a destination, and an existing
//! finished file is never overwritten.
//!
//! Two user-facing modes live here, both taking the extension from the chosen
//! output template:
//! - `Original`: `<source base><template extension>` (the extension changes to
//!   the target container, but the main name is kept; no codec tag is inserted).
//! - `RandomSuffix`: `<source base>-<four lowercase ASCII letters><ext>`.
//!
//! The extension-less wrappers (`original_output_name`, `plan_outputs`, ...)
//! default to `.mp4` and preserve the 1.0.4 AV1→MP4 behaviour.
//!
//! If the output folder is also the source folder of any unfinished task,
//! Original is unsafe and the effective mode is forced to RandomSuffix. The
//! caller decides which tasks are unfinished; completed history never locks
//! settings for a later batch.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::presets::FileNameMode;

pub const OUTPUT_EXT: &str = ".mp4";
/// Neutral suffix for unfinished work files, whatever their final container.
pub const PART_SUFFIX: &str = ".part";
pub const RANDOM_SUFFIX_LEN: usize = 4;
const SUFFIX_ALPHABET: &[u8; 26] = b"abcdefghijklmnopqrstuvwxyz";
/// 26 * 9 = 234. Accepting bytes below this and taking modulo 26 gives every
/// letter exactly nine byte values; the remaining 22 values are rejected.
const SUFFIX_REJECTION_LIMIT: u8 = 234;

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

/// Source file name without its final extension, preserving every other dot
/// and all Unicode text. `旅行.final.MKV` -> `旅行.final`.
pub fn output_base_name(source: &str) -> String {
    let name = Path::new(source)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    split_ext(&name).0.to_string()
}

/// Mode 1 with an explicit template extension:
/// `ep1.mkv` -> `ep1<ext>`.
pub fn original_output_name_with_ext(source: &str, ext: &str) -> String {
    format!("{}{ext}", output_base_name(source))
}

/// Mode 2 with an explicit template extension.
pub fn suffixed_output_name_with_ext(source: &str, suffix: &str, ext: &str) -> String {
    format!("{}-{suffix}{ext}", output_base_name(source))
}

/// Mode 1 default: keep the main file name and write a normal MP4.
/// `ep1.mp4` -> `ep1.mp4`, `ep1.mkv` -> `ep1.mp4`.
pub fn original_output_name(source: &str) -> String {
    original_output_name_with_ext(source, OUTPUT_EXT)
}

/// Mode 2 default: main file name, a fixed hyphen, four letters and `.mp4`.
pub fn suffixed_output_name(source: &str, suffix: &str) -> String {
    suffixed_output_name_with_ext(source, suffix, OUTPUT_EXT)
}

fn suffix_from_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(RANDOM_SUFFIX_LEN);
    for &b in bytes {
        if b < SUFFIX_REJECTION_LIMIT {
            out.push(SUFFIX_ALPHABET[(b % 26) as usize] as char);
            if out.len() == RANDOM_SUFFIX_LEN {
                break;
            }
        }
    }
    out
}

/// Four random lowercase ASCII letters from the OS random source. No digits,
/// punctuation, uppercase variants or locale-dependent characters are used.
pub fn random_suffix() -> String {
    let mut out = String::with_capacity(RANDOM_SUFFIX_LEN);
    let mut buf = [0u8; 32];
    while out.len() < RANDOM_SUFFIX_LEN {
        getrandom::getrandom(&mut buf).expect("operating system random source is unavailable");
        out.push_str(&suffix_from_bytes(&buf));
    }
    out.truncate(RANDOM_SUFFIX_LEN);
    out
}

fn os_append(path: &Path, suffix: &str) -> PathBuf {
    let mut s: OsString = path.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

/// A free `<final>.part` (or `<final> (2).part`) to encode into.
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

/// Original-name collision rule: `(2)`, `(3)`, … Existing files are never
/// replaced; the writing path is always a distinct `.part`.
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

/// Case-insensitive Windows folder key. Forward and backward slashes are the
/// same separator and trailing separators do not distinguish a directory.
pub fn folder_key(path: &str) -> String {
    let normalized = path.trim().replace('/', "\\");
    let trimmed = normalized.trim_end_matches('\\');
    if trimmed.is_empty() && !normalized.is_empty() {
        normalized.to_lowercase()
    } else {
        trimmed.to_lowercase()
    }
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

/// True when writing into `output_dir` must not use original names because
/// any unfinished source already lives in that folder. `sources` must contain
/// only unfinished tasks (pending, running, paused), never completed history.
/// An empty output folder means "beside each source", which is always blocked.
pub fn original_name_blocked(output_dir: &str, unfinished_sources: &[String]) -> bool {
    if unfinished_sources.is_empty() {
        return false;
    }
    if output_dir.trim().is_empty() {
        return true;
    }
    let out_key = folder_key(output_dir);
    unfinished_sources.iter().any(|source| folder_key(&parent_string(source)) == out_key)
}

/// What the planner will actually do for this request. The UI uses the same
/// function for its selected state; the planner calls it again as a hard gate.
pub fn effective_file_name_mode(requested: FileNameMode, output_dir: &str, unfinished_sources: &[String]) -> FileNameMode {
    if requested == FileNameMode::Original && original_name_blocked(output_dir, unfinished_sources) {
        FileNameMode::RandomSuffix
    } else {
        requested
    }
}

fn plan_outputs_with_ext<F: FnMut() -> String>(
    sources: &[String],
    output_dir: &str,
    requested: FileNameMode,
    ext: &str,
    mut next_suffix: F,
) -> Vec<(String, String)> {
    let mode = effective_file_name_mode(requested, output_dir, sources);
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
        let is_taken = |name: &str| used.contains(&name.to_lowercase()) || taken.map(|t| t.contains(&name.to_lowercase())).unwrap_or(false);
        let candidate = match mode {
            FileNameMode::Original => {
                let base = original_output_name_with_ext(source, ext);
                let (stem, ext) = split_ext(&base);
                let (stem, ext) = (stem.to_string(), ext.to_string());
                let mut candidate = base;
                let mut index = 2;
                while is_taken(&candidate) {
                    candidate = format!("{stem} ({index}){ext}");
                    index += 1;
                }
                candidate
            }
            FileNameMode::RandomSuffix => loop {
                let candidate = suffixed_output_name_with_ext(source, &next_suffix(), ext);
                if !is_taken(&candidate) {
                    break candidate;
                }
            },
        };
        used.insert(candidate.to_lowercase());
        planned.push((source.clone(), join_string(&folder, &candidate)));
    }
    planned
}

/// Test-only deterministic helper for the default `.mp4` extension.
#[cfg(test)]
fn plan_outputs_with<F: FnMut() -> String>(
    sources: &[String],
    output_dir: &str,
    requested: FileNameMode,
    next_suffix: F,
) -> Vec<(String, String)> {
    plan_outputs_with_ext(sources, output_dir, requested, OUTPUT_EXT, next_suffix)
}

/// Map each unfinished source to its final destination before a batch starts,
/// using the chosen template's extension. The whole batch uses one effective
/// mode: if ANY source shares the output folder, Original is disabled for
/// every task in that plan. Existing files are never replaced.
pub fn plan_outputs_for(sources: &[String], output_dir: &str, requested: FileNameMode, ext: &str) -> Vec<(String, String)> {
    plan_outputs_with_ext(sources, output_dir, requested, ext, random_suffix)
}

/// Default `.mp4` planner kept for existing callers and tests.
pub fn plan_outputs(sources: &[String], output_dir: &str, requested: FileNameMode) -> Vec<(String, String)> {
    plan_outputs_for(sources, output_dir, requested, OUTPUT_EXT)
}

/// Pick the next free destination when a finished file lost its planned name
/// to an external file, for the batch's template extension. Original mode
/// numbers `(2)`, `(3)`; RandomSuffix mode keeps the base name and draws a
/// fresh four-letter suffix instead.
pub fn next_free_output_path_for(
    output_dir: &Path,
    planned_name: &str,
    source: &str,
    mode: FileNameMode,
    ext: &str,
) -> (PathBuf, PathBuf) {
    match mode {
        FileNameMode::Original => unique_output_path(output_dir, planned_name),
        FileNameMode::RandomSuffix => loop {
            let final_path = output_dir.join(suffixed_output_name_with_ext(source, &random_suffix(), ext));
            if !final_path.exists() {
                let work = unique_work_path(&final_path);
                return (final_path, work);
            }
        },
    }
}

/// Default `.mp4` late-publish helper, preserved for existing tests.
pub fn next_free_output_path(output_dir: &Path, planned_name: &str, source: &str, mode: FileNameMode) -> (PathBuf, PathBuf) {
    next_free_output_path_for(output_dir, planned_name, source, mode, OUTPUT_EXT)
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

    #[test]
    fn odd_bytes_map_uniformly_to_the_26_lowercase_letters_only() {
        let top = suffix_from_bytes(&[0, 9, 18, 233]);
        assert_eq!(top, "ajsz", "234 accepted values cover all 26 letters nine times");
        assert_eq!(suffix_from_bytes(&[234, 235, 255, 25, 26, 27, 28]), "zabc");
        for b in 0..SUFFIX_REJECTION_LIMIT {
            let s = suffix_from_bytes(&[b, b, b, b]);
            assert_eq!(s.len(), RANDOM_SUFFIX_LEN);
            assert!(s.bytes().all(|c| c.is_ascii_lowercase()));
        }
    }

    #[test]
    fn duplicate_bases_reroll_until_free_within_the_batch() {
        let sources = vec![r"C:\one\ep.mp4".to_string(), r"D:\two\ep.mp4".to_string()];
        let draws = ["aaaa", "aaaa", "bbbb"];
        let mut i = 0usize;
        let plan = plan_outputs_with(&sources, r"E:\out", FileNameMode::RandomSuffix, || {
            let s = draws[i].to_string();
            i += 1;
            s
        });
        let get = |src: &str| plan.iter().find(|(s, _)| s == src).unwrap().1.clone();
        assert_eq!(get(r"C:\one\ep.mp4"), r"E:\out\ep-aaaa.mp4");
        assert_eq!(get(r"D:\two\ep.mp4"), r"E:\out\ep-bbbb.mp4");
        assert_eq!(i, 3, "the colliding aaaa draw was rejected and rerolled");
    }

    #[test]
    fn windows_folder_keys_ignore_case_slash_direction_and_trailing_separator() {
        assert_eq!(folder_key(r"C:\Users\Me\Videos\\"), folder_key("c:/users/me/videos/"));
        assert_ne!(folder_key(r"C:\Videos"), folder_key(r"C:\Videos\Sub"));
    }
}