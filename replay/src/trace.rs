//! Trace loading.
//!
//! A trace folder has the step files `NNNNNNNN.bin` and can have `genesis.bin`. A step file is a
//! `TraceStep` (pre_state, block, post_state) or, as in polkajam-fuzz, only a block. The loader
//! prepares the protocol messages before the replay starts, so the replay does no decoding.

use crate::{
    block::{read_block, read_header, JamSpec},
    codec::{DecodeError, Reader, Writer},
    protocol::{frame, tag},
    Error,
};
use blake2::{digest::consts::U32, Blake2b, Digest};
use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
};

pub type Hash = [u8; 32];

const NULL_ROOT: Hash = [0; 32];

/// The blake2b-256 hash, the hash of a header.
pub fn blake2b_256(data: &[u8]) -> Hash {
    Blake2b::<U32>::digest(data).into()
}

/// The expected outcome of a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expect {
    /// The import succeeds with this state root.
    Root(Hash),
    /// The import fails: the pre-state root and the post-state root are equal.
    Failure,
    /// The step has no states: the trace gives no expectation.
    Unknown,
}

/// One block of the trace.
pub struct Step {
    /// The file of the step.
    pub path: PathBuf,
    /// The `ImportBlock` message, with its length prefix.
    pub frame: Vec<u8>,
    pub header_hash: Hash,
    pub parent: Hash,
    pub expect: Expect,
}

/// The state that the replay starts from.
pub struct Init {
    /// The file of the state: `genesis.bin`, or the first step without a genesis.
    pub path: PathBuf,
    /// The `Initialize` message, with its length prefix.
    pub frame: Vec<u8>,
    /// The key-values of the state in `frame`, with their length prefix.
    keyvals: Range<usize>,
    pub header_hash: Hash,
    pub root: Hash,
}

impl Init {
    /// The key-values of the state, with their length prefix.
    pub fn keyvals(&self) -> &[u8] {
        &self.frame[self.keyvals.clone()]
    }
}

pub struct Trace {
    pub init: Init,
    pub steps: Vec<Step>,
    /// Problems that do not stop the replay.
    pub warnings: Vec<String>,
}

/// A state: the root and the key-values with their length prefix.
pub struct RawState<'a> {
    pub root: Hash,
    pub keyvals: &'a [u8],
}

fn read_state<'a>(r: &mut Reader<'a>) -> crate::codec::Result<RawState<'a>> {
    let root = r.array()?;
    let start = r.pos();
    for _ in 0..r.length(31 + 1)? {
        r.skip(31)?;
        r.bytes()?;
    }
    Ok(RawState {
        root,
        keyvals: r.since(start),
    })
}

/// Decodes key-values with their length prefix.
pub fn keyvals(data: &[u8]) -> crate::codec::Result<Vec<([u8; 31], &[u8])>> {
    let mut r = Reader::new(data);
    let mut out = Vec::new();
    for _ in 0..r.length(31 + 1)? {
        out.push((r.array()?, r.bytes()?));
    }
    if !r.is_empty() {
        return Err(r.error("trailing bytes"));
    }
    Ok(out)
}

/// A decoded step file.
struct StepData<'a> {
    pre_state: Option<RawState<'a>>,
    block: crate::block::Block<'a>,
    post_state: Option<RawState<'a>>,
}

fn decode_step(data: &[u8], spec: JamSpec) -> crate::codec::Result<StepData<'_>> {
    let full = (|| {
        let mut r = Reader::new(data);
        let pre_state = read_state(&mut r)?;
        let block = read_block(&mut r, spec)?;
        let post_state = read_state(&mut r)?;
        if !r.is_empty() {
            return Err(r.error("trailing bytes"));
        }
        Ok(StepData {
            pre_state: Some(pre_state),
            block,
            post_state: Some(post_state),
        })
    })();
    full.or_else(|err| {
        // The block-only format of polkajam-fuzz. Report the error of the full format.
        let mut r = Reader::new(data);
        let block = read_block(&mut r, spec).map_err(|_| err.clone())?;
        if !r.is_empty() {
            return Err(err);
        }
        Ok(StepData {
            pre_state: None,
            block,
            post_state: None,
        })
    })
}

/// Reads the post-state key-values of a step file, with their length prefix.
pub fn post_state_keyvals(path: &Path, spec: JamSpec) -> Result<Vec<u8>, Error> {
    let data = read_file(path)?;
    let step = decode_step(&data, spec).map_err(|e| format!("{}: {e}", path.display()))?;
    let state = step
        .post_state
        .ok_or_else(|| format!("{}: no post-state", path.display()))?;
    Ok(state.keyvals.to_vec())
}

fn read_file(path: &Path) -> Result<Vec<u8>, Error> {
    std::fs::read(path).map_err(|e| format!("Unable to read {}: {e}", path.display()).into())
}

/// Whether `name` names a step file: 8 digits, then `.bin`. The same rule as polkajam-fuzz.
fn is_step_file(name: &str) -> bool {
    name.ends_with(".bin")
        && name.len() >= 12
        && name.as_bytes()[..8].iter().all(u8::is_ascii_digit)
}

/// A load error of a file that does not decode.
fn decode_error(path: &Path, e: DecodeError) -> Error {
    format!(
        "{}: {e}. The cause can be a trace of another spec or GP version",
        path.display()
    )
    .into()
}

/// The state key of the authorizer queue.
const AUTH_QUEUE_KEY: [u8; 31] = {
    let mut key = [0; 31];
    key[0] = 2;
    key
};

/// Checks the spec with the size of the authorizer queue in the initial state. Only the tickets
/// mark and the assurances of a block show the spec, and many traces have neither.
fn check_spec(init: &Init, spec: JamSpec) -> Result<(), Error> {
    let state = keyvals(init.keyvals()).map_err(|e| decode_error(&init.path, e))?;
    if let Some((_, value)) = state.iter().find(|(key, _)| *key == AUTH_QUEUE_KEY) {
        let expected = spec.authorizer_queue_bytes();
        if value.len() != expected {
            return Err(format!(
                "{}: the authorizer queue has {} bytes, but spec {} has {expected}. The trace is \
                 not a {} trace",
                init.path.display(),
                value.len(),
                spec.name(),
                spec.name()
            )
            .into());
        }
    }
    Ok(())
}

fn initialize_frame(header: &[u8], keyvals: &[u8]) -> (Vec<u8>, Range<usize>) {
    // The ancestry is empty, as polkajam-fuzz sends it.
    let mut ancestry = Writer::new();
    ancestry.natural(0);
    let frame = frame(tag::INITIALIZE, &[header, keyvals, &ancestry.into_inner()]);
    // Length prefix (4 bytes), tag (1 byte), header, key-values.
    let start = 4 + 1 + header.len();
    (frame, start..start + keyvals.len())
}

/// Loads a trace folder.
pub fn load(dir: &Path, spec: JamSpec) -> Result<Trace, Error> {
    let mut names = Vec::new();
    let entries =
        std::fs::read_dir(dir).map_err(|e| format!("Unable to read {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("Unable to read {}: {e}", dir.display()))?;
        if let Some(name) = entry.file_name().to_str() {
            if is_step_file(name) {
                names.push(name.to_owned());
            }
        }
    }
    names.sort();

    let mut warnings = Vec::new();
    let mut steps = Vec::with_capacity(names.len());
    let mut init = None;

    let genesis_path = dir.join("genesis.bin");
    if genesis_path.exists() {
        let data = read_file(&genesis_path)?;
        let decode = || {
            let mut r = Reader::new(&data);
            let header = read_header(&mut r, spec)?;
            let state = read_state(&mut r)?;
            if !r.is_empty() {
                return Err(r.error("trailing bytes"));
            }
            Ok((header, state))
        };
        let (header, state) = decode().map_err(|e| decode_error(&genesis_path, e))?;
        let (frame, keyvals) = initialize_frame(header, state.keyvals);
        init = Some(Init {
            path: genesis_path,
            frame,
            keyvals,
            header_hash: blake2b_256(header),
            root: state.root,
        });
    }

    for name in names {
        let path = dir.join(&name);
        let data = read_file(&path)?;
        let step = decode_step(&data, spec).map_err(|e| decode_error(&path, e))?;
        let header_hash = blake2b_256(step.block.header);
        if init.is_none() {
            // No genesis: start from the post-state of the first step, as polkajam-fuzz does.
            let state = step.post_state.ok_or_else(|| {
                format!(
                    "{}: no genesis.bin, and the first step has no state",
                    path.display()
                )
            })?;
            let (frame, keyvals) = initialize_frame(step.block.header, state.keyvals);
            init = Some(Init {
                path,
                frame,
                keyvals,
                header_hash,
                root: state.root,
            });
            continue;
        }
        let expect = match (&step.pre_state, &step.post_state) {
            (Some(pre), Some(post)) if pre.root == NULL_ROOT && post.root == NULL_ROOT => {
                Expect::Unknown
            }
            (Some(pre), Some(post)) if pre.root != post.root => Expect::Root(post.root),
            (Some(_), Some(_)) => Expect::Failure,
            _ => Expect::Unknown,
        };
        let parent = step.block.header[..32]
            .try_into()
            .expect("a header has a parent hash");
        steps.push(Step {
            path,
            frame: frame(tag::IMPORT_BLOCK, &[step.block.bytes]),
            header_hash,
            parent,
            expect,
        });
    }

    let init = init.ok_or_else(|| format!("{}: no genesis.bin and no step file", dir.display()))?;
    check_spec(&init, spec)?;

    let unchecked = steps.iter().filter(|s| s.expect == Expect::Unknown).count();
    if unchecked > 0 {
        warnings.push(format!(
            "steps without state roots: {unchecked}. For these steps, jam-replay accepts each \
             answer of the target, but polkajam-fuzz compares it with its own import"
        ));
    }

    // A block must build on the initial block or on an earlier block of the trace. When it does
    // not, the spec is probably wrong.
    let mut known: HashSet<Hash> = HashSet::from([init.header_hash]);
    for step in &steps {
        if !known.contains(&step.parent) {
            warnings.push(format!(
                "{}: the parent is not a block of the trace",
                step.path.display()
            ));
        }
        known.insert(step.header_hash);
    }

    Ok(Trace {
        init,
        steps,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_file_names() {
        assert!(is_step_file("00000001.bin"));
        assert!(is_step_file("123456789.bin"));
        assert!(!is_step_file("genesis.bin"));
        assert!(!is_step_file("report.bin"));
        assert!(!is_step_file("00000001.json"));
        assert!(!is_step_file("0000001.bin"));
    }
}
