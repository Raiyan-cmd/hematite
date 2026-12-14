//! Reading structured data out of Android's content providers.
//!
//! Android exposes contacts, messages, call logs and media through providers
//! that the shell can query with `content query`. The output is a simple text
//! table, one line per row, and values may themselves contain commas, so it is
//! parsed by finding the next `key=` boundary rather than splitting on commas.

use std::collections::BTreeMap;

/// One row returned by a provider query.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Row {
    /// Column name to value, in the order the provider declared them.
    pub values: BTreeMap<String, String>,
}

impl Row {
    /// Read a column, if the provider returned it.
    #[must_use]
    pub fn get(&self, column: &str) -> Option<&str> {
        self.values.get(column).map(String::as_str)
    }
}

/// Parse the complete output of a `content query`.
///
/// Records are separated by `Row: ` markers rather than newlines, because a
/// message body can itself contain line breaks. Lines that are not rows
/// (`No result found.`, blank lines) are ignored, so a provider that returned
/// nothing yields an empty list rather than an error.
#[must_use]
pub fn parse_rows(output: &str) -> Vec<Row> {
    let mut records: Vec<String> = Vec::new();
    let mut current = String::new();

    for line in output.lines() {
        if line.trim() == "No result found." {
            continue;
        }
        if line.starts_with("Row: ") {
            if !current.is_empty() {
                records.push(std::mem::take(&mut current));
            }
            current.push_str(line);
        } else if !current.is_empty() {
            current.push('\n');
            current.push_str(line);
        }
    }
    if !current.is_empty() {
        records.push(current);
    }

    records
        .iter()
        .filter_map(|record| parse_row(record))
        .collect()
}

fn parse_row(line: &str) -> Option<Row> {
    let body = line.trim().strip_prefix("Row: ")?;
    let (_, values) = body.split_once(' ')?;
    let fields = split_fields(values);
    if fields.is_empty() {
        return None;
    }
    Some(Row {
        values: fields.into_iter().collect(),
    })
}

/// Split `key=value, key=value` where values may contain commas.
fn split_fields(body: &str) -> Vec<(String, String)> {
    let starts = field_starts(body);
    let mut fields = Vec::with_capacity(starts.len());

    for (index, &start) in starts.iter().enumerate() {
        let rest = &body[start..];
        let Some(equals) = rest.find('=') else {
            continue;
        };
        let key = rest[..equals].trim().to_owned();
        if key.is_empty() {
            continue;
        }
        let value_start = start + equals + 1;
        let value_end = match starts.get(index + 1) {
            Some(&next) => next.saturating_sub(2).max(value_start),
            None => body.len(),
        };
        let value = body[value_start..value_end].trim_end().to_owned();
        fields.push((key, value));
    }

    fields
}

/// Byte offsets where a field name begins: at the start, or after `, `.
fn field_starts(body: &str) -> Vec<usize> {
    let bytes = body.as_bytes();
    let is_name_char = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'-';

    (0..bytes.len())
        .filter(|&i| {
            let boundary = i == 0 || (i >= 2 && &bytes[i - 2..i] == b", ");
            if !boundary {
                return false;
            }
            let mut end = i;
            while end < bytes.len() && is_name_char(bytes[end]) {
                end += 1;
            }
            end > i && end < bytes.len() && bytes[end] == b'='
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_simple_row() {
        let rows = parse_rows("Row: 0 _id=1, display_name=John Doe, number=555-0100");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("_id"), Some("1"));
        assert_eq!(rows[0].get("display_name"), Some("John Doe"));
        assert_eq!(rows[0].get("number"), Some("555-0100"));
    }

    #[test]
    fn keeps_commas_inside_values() {
        let rows = parse_rows("Row: 0 display_name=Doe, John, _id=2, number=555");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("display_name"), Some("Doe, John"));
        assert_eq!(rows[0].get("_id"), Some("2"));
    }

    #[test]
    fn parses_multiple_rows_and_ignores_noise() {
        let output = "Row: 0 _id=1, address=111\nRow: 1 _id=2, address=222\nNo result found.\n";
        let rows = parse_rows(output);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].get("address"), Some("222"));
    }

    #[test]
    fn empty_output_is_empty_not_an_error() {
        assert!(parse_rows("").is_empty());
        assert!(parse_rows("No result found.").is_empty());
    }

    #[test]
    fn tolerates_empty_values() {
        let rows = parse_rows("Row: 0 _id=3, body=, address=555");
        assert_eq!(rows[0].get("body"), Some(""));
        assert_eq!(rows[0].get("address"), Some("555"));
    }

    #[test]
    fn keeps_values_that_span_lines() {
        let output = "Row: 0 _id=1, body=first line\nsecond line\nRow: 1 _id=2, body=plain\n";
        let rows = parse_rows(output);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].get("body"), Some("first line\nsecond line"));
        assert_eq!(rows[1].get("_id"), Some("2"));
    }

    #[test]
    fn handles_a_value_that_looks_like_a_field() {
        let rows = parse_rows("Row: 0 note=call me at 5=now, _id=4");
        assert_eq!(rows[0].get("note"), Some("call me at 5=now"));
        assert_eq!(rows[0].get("_id"), Some("4"));
    }
}
