//! The launcher swap, on a throwaway folder.

use std::fs;

use rustcord_launcher::SHIM_MARKER;
use rustcord_launcher::shim::{Changed, is_shim, put_shim, remove_shim};
use rustcord_launcher::watch::Watcher;
use rustcord_shared::paths::ORIGINAL_LAUNCHER;

#[test]
fn swaps_keeps_the_original_and_restores_it() {
    let dir = tempfile::tempdir().unwrap();
    let discord = dir.path();
    let launcher = discord.join("Discord.exe");
    let original = discord.join(ORIGINAL_LAUNCHER);
    let shim = discord.join("shim-source.exe");
    fs::write(&launcher, "discord v1").unwrap();
    fs::write(&shim, format!("x{SHIM_MARKER}x")).unwrap();

    put_shim(discord, &shim).unwrap();
    assert!(is_shim(&launcher).unwrap());
    assert_eq!(fs::read_to_string(&original).unwrap(), "discord v1");

    // Installing again must not back up the shim over the original.
    put_shim(discord, &shim).unwrap();
    assert_eq!(fs::read_to_string(&original).unwrap(), "discord v1");

    // Discord writes a newer launcher: that becomes the backup.
    fs::write(&launcher, "discord v2").unwrap();
    put_shim(discord, &shim).unwrap();
    assert_eq!(fs::read_to_string(&original).unwrap(), "discord v2");

    assert_eq!(remove_shim(discord).unwrap(), Changed::Removed);
    assert_eq!(fs::read_to_string(&launcher).unwrap(), "discord v2");
    assert!(!original.exists());
}

#[test]
fn a_shim_without_its_original_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = dir.path().join("Discord.exe");
    fs::write(&launcher, SHIM_MARKER).unwrap();
    assert!(put_shim(dir.path(), &launcher).is_err());
    assert!(remove_shim(dir.path()).is_err());
    assert!(launcher.exists());
}

#[test]
fn the_watcher_restores_a_reverted_launcher_once_it_settles() {
    let dir = tempfile::tempdir().unwrap();
    let discord = dir.path();
    let launcher = discord.join("Discord.exe");
    let shim = discord.join("shim-source.exe");
    fs::write(&launcher, "discord").unwrap();
    fs::write(&shim, format!("x{SHIM_MARKER}x")).unwrap();
    let mut watcher = Watcher::default();

    // First sight of a file: it may still be being written.
    assert_eq!(watcher.look(discord, &shim).unwrap(), Changed::Nothing);
    assert_eq!(watcher.look(discord, &shim).unwrap(), Changed::Installed);
    assert!(is_shim(&launcher).unwrap());

    for _ in 0..3 {
        assert_eq!(watcher.look(discord, &shim).unwrap(), Changed::Nothing);
    }

    fs::write(&launcher, "discord, newer").unwrap();
    assert_eq!(watcher.look(discord, &shim).unwrap(), Changed::Nothing);
    assert_eq!(watcher.look(discord, &shim).unwrap(), Changed::Installed);
    let original = discord.join(ORIGINAL_LAUNCHER);
    assert_eq!(fs::read_to_string(original).unwrap(), "discord, newer");
}
