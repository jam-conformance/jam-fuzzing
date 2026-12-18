# Test Data

The block tests use these files. They give each list of a block at least one item.

| Path | Source |
|---|---|
| `codec/tiny/`, `codec/full/` | `block.bin`, `header_0.bin` and `header_1.bin` of `codec/` in [jam-test-vectors](https://github.com/jam-conformance/jam-test-vectors), tag `v0.8.1`, license CC0 1.0 |
| `tiny_block_lists.bin` | The tiny `block.bin` with two prerequisites and one segment root lookup. [gen_block_lists.py](gen_block_lists.py) writes it |

The codec block has an epoch mark, an offender and items in each extrinsic list, disputes
included. `header_1.bin` has a tickets mark. `block.bin` is `header_0.bin` followed by the
extrinsic. Thus the tests can check where the header stops.

Do not edit these files. For a new GP version, copy the files of the new tag. Then write
`tiny_block_lists.bin` again with jam-types-py at the same tag:

```sh
python gen_block_lists.py <jam-test-vectors>/codec/tiny tiny_block_lists.bin
```
