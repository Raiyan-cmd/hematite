//! Contacts, read from the phone's own contact store.

use crate::content::Row;
use serde::Serialize;

/// One name and one number. A contact with three numbers appears as three
/// entries, because that is how the phone stores it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Contact {
    /// Display name, or a placeholder when the phone stored none.
    pub name: String,
    /// The number exactly as the phone stores it.
    pub number: String,
}

/// Placeholder name used when the provider returns an empty display name.
const UNNAMED: &str = "(no name)";

impl Contact {
    /// Build a contact from one provider row, or `None` when there is no number.
    #[must_use]
    pub fn from_row(row: &Row) -> Option<Self> {
        let number = row.get("data1").unwrap_or_default().trim().to_owned();
        if number.is_empty() {
            return None;
        }
        let name = row
            .get("display_name")
            .unwrap_or_default()
            .trim()
            .to_owned();
        Some(Self {
            name: if name.is_empty() {
                UNNAMED.to_owned()
            } else {
                name
            },
            number,
        })
    }
}

/// Convert every row that carries a number, preserving the phone's order.
#[must_use]
pub fn from_rows(rows: &[Row]) -> Vec<Contact> {
    rows.iter().filter_map(Contact::from_row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::content::parse_rows;

    #[test]
    fn reads_name_and_number() {
        let rows = parse_rows("Row: 0 display_name=Dadu, data1=(313) 277-9124\n");
        let contacts = from_rows(&rows);
        assert_eq!(contacts.len(), 1);
        assert_eq!(contacts[0].name, "Dadu");
        assert_eq!(contacts[0].number, "(313) 277-9124");
    }

    #[test]
    fn keeps_rows_without_a_name() {
        let rows = parse_rows("Row: 0 data1=*#1345#\n");
        let contacts = from_rows(&rows);
        assert_eq!(contacts[0].name, UNNAMED);
        assert_eq!(contacts[0].number, "*#1345#");
    }

    #[test]
    fn drops_rows_without_a_number() {
        let rows = parse_rows("Row: 0 display_name=Ghost, data1=\n");
        assert!(from_rows(&rows).is_empty());
    }

    #[test]
    fn preserves_provider_order() {
        let rows =
            parse_rows("Row: 0 display_name=Zaid, data1=1\nRow: 1 display_name=Abu, data1=2\n");
        let names: Vec<_> = from_rows(&rows).into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["Zaid", "Abu"]);
    }
}
