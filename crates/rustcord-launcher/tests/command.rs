#![cfg(windows)]

use std::ffi::{OsStr, OsString};

use rustcord_launcher::command::{command_line, quote_body};

fn text(units: Vec<u16>) -> String {
    let end = units
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

#[test]
fn leaves_simple_arguments_alone() {
    assert_eq!(
        text(command_line(OsStr::new(r"C:\Discord\Discord.exe"), &[])),
        r"C:\Discord\Discord.exe"
    );
}

#[test]
fn quotes_spaces() {
    assert_eq!(
        text(quote_body(OsStr::new(r"C:\Program Files\Discord.exe"))),
        r#""C:\Program Files\Discord.exe""#
    );
}

#[test]
fn quotes_empty_arguments() {
    assert_eq!(text(quote_body(OsStr::new(""))), r#""""#);
}

#[test]
fn escapes_embedded_quotes() {
    assert_eq!(text(quote_body(OsStr::new(r#"a"b"#))), r#""a\"b""#);
}

#[test]
fn doubles_trailing_backslashes_before_the_closing_quote() {
    assert_eq!(
        text(quote_body(OsStr::new(r"C:\Program Files\"))),
        r#""C:\Program Files\\""#
    );
}

#[test]
fn joins_the_executable_and_arguments() {
    let args = [OsString::from("--flag"), OsString::from("two words")];
    assert_eq!(
        text(command_line(OsStr::new(r"C:\Discord.exe"), &args)),
        r#"C:\Discord.exe --flag "two words""#
    );
}
