//! Platform-independent local clip library filtering, sorting and formatting.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipEntry {
    pub name: String,
    pub bytes: u64,
    pub modified_secs: u64,
}

/// Accepts finalized `.mp4` files and excludes in-progress `.partial.mp4` or temp files.
pub fn is_published_mp4(file_name: &str) -> bool {
    let trimmed = file_name.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.ends_with(".mp4") && !lower.contains(".partial.")
}

/// Sorts clips newest-first, breaking ties deterministically by file name.
pub fn sort_newest_first(entries: &mut [ClipEntry]) {
    entries.sort_by(|a, b| {
        b.modified_secs
            .cmp(&a.modified_secs)
            .then_with(|| b.name.cmp(&a.name))
    });
}

/// Formats byte sizes concisely in binary units.
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

/// One-line label for the library list.
pub fn format_entry_row(entry: &ClipEntry) -> String {
    format!("{}  ·  {}", entry.name, format_bytes(entry.bytes))
}

/// Header summary line for the library window.
pub fn format_library_summary(count: usize, total_bytes: u64) -> String {
    match count {
        0 => "0 clips · carpeta vacía".to_owned(),
        1 => format!("1 clip · {}", format_bytes(total_bytes)),
        n => format!("{n} clips · {}", format_bytes(total_bytes)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_finalized_mp4_files() {
        assert!(is_published_mp4("clip-1080p60-30s-1.mp4"));
        assert!(is_published_mp4("HIGHLIGHT.MP4"));
        assert!(!is_published_mp4("clip-1080p60-30s-1.partial.mp4"));
        assert!(!is_published_mp4("clip-1080p60-30s-1.partial.pts.tmp"));
        assert!(!is_published_mp4("notes.txt"));
        assert!(!is_published_mp4("   "));
    }

    #[test]
    fn sorts_newest_first_with_name_tiebreaker() {
        let mut items = vec![
            ClipEntry {
                name: "a.mp4".to_owned(),
                bytes: 100,
                modified_secs: 10,
            },
            ClipEntry {
                name: "c.mp4".to_owned(),
                bytes: 200,
                modified_secs: 20,
            },
            ClipEntry {
                name: "b.mp4".to_owned(),
                bytes: 300,
                modified_secs: 20,
            },
        ];
        sort_newest_first(&mut items);
        let names: Vec<&str> = items.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["c.mp4", "b.mp4", "a.mp4"]);
    }

    #[test]
    fn formats_sizes_rows_and_summary() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KiB");
        assert_eq!(format_bytes(10 * 1024 * 1024), "10.0 MiB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.00 GiB");
        assert_eq!(format_library_summary(0, 0), "0 clips · carpeta vacía");
        assert_eq!(format_library_summary(1, 1024), "1 clip · 1 KiB");
        assert_eq!(
            format_library_summary(3, 30 * 1024 * 1024),
            "3 clips · 30.0 MiB"
        );
    }
}
