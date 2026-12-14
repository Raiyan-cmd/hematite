//! Photos and videos, as the phone's media library describes them.

use crate::content::Row;
use serde::Serialize;

/// One media item the phone knows about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MediaItem {
    /// Absolute path on the phone.
    pub path: String,
    /// Size in bytes as recorded by the media library.
    pub size: u64,
    /// Last modified time, milliseconds since the Unix epoch.
    pub modified_ms: i64,
}

impl MediaItem {
    /// File name without the directory, for writing on the computer.
    #[must_use]
    pub fn file_name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// Build an item from one media library row, or `None` when it has no path.
    #[must_use]
    pub fn from_row(row: &Row) -> Option<Self> {
        let path = row.get("_data")?.trim().to_owned();
        if path.is_empty() {
            return None;
        }
        Some(Self {
            path,
            size: row
                .get("_size")
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(0),
            modified_ms: row
                .get("date_modified")
                .and_then(|d| d.trim().parse::<i64>().ok())
                .map_or(0, |seconds| seconds * 1000),
        })
    }
}

/// Convert every usable row, preserving the media library's order.
#[must_use]
pub fn from_rows(rows: &[Row]) -> Vec<MediaItem> {
    rows.iter().filter_map(MediaItem::from_row).collect()
}

/// Format a byte count for humans.
#[must_use]
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::parse_rows;

    #[test]
    fn reads_path_size_and_time() {
        let rows = parse_rows(
            "Row: 0 _data=/sdcard/DCIM/Camera/a.jpg, _size=2048, date_modified=1797202379\n",
        );
        let items = from_rows(&rows);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].path, "/sdcard/DCIM/Camera/a.jpg");
        assert_eq!(items[0].size, 2048);
        assert_eq!(items[0].modified_ms, 1_797_202_379_000);
    }

    #[test]
    fn file_name_is_the_last_segment() {
        let item = MediaItem {
            path: "/sdcard/DCIM/Camera/a.jpg".to_owned(),
            size: 0,
            modified_ms: 0,
        };
        assert_eq!(item.file_name(), "a.jpg");
    }

    #[test]
    fn rows_without_a_path_are_dropped() {
        let rows = parse_rows("Row: 0 _size=10\n");
        assert!(from_rows(&rows).is_empty());
    }

    #[test]
    fn sizes_read_naturally() {
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(2048), "2.0 KB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MB");
    }
}
