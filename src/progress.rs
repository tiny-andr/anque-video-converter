//! ffmpeg progress parsing and human formatting. No GUI or process code here.

fn parse_clock(hours: &str, minutes: &str, seconds: &str, fraction: Option<&str>) -> Option<f64> {
    let h: i64 = hours.parse().ok()?;
    let m: i64 = minutes.parse().ok()?;
    let s: i64 = seconds.parse().ok()?;
    let mut total = (h * 3600 + m * 60 + s) as f64;
    if let Some(frac) = fraction {
        if !frac.is_empty() {
            total += format!("0.{frac}").parse::<f64>().ok()?;
        }
    }
    Some(total)
}

fn find_clock(text: &str, needle: &str) -> Option<f64> {
    let start = text.find(needle)? + needle.len();
    let rest = &text[start..];
    let bytes = rest.as_bytes();
    let mut i = 0;
    let mut parts: Vec<&str> = Vec::new();
    while i < bytes.len() && parts.len() < 3 {
        let b = bytes[i];
        if !b.is_ascii_digit() {
            return None;
        }
        let s = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        parts.push(&rest[s..i]);
        if parts.len() < 3 {
            if i >= bytes.len() || bytes[i] != b':' {
                return None;
            }
            i += 1;
        }
    }
    if parts.len() != 3 {
        return None;
    }
    let mut fraction: Option<&str> = None;
    if i < bytes.len() && bytes[i] == b'.' {
        let s = i + 1;
        let mut j = s;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        fraction = Some(&rest[s..j]);
    }
    parse_clock(parts[0], parts[1], parts[2], fraction)
}

/// Media length in seconds from an ffmpeg banner line; `None` for `N/A`.
pub fn parse_duration(text: &str) -> Option<f64> {
    let needle = "Duration:";
    let idx = text.find(needle)?;
    let rest = &text[idx + needle.len()..];
    let trimmed = rest.trim_start();
    let seconds = find_clock(trimmed, "")?;
    if seconds > 0.0 {
        Some(seconds)
    } else {
        None
    }
}

/// The `time=` position ffmpeg reports on its status lines, in seconds.
pub fn parse_progress_time(line: &str) -> Option<f64> {
    find_clock(line, "time=")
}

/// Turn ffmpeg's live `-progress pipe:1` output into a percentage and position.
#[derive(Clone, Debug, Default)]
pub struct ProgressTracker {
    pub total: Option<f64>,
    pub position: f64,
    pub finished: bool,
}

impl ProgressTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_total(total: Option<f64>) -> Self {
        Self { total, position: 0.0, finished: false }
    }

    /// Feed one output line. Returns (percent or None, position seconds).
    pub fn feed(&mut self, line: &str) -> (Option<f64>, f64) {
        let line = line.trim();
        if line.contains("Duration:") && self.total.is_none() {
            self.total = parse_duration(line);
        } else if let Some(raw) = line
            .strip_prefix("out_time_us=")
            .or_else(|| line.strip_prefix("out_time_ms="))
        {
            match raw.trim().parse::<f64>() {
                Ok(value) => {
                    // out_time_ms is really microseconds too (an ffmpeg naming wart).
                    self.position = (value / 1_000_000.0).max(0.0);
                }
                // libaom reports out_time_us=N/A between frames; keep the last
                // known position instead of blanking the percentage.
                Err(_) => return (self.percent(), self.position),
            }
        } else if line.starts_with("out_time=") {
            if let Some(seconds) = parse_progress_time(line) {
                self.position = seconds;
            }
        } else if let Some(value) = line.strip_prefix("progress=") {
            if value.trim() == "end" {
                self.finished = true;
                if let Some(total) = self.total {
                    if total > 0.0 {
                        self.position = self.position.max(total);
                    }
                }
            }
        } else if line.contains("time=") {
            if let Some(seconds) = parse_progress_time(line) {
                self.position = seconds;
            }
        }
        (self.percent(), self.position)
    }

    /// `None` means "nothing to show yet", never a fake 0%.
    pub fn percent(&self) -> Option<f64> {
        match self.total {
            Some(total) if total > 0.0 && self.position > 0.0 => {
                Some((self.position / total * 100.0).clamp(0.0, 100.0))
            }
            _ => None,
        }
    }
}

/// `42s` below a minute, `3m20s` below an hour, `1h03m` above - for ETAs.
pub fn format_seconds_opt(seconds: Option<f64>) -> String {
    match seconds {
        Some(s) if s.is_finite() && s >= 0.0 => format_seconds(s),
        _ => "--".to_string(),
    }
}

pub fn format_seconds(seconds: f64) -> String {
    if !seconds.is_finite() || seconds < 0.0 {
        return "--".to_string();
    }
    let s = seconds.round() as i64;
    if s < 60 {
        format!("{s}s")
    } else if s < 3600 {
        format!("{}m{:02}s", s / 60, s % 60)
    } else {
        format!("{}h{:02}m", s / 3600, (s % 3600) / 60)
    }
}

/// Human size. Switches unit at 1024 (KB at /1024, MB/GB at /1024 but printed
/// with the same decimals 1.0.2 used).
pub fn format_size(num_bytes: u64) -> String {
    if num_bytes == 0 {
        return "0 MB".to_string();
    }
    if num_bytes < 1024 * 1024 {
        format!("{:.0} KB", num_bytes as f64 / 1024.0)
    } else if num_bytes < 1024u64.pow(3) {
        format!("{:.1} MB", num_bytes as f64 / 1024.0 / 1024.0)
    } else {
        format!("{:.2} GB", num_bytes as f64 / 1024.0 / 1024.0 / 1024.0)
    }
}