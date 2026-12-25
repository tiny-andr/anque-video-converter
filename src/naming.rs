//! Output naming rules. A source file is never a destination, and an existing
//! finished file is never overwritten.
//!
//! Three user-facing modes live here, all taking the extension from the chosen
//! output template:
//! - `Original`: `<source base><template extension>` (the extension changes to
//!   the target container, but the main name is kept; no codec tag is inserted).
//! - `RandomSuffix`: `<source base>-<four lowercase ASCII letters><ext>`.
//! - `Custom`: one sanitized, user-edited main name. The first result uses it
//!   verbatim when free; later/colliding results get ` (2)`, ` (3)`, … so
//!   nothing is ever overwritten.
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

/// Display form of [`VIDEO_EXTS`] for user-facing hints. Keep in sync with
/// the table above (the installer registry and file dialog filters too).
pub const VIDEO_EXTS_DISPLAY: &str = "MP4 · MOV · MKV · AVI · WMV · FLV · WEBM · M4V · MTS · M2TS";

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

/// Make arbitrary text safe as the main component of a Windows file name.
/// Explorer-sourced names are normally already legal; this is the hard gate
/// for typed text too: path separators/reserved punctuation and control
/// characters become `_`, trailing dots/spaces are dropped, reserved DOS
/// device names are prefixed, and overlong names are bounded. An all-invalid
/// input yields an empty string so callers can fall back to the first source.
pub fn sanitize_custom_base(input: &str) -> String {
    let mut out = String::with_capacity(input.len().min(512));
    for ch in input.chars() {
        let unsafe_char = ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*');
        out.push(if unsafe_char { '_' } else { ch });
        if out.chars().count() >= 180 {
            break;
        }
    }
    let mut cleaned = out.trim().trim_end_matches(['.', ' ']).to_string();
    if cleaned.is_empty() || cleaned.chars().all(|c| c == '.') {
        return String::new();
    }
    // CON, PRN, NUL… are device names even with an extension on Windows.
    let stem = cleaned.split('.').next().unwrap_or("").trim_end_matches(' ');
    let upper = stem.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.len() == 4
            && matches!(upper.as_bytes()[3], b'1'..=b'9'));
    if reserved {
        cleaned.insert(0, '_');
    }
    cleaned
}

/// Default text offered for the custom-name field: the first source's main
/// name, already safe. Empty when there is no file yet.
pub fn default_custom_base(source: Option<&str>) -> String {
    source.map(|p| sanitize_custom_base(&output_base_name(p))).unwrap_or_default()
}

/// The concrete main name a task will use. User text wins after sanitizing;
/// blank/all-invalid input falls back to the first source, then to `output`.
pub fn resolved_custom_base(custom: &str, sources: &[String]) -> String {
    let typed = sanitize_custom_base(custom);
    if !typed.is_empty() {
        return typed;
    }
    sources
        .iter()
        .find_map(|s| {
            let name = sanitize_custom_base(&output_base_name(s));
            (!name.is_empty()).then_some(name)
        })
        .unwrap_or_else(|| "output".to_string())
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

#[cfg(test)]
fn plan_outputs_with_ext<F: FnMut() -> String>(
    sources: &[String],
    output_dir: &str,
    requested: FileNameMode,
    ext: &str,
    next_suffix: F,
) -> Vec<(String, String)> {
    plan_outputs_with_ext_custom(sources, output_dir, requested, ext, "", next_suffix)
}

fn plan_outputs_with_ext_custom<F: FnMut() -> String>(
    sources: &[String],
    output_dir: &str,
    requested: FileNameMode,
    ext: &str,
    custom: &str,
    mut next_suffix: F,
) -> Vec<(String, String)> {
    let mode = effective_file_name_mode(requested, output_dir, sources);
    let custom_base = (mode == FileNameMode::Custom).then(|| resolved_custom_base(custom, sources));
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
            FileNameMode::Custom => {
                let base = custom_base.as_deref().unwrap_or("output");
                let mut candidate = format!("{base}{ext}");
                let mut index = 2;
                while is_taken(&candidate) {
                    candidate = format!("{base} ({index}){ext}");
                    index += 1;
                }
                candidate
            }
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
    plan_outputs_named(sources, output_dir, requested, ext, "")
}

/// Full planner including the draft's custom main name. Only `Custom` reads
/// `custom`; other modes ignore it. Custom names still honour in-batch and
/// on-disk collisions with ` (2)`, ` (3)`, … while keeping the template's
/// extension, so a custom name can never overwrite a source or existing file.
pub fn plan_outputs_named(
    sources: &[String],
    output_dir: &str,
    requested: FileNameMode,
    ext: &str,
    custom: &str,
) -> Vec<(String, String)> {
    plan_outputs_with_ext_custom(sources, output_dir, requested, ext, custom, random_suffix)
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
        // The planned custom name is already sanitized. If someone creates
        // that file mid-encode, number it exactly like an original collision.
        FileNameMode::Custom => unique_output_path(output_dir, planned_name),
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

    #[test]
    fn custom_names_are_sanitized_for_windows_without_hurting_unicode() {
        assert_eq!(sanitize_custom_base("旅行 纪录片.final"), "旅行 纪录片.final");
        assert_eq!(sanitize_custom_base(r#"a<b>c:d"e/f\g|h?i*j"#), "a_b_c_d_e_f_g_h_i_j");
        assert_eq!(sanitize_custom_base("line\nbreak\0nul\tend"), "line_break_nul_end");
        assert_eq!(sanitize_custom_base("  trailing dots and spaces...  "), "trailing dots and spaces");
        assert_eq!(sanitize_custom_base("..."), "", "all-dot names are not valid Windows basenames");
        assert_eq!(sanitize_custom_base("CON"), "_CON");
        assert_eq!(sanitize_custom_base("com1.anything"), "_com1.anything");
        assert_eq!(sanitize_custom_base("NUL.txt"), "_NUL.txt");
        assert_eq!(sanitize_custom_base("console"), "console", "only real device names are reserved");
        assert_eq!(sanitize_custom_base("COM10"), "COM10");
        assert_eq!(sanitize_custom_base("   "), "");
        let bounded = sanitize_custom_base(&"长".repeat(240));
        assert_eq!(bounded.chars().count(), 180);
        assert_eq!(default_custom_base(Some(r"D:\片库\旅行.final.MKV")), "旅行.final");
        assert_eq!(default_custom_base(None), "");
    }

    #[test]
    fn custom_output_uses_the_literal_base_numbers_collisions_and_never_overwrites() {
        let out = std::env::temp_dir().join(format!("anque-naming-custom-{}", std::process::id()));
        let _ = fs::remove_dir_all(&out);
        fs::create_dir_all(&out).unwrap();
        fs::write(out.join("成片.mp4"), b"already mine").unwrap();
        let sources = vec![r"D:\src\first.mkv".to_string(), r"D:\src\second.mov".to_string()];
        let out_text = out.to_string_lossy().into_owned();
        let plan = plan_outputs_named(&sources, &out_text, FileNameMode::Custom, ".mp4", "成片");
        assert_eq!(Path::new(&plan[0].1), out.join("成片 (2).mp4"), "an existing file is never overwritten");
        assert_eq!(Path::new(&plan[1].1), out.join("成片 (3).mp4"), "a batch shares one custom name without clobbering its first output");
        assert!(out.join("成片.mp4").is_file());
        assert_eq!(fs::read(out.join("成片.mp4")).unwrap(), b"already mine");

        // Blank or entirely invalid text falls back to the first source's
        // sanitized main name, not a path separator or unnamed output.
        let fallback = plan_outputs_named(&sources[..1], &out_text, FileNameMode::Custom, ".mkv", "   ");
        assert_eq!(Path::new(&fallback[0].1), out.join("first.mkv"));
        let explicit = plan_outputs_named(&sources, &out_text, FileNameMode::Custom, ".mkv", r"..\..\evil:name?");
        assert_eq!(Path::new(&explicit[0].1).parent(), Some(out.as_path()));
        assert_eq!(Path::new(&explicit[0].1).file_name().unwrap().to_string_lossy(), ".._.._evil_name_.mkv");
        let reserved = plan_outputs_named(&sources[..1], &out_text, FileNameMode::Custom, ".mp4", "CON");
        assert_eq!(Path::new(&reserved[0].1), out.join("_CON.mp4"));

        // Late publication: if the custom destination appears mid-encode,
        // number it instead of replacing that file.
        let (retry, work) = next_free_output_path_for(&out, "成片.mp4", &sources[0], FileNameMode::Custom, ".mp4");
        assert_eq!(retry, out.join("成片 (2).mp4"));
        assert_eq!(work, out.join("成片 (2).mp4.part"));
        let _ = fs::remove_dir_all(&out);
    }
}