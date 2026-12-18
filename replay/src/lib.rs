//! jam-replay replays a JAM trace against a target of the fuzzer protocol. It measures the import
//! time of each block and writes a fuzzer report.

/// The GP version of the block format, as a string literal for `concat!`.
#[macro_export]
macro_rules! gp_version {
    () => {
        "0.8.1"
    };
}

/// Prints a line to stdout, as `println!`. A closed stdout does not stop the replay: the line is
/// lost, and the exit status still comes from the result.
#[macro_export]
macro_rules! outln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($arg)*);
    }};
}

/// Prints a line to stderr, as `eprintln!`, but a closed stderr does not stop the replay.
#[macro_export]
macro_rules! errln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

pub mod block;
pub mod codec;
pub mod protocol;
pub mod replay;
pub mod report;
pub mod stats;
pub mod trace;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
