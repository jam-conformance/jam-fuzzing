"""Write tiny_block_lists.bin: the tiny codec block with items in the work report lists.

The codec block of jam-test-vectors has an empty `prerequisites` list and an empty
`segment_root_lookup` list. This script adds two prerequisites and one segment root lookup, and
encodes the block with jam-types-py.

Usage: python gen_block_lists.py <jam-test-vectors>/codec/tiny <output file>
"""

import copy
import inspect
import pathlib
import sys

import jam_types
from jam_types import ScaleBytes, spec
from jam_types.block import Block
from scalecodec.types import Enum

spec.set_spec("tiny")

# jam-types-py gives some Enum mappings as {index: (name, type)}. The scalecodec encoder needs a
# list of (name, type) in index order. The decoder accepts the two forms.
for module in (jam_types.types, jam_types.work, jam_types.block):
    for _, cls in inspect.getmembers(module, inspect.isclass):
        mapping = getattr(cls, "type_mapping", None)
        if issubclass(cls, Enum) and isinstance(mapping, dict):
            assert sorted(mapping) == list(range(len(mapping))), cls
            cls.type_mapping = [mapping[i] for i in range(len(mapping))]

src = pathlib.Path(sys.argv[1])
raw = (src / "block.bin").read_bytes()
block = Block(data=ScaleBytes(raw))
value = block.decode()
assert block.data.offset == len(raw), "jam-types-py does not decode all of block.bin"
# The encoder must give back the bytes of the vector.
assert bytes(Block().encode(value).data) == raw, "jam-types-py does not encode block.bin again"

value = copy.deepcopy(value)
report = value["extrinsic"]["guarantees"][0]["report"]
report["context"]["prerequisites"] = ["0x" + "11" * 32, "0x" + "22" * 32]
report["segment_root_lookup"] = [
    {"work_package_hash": "0x" + "33" * 32, "segment_tree_root": "0x" + "44" * 32},
]
out = bytes(Block().encode(value).data)

back = Block(data=ScaleBytes(out))
report = back.decode()["extrinsic"]["guarantees"][0]["report"]
assert back.data.offset == len(out)
assert len(report["context"]["prerequisites"]) == 2
assert len(report["segment_root_lookup"]) == 1

pathlib.Path(sys.argv[2]).write_bytes(out)
print(f"{sys.argv[2]}: {len(out)} bytes")
