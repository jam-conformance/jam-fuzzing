//! jam-replay replays a JAM trace against a target of the fuzzer protocol. It measures the import
//! time of each block and writes the same report as polkajam-fuzz in trace mode.

/// The GP version of the block format, as a string literal for `concat!`.
#[macro_export]
macro_rules! gp_version {
    () => {
        "0.8.1"
    };
}

pub mod block;
pub mod codec;
pub mod protocol;
pub mod replay;
pub mod report;
pub mod stats;
pub mod trace;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
