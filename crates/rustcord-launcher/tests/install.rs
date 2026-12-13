use std::fs;
use std::path::Path;

use rustcord_launcher::install::find_in;
use tempfile::tempdir;

fn build(root: &Path, name: &str, with_exe: bool) {
    let dir = root.join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("discord-packaging.json"),
        r#"{"channel":"stable","runtime_executable":"Discord.exe"}"#,
    )
    .unwrap();
    if with_exe {
        fs::write(dir.join("Discord.exe"), b"stub").unwrap();
    }
}

#[test]
fn picks_the_newest_complete_build() {
    let root = tempdir().unwrap();
    build(root.path(), "phoenix-2.0.100825", true);
    build(root.path(), "phoenix-2.0.101321", true);
    build(root.path(), "phoenix-2.0.999999", false);

    let install = find_in(root.path()).unwrap();
    assert_eq!(install.version.to_string(), "2.0.101321");
    assert_eq!(install.channel.as_deref(), Some("stable"));
    assert_eq!(install.exe.file_name().unwrap(), "Discord.exe");
}

#[test]
fn ignores_directories_that_are_not_phoenix_builds() {
    let root = tempdir().unwrap();
    build(root.path(), "app-1.0.9273", true);
    fs::create_dir_all(root.path().join("phoenix")).unwrap();

    assert!(find_in(root.path()).is_err());
}

#[test]
fn ignores_a_build_without_packaging() {
    let root = tempdir().unwrap();
    let dir = root.path().join("phoenix-2.0.101321");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Discord.exe"), b"stub").unwrap();

    assert!(find_in(root.path()).is_err());
}
