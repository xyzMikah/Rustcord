use rustcord_shared::time::rfc3339_from_unix;

#[test]
fn formats_the_epoch() {
    assert_eq!(rfc3339_from_unix(0), "1970-01-01T00:00:00Z");
}

#[test]
fn formats_a_leap_day() {
    assert_eq!(rfc3339_from_unix(1_709_164_800), "2024-02-29T00:00:00Z");
}

#[test]
fn formats_the_research_date() {
    assert_eq!(rfc3339_from_unix(1_797_033_600), "2026-12-12T00:00:00Z");
}
