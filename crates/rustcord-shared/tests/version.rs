use rustcord_shared::version::PhoenixVersion;

#[test]
fn parses_a_phoenix_build_directory() {
    let version = PhoenixVersion::parse_dir_name("phoenix-2.0.101321").unwrap();
    assert_eq!(version.parts(), [2, 0, 101_321]);
    assert_eq!(version.to_string(), "2.0.101321");
}

#[test]
fn rejects_other_directories() {
    assert!(PhoenixVersion::parse_dir_name("app-1.0.9273").is_none());
    assert!(PhoenixVersion::parse_dir_name("phoenix").is_none());
    assert!(PhoenixVersion::parse_dir_name("phoenix-2").is_none());
    assert!(PhoenixVersion::parse_dir_name("phoenix-2.0.1.4").is_none());
    assert!(PhoenixVersion::parse_dir_name("phoenix-2.x.1").is_none());
}

#[test]
fn orders_by_numeric_build_not_lexicographic_text() {
    let older = PhoenixVersion::parse_dir_name("phoenix-2.0.100825").unwrap();
    let newer = PhoenixVersion::parse_dir_name("phoenix-2.0.101321").unwrap();
    assert!(newer > older);
}
