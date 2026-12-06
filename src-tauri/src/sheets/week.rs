use chrono::{NaiveDate, Weekday};

/// Parse "Order_30" → Monday of ISO week 30 in `for_year`.
pub fn parse_tab_week_start(tab: &str, for_year: i32) -> Option<NaiveDate> {
    NaiveDate::from_isoywd_opt(for_year, parse_tab_week(tab)?, Weekday::Mon)
}

/// The ISO week a tab name holds: "Order_30" → 30. A zero-padded
/// "Order_05" reads as week 5.
pub fn parse_tab_week(tab: &str) -> Option<u32> {
    let week: u32 = tab.strip_prefix("Order_")?.parse().ok()?;
    (1..=53).contains(&week).then_some(week)
}

/// The tab name for an ISO week, unpadded: 5 → "Order_5". The inverse of
/// `parse_tab_week`; a sheet whose tab is padded is still found by matching
/// on `parse_tab_week` rather than on this name.
pub fn tab_name_for_week(week: u32) -> String {
    format!("Order_{week}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Datelike;

    #[test]
    fn parses_known_week() {
        let d = parse_tab_week_start("Order_30", 2026).unwrap();
        assert_eq!(d.iso_week().week(), 30);
        assert_eq!(d.weekday(), Weekday::Mon);
    }
    #[test]
    fn reads_a_padded_or_unpadded_week_and_names_it_back_unpadded() {
        assert_eq!(parse_tab_week("Order_5"), Some(5));
        assert_eq!(parse_tab_week("Order_05"), Some(5));
        assert_eq!(tab_name_for_week(5), "Order_5");
        assert_eq!(parse_tab_week(&tab_name_for_week(47)), Some(47));
    }
    #[test]
    fn rejects_garbage() {
        assert!(parse_tab_week_start("Foo", 2026).is_none());
        assert!(parse_tab_week_start("Order_99", 2026).is_none());
    }
}
