//! Windows command-line construction for `CreateProcessW`.

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStrExt;

/// Quotes `exe` and every argument, joins them with spaces, and appends the
/// terminating NUL that `CreateProcessW` expects in a mutable buffer.
pub fn command_line(exe: &OsStr, args: &[OsString]) -> Vec<u16> {
    let mut line = quote_body(exe);
    for arg in args {
        line.push(b' ' as u16);
        line.extend(quote_body(arg));
    }
    line.push(0);
    line
}

/// Applies the `CommandLineToArgvW` quoting rules to one argument.
pub fn quote_body(arg: &OsStr) -> Vec<u16> {
    let units: Vec<u16> = arg.encode_wide().collect();
    let needs_quotes = units.is_empty()
        || units
            .iter()
            .any(|&unit| unit == b' ' as u16 || unit == b'\t' as u16 || unit == b'"' as u16);

    if !needs_quotes {
        return units;
    }

    let mut quoted = vec![b'"' as u16];
    let mut backslashes = 0usize;
    for &unit in &units {
        if unit == b'\\' as u16 {
            backslashes += 1;
        } else if unit == b'"' as u16 {
            quoted.extend(std::iter::repeat_n(b'\\' as u16, backslashes * 2 + 1));
            quoted.push(unit);
            backslashes = 0;
        } else {
            quoted.extend(std::iter::repeat_n(b'\\' as u16, backslashes));
            quoted.push(unit);
            backslashes = 0;
        }
    }
    quoted.extend(std::iter::repeat_n(b'\\' as u16, backslashes * 2));
    quoted.push(b'"' as u16);
    quoted
}
