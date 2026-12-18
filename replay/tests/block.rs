//! Block decoding of the jam-test-vectors codec blocks. Each list of a block has at least one
//! item in one of the test blocks. See tests/data/README.md.

use jam_replay::{
    block::{read_block, read_header, JamSpec},
    codec::Reader,
};

struct Vectors {
    spec: JamSpec,
    /// A block with an epoch mark, an offender and items in each extrinsic list.
    block: &'static [u8],
    /// The header of `block`.
    header_0: &'static [u8],
    /// A header with a tickets mark.
    header_1: &'static [u8],
}

const TINY: Vectors = Vectors {
    spec: JamSpec::Tiny,
    block: include_bytes!("data/codec/tiny/block.bin"),
    header_0: include_bytes!("data/codec/tiny/header_0.bin"),
    header_1: include_bytes!("data/codec/tiny/header_1.bin"),
};

const FULL: Vectors = Vectors {
    spec: JamSpec::Full,
    block: include_bytes!("data/codec/full/block.bin"),
    header_0: include_bytes!("data/codec/full/header_0.bin"),
    header_1: include_bytes!("data/codec/full/header_1.bin"),
};

/// The tiny codec block with items in the prerequisites and the segment root lookup.
const TINY_BLOCK_LISTS: &[u8] = include_bytes!("data/tiny_block_lists.bin");

/// Decodes a block that must fill all of `bytes`, and gives its header.
fn decode_block(bytes: &[u8], spec: JamSpec) -> Option<&[u8]> {
    let mut r = Reader::new(bytes);
    let block = read_block(&mut r, spec).ok()?;
    (r.is_empty() && block.bytes == bytes).then_some(block.header)
}

/// Decodes a header that must fill all of `bytes`.
fn decode_header(bytes: &[u8], spec: JamSpec) -> bool {
    let mut r = Reader::new(bytes);
    matches!(read_header(&mut r, spec), Ok(header) if r.is_empty() && header == bytes)
}

#[test]
fn block_with_items_in_each_list() {
    for v in [TINY, FULL] {
        let header = decode_block(v.block, v.spec).expect("the block decodes");
        assert_eq!(
            header, v.header_0,
            "{:?}: the header ends after the seal",
            v.spec
        );
    }
}

#[test]
fn header_with_epoch_mark() {
    for v in [TINY, FULL] {
        assert!(decode_header(v.header_0, v.spec), "{:?}", v.spec);
    }
}

#[test]
fn header_with_tickets_mark() {
    for v in [TINY, FULL] {
        assert!(decode_header(v.header_1, v.spec), "{:?}", v.spec);
    }
}

#[test]
fn work_report_with_prerequisites_and_segment_root_lookup() {
    // Two prerequisites (32 bytes each) and one lookup (64 bytes) more than the codec block.
    assert_eq!(TINY_BLOCK_LISTS.len(), TINY.block.len() + 2 * 32 + 64);
    let header = decode_block(TINY_BLOCK_LISTS, JamSpec::Tiny).expect("the block decodes");
    assert_eq!(header, TINY.header_0);
}

#[test]
fn wrong_spec() {
    // The tickets mark has one ticket for each slot of the epoch.
    assert!(!decode_header(TINY.header_1, JamSpec::Full));
    assert!(!decode_header(FULL.header_1, JamSpec::Tiny));
    // The bitfield of an assurance has one bit for each core.
    assert_eq!(decode_block(TINY.block, JamSpec::Full), None);
    assert_eq!(decode_block(FULL.block, JamSpec::Tiny), None);
}

#[test]
fn truncated_block() {
    for v in [TINY, FULL] {
        let mut r = Reader::new(&v.block[..v.block.len() - 1]);
        assert!(read_block(&mut r, v.spec).is_err(), "{:?}", v.spec);
    }
}
