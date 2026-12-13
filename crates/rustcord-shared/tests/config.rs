use rustcord_shared::config::{self, Flags};

#[test]
fn round_trips_and_ignores_damaged_lines() {
    let path = std::env::temp_dir().join(format!("rustcord-config-{}.txt", std::process::id()));
    let flags = Flags::from([("a".to_owned(), true), ("b.c".to_owned(), false)]);
    config::write(&path, &flags).unwrap();
    assert_eq!(config::read(&path), flags);

    std::fs::write(&path, "junk\nx=maybe\ny=true\n").unwrap();
    assert_eq!(config::read(&path), Flags::from([("y".to_owned(), true)]));
    std::fs::remove_file(&path).unwrap();
    assert!(config::read(&path).is_empty());
}
