//! Text messages, read from the phone's own message store.

use crate::content::Row;
use serde::Serialize;

/// Which way a message travelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// Sent to this phone.
    Incoming,
    /// Sent from this phone.
    Outgoing,
    /// A stored type this build does not recognise (drafts, queued, failed).
    Other,
}

impl Direction {
    /// Map the provider's numeric type to a direction.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "1" => Self::Incoming,
            "2" => Self::Outgoing,
            _ => Self::Other,
        }
    }
}

/// One stored message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Message {
    /// Provider row id, unique within the phone.
    pub id: String,
    /// Phone number or short code the message came from or went to.
    pub address: String,
    /// Message text, exactly as stored, including line breaks.
    pub body: String,
    /// Milliseconds since the Unix epoch, as the phone recorded it.
    pub date_ms: i64,
    /// Direction of travel.
    pub direction: Direction,
}

impl Message {
    /// Build a message from one provider row, or `None` when it has no id.
    #[must_use]
    pub fn from_row(row: &Row) -> Option<Self> {
        let id = row.get("_id")?.trim().to_owned();
        if id.is_empty() {
            return None;
        }
        Some(Self {
            id,
            address: row.get("address").unwrap_or_default().trim().to_owned(),
            body: row.get("body").unwrap_or_default().to_owned(),
            date_ms: row
                .get("date")
                .and_then(|d| d.trim().parse().ok())
                .unwrap_or(0),
            direction: Direction::parse(row.get("type").unwrap_or_default()),
        })
    }
}

/// Convert every usable row, preserving the phone's order.
#[must_use]
pub fn from_rows(rows: &[Row]) -> Vec<Message> {
    rows.iter().filter_map(Message::from_row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::parse_rows;

    #[test]
    fn reads_a_message() {
        let rows = parse_rows(
            "Row: 0 _id=42, address=+15550100, date=1797202379246, type=1, body=hello\n",
        );
        let messages = from_rows(&rows);
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].address, "+15550100");
        assert_eq!(messages[0].direction, Direction::Incoming);
        assert_eq!(messages[0].date_ms, 1_797_202_379_246);
    }

    #[test]
    fn keeps_line_breaks_in_the_body() {
        let rows = parse_rows("Row: 0 _id=1, type=2, body=line one\nline two\n");
        let messages = from_rows(&rows);
        assert_eq!(messages[0].body, "line one\nline two");
    }

    #[test]
    fn unknown_types_are_marked_not_dropped() {
        let rows = parse_rows("Row: 0 _id=1, type=5, address=x, body=draft\n");
        let messages = from_rows(&rows);
        assert_eq!(messages[0].direction, Direction::Other);
    }

    #[test]
    fn rows_without_an_id_are_dropped() {
        let rows = parse_rows("Row: 0 address=x, body=y\n");
        assert!(from_rows(&rows).is_empty());
    }
}
