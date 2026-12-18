//! Block decoding of GP 0.8.1, as in jam-types-py.
//!
//! The decoder checks only the structure and finds where each part ends. The tool sends the
//! bytes of the trace as they are, so it does not need the values.

use crate::codec::{Reader, Result};

/// The GP version of the block format. Change it in the `gp_version` macro of `lib.rs`.
pub const GP_VERSION: &str = crate::gp_version!();

const HASH: usize = 32;
const ED25519_PUBLIC: usize = 32;
const ED25519_SIGNATURE: usize = 64;
const BANDERSNATCH_PUBLIC: usize = 32;
const BANDERSNATCH_VRF_SIGNATURE: usize = 96;
const BANDERSNATCH_RING_VRF_SIGNATURE: usize = 784;
/// The number of items in the authorizer queue of a core (Q).
const AUTH_QUEUE_SIZE: usize = 80;

/// The chain spec. It sets the length of some sequences of the block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum JamSpec {
    Tiny,
    Fuzz,
    Full,
}

impl JamSpec {
    pub fn name(self) -> &'static str {
        match self {
            JamSpec::Tiny => "tiny",
            JamSpec::Fuzz => "fuzz",
            JamSpec::Full => "full",
        }
    }

    /// The discriminant of the spec in the report.
    pub fn index(self) -> u8 {
        match self {
            JamSpec::Tiny => 0,
            JamSpec::Fuzz => 1,
            JamSpec::Full => 2,
        }
    }

    pub fn epoch_length(self) -> usize {
        match self {
            JamSpec::Tiny => 12,
            JamSpec::Fuzz => 30,
            JamSpec::Full => 600,
        }
    }

    /// The number of cores (C).
    pub fn core_count(self) -> usize {
        match self {
            JamSpec::Tiny => 2,
            JamSpec::Fuzz => 17,
            JamSpec::Full => 341,
        }
    }

    pub fn avail_bitfield_bytes(self) -> usize {
        self.core_count().div_ceil(8)
    }

    /// The size of the authorizer queue in the state: one queue of hashes for each core. The
    /// queue has a fixed size, so the state shows the spec.
    pub fn authorizer_queue_bytes(self) -> usize {
        self.core_count() * AUTH_QUEUE_SIZE * HASH
    }
}

/// The parts of an encoded block.
pub struct Block<'a> {
    /// The whole block.
    pub bytes: &'a [u8],
    /// The header, the first part of the block.
    pub header: &'a [u8],
}

/// Reads a block.
pub fn read_block<'a>(r: &mut Reader<'a>, spec: JamSpec) -> Result<Block<'a>> {
    let start = r.pos();
    let header = read_header(r, spec)?;
    skip_extrinsic(r, spec)?;
    Ok(Block {
        bytes: r.since(start),
        header,
    })
}

/// Reads a header.
pub fn read_header<'a>(r: &mut Reader<'a>, spec: JamSpec) -> Result<&'a [u8]> {
    let start = r.pos();
    // parent, parent_state_root, extrinsic_hash, slot
    r.skip(3 * HASH + 4)?;
    // epoch_mark: entropy, tickets_entropy, validators (bandersnatch, ed25519)
    if r.option()? {
        r.skip(2 * HASH)?;
        skip_list(r, BANDERSNATCH_PUBLIC + ED25519_PUBLIC)?;
    }
    // tickets_mark: one ticket (id, attempt) for each slot of the epoch
    if r.option()? {
        r.skip(spec.epoch_length() * (HASH + 1))?;
    }
    // author_index, entropy_source
    r.skip(2 + BANDERSNATCH_VRF_SIGNATURE)?;
    // offenders_mark
    skip_list(r, ED25519_PUBLIC)?;
    // seal
    r.skip(BANDERSNATCH_VRF_SIGNATURE)?;
    Ok(r.since(start))
}

fn skip_extrinsic(r: &mut Reader, spec: JamSpec) -> Result<()> {
    // tickets: attempt, signature
    skip_list(r, 1 + BANDERSNATCH_RING_VRF_SIGNATURE)?;
    // preimages: requester, blob
    skip_items(r, 4 + 1, |r| {
        r.skip(4)?;
        r.bytes().map(drop)
    })?;
    // guarantees: report, slot, signatures (validator_index, signature)
    skip_items(r, 1, |r| {
        skip_work_report(r)?;
        r.skip(4)?;
        skip_list(r, 2 + ED25519_SIGNATURE)
    })?;
    // assurances: bitfield, validator_index, signature
    skip_list(r, spec.avail_bitfield_bytes() + 2 + ED25519_SIGNATURE)?;
    // disputes verdicts: target, age, votes (vote, index, signature)
    skip_items(r, HASH + 4 + 1, |r| {
        r.skip(HASH + 4)?;
        skip_list(r, 1 + 2 + ED25519_SIGNATURE)
    })?;
    // disputes culprits: target, key, signature
    skip_list(r, HASH + ED25519_PUBLIC + ED25519_SIGNATURE)?;
    // disputes faults: target, vote, key, signature
    skip_list(r, HASH + 1 + ED25519_PUBLIC + ED25519_SIGNATURE)
}

fn skip_work_report(r: &mut Reader) -> Result<()> {
    // package_spec: hash, length, erasure_root, erasure_shards, exports_root, exports_count
    r.skip(HASH + 4 + HASH + 2 + HASH + 2)?;
    // context: anchor, anchor_slot, state_root, beefy_root, lookup_anchor, lookup_anchor_slot,
    // lookup_anchor_state_root, prerequisites
    r.skip(HASH + 4 + HASH + HASH + HASH + 4 + HASH)?;
    skip_list(r, HASH)?;
    // core_index
    r.natural()?;
    // authorizer_hash
    r.skip(HASH)?;
    // auth_gas_used, auth_output
    r.natural()?;
    r.bytes()?;
    // segment_root_lookup: work_package_hash, segment_tree_root
    skip_list(r, 2 * HASH)?;
    // results
    skip_items(r, 4 + 2 * HASH + 8 + 1 + 5, |r| {
        // service_id, code_hash, payload_hash, accumulate_gas
        r.skip(4 + 2 * HASH + 8)?;
        // result: ok with the output, or one of the errors without data
        match r.u8()? {
            0 => {
                r.bytes()?;
            }
            1..=6 => {}
            _ => return Err(r.error("invalid work result")),
        }
        // refine_load: gas_used, imports, extrinsic_count, extrinsic_size, exports
        for _ in 0..5 {
            r.natural()?;
        }
        Ok(())
    })
}

/// Skips a sequence with a length prefix and items of `item_len` bytes.
fn skip_list(r: &mut Reader, item_len: usize) -> Result<()> {
    let len = r.length(item_len)?;
    r.skip(len * item_len)
}

/// Skips a sequence with a length prefix. `item` reads one item.
fn skip_items(
    r: &mut Reader,
    min_item_len: usize,
    mut item: impl FnMut(&mut Reader) -> Result<()>,
) -> Result<()> {
    for _ in 0..r.length(min_item_len)? {
        item(r)?;
    }
    Ok(())
}
