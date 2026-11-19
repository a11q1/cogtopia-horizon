#!/usr/bin/env python3
"""Read only the seed and generation identity from an existing Java level.dat."""
import gzip
import io
import json
from pathlib import Path
import struct
import sys


class Reader:
    def __init__(self, raw):
        self.stream = io.BytesIO(raw)

    def read(self, n):
        if n < 0 or n > 32 * 1024 * 1024:
            raise ValueError("Refused NBT size")
        raw = self.stream.read(n)
        if len(raw) != n:
            raise ValueError("Truncated NBT")
        return raw

    def number(self, fmt):
        return struct.unpack(">" + fmt, self.read(struct.calcsize(">" + fmt)))[0]

    def string(self):
        return self.read(self.number("H")).decode("utf-8", errors="replace")

    def payload(self, tag, depth=0):
        if depth > 64:
            raise ValueError("NBT recursion limit")
        if tag in {1, 2, 3, 4, 5, 6}:
            return self.number({1: "b", 2: "h", 3: "i", 4: "q", 5: "f", 6: "d"}[tag])
        if tag == 8:
            return self.string()
        if tag in {7, 11, 12}:
            n = self.number("i")
            self.read(n * {7: 1, 11: 4, 12: 8}[tag])
            return None
        if tag == 9:
            kind, n = self.number("B"), self.number("i")
            if not 0 <= n <= 1000000:
                raise ValueError("NBT list size")
            return [self.payload(kind, depth + 1) for _ in range(n)]
        if tag == 10:
            fields = {}
            while True:
                kind = self.number("B")
                if kind == 0:
                    return fields
                name = self.string()
                fields[name] = self.payload(kind, depth + 1)
        raise ValueError(f"Unsupported NBT tag {tag}")


def main(path):
    with gzip.open(path, "rb") as stream:
        raw = stream.read(32 * 1024 * 1024 + 1)
    if len(raw) > 32 * 1024 * 1024:
        raise ValueError("level.dat exceeds inspection limit")
    reader = Reader(raw)
    tag = reader.number("B")
    reader.string()
    root = reader.payload(tag)
    data = root.get("Data", root)
    generation = data.get("WorldGenSettings", {})
    seed = generation.get("seed", data.get("RandomSeed"))
    if not isinstance(seed, int):
        raise ValueError("No integer world seed found")
    generators = {}
    for name, dimension in generation.get("dimensions", {}).items():
        generator = dimension.get("generator", {})
        settings = generator.get("settings")
        biome_source = generator.get("biome_source", {})
        generators[name] = {"type": generator.get("type"),
                            "settings": settings if isinstance(settings, str) else "inline",
                            "biome_source_type": biome_source.get("type"),
                            "biome_source_preset": biome_source.get("preset")}
    return {"source": str(path), "name": data.get("LevelName"), "data_version": data.get("DataVersion"),
            "seed": str(seed), "generate_features": generation.get("generate_features"),
            "bonus_chest": generation.get("bonus_chest"), "generators": generators}


if __name__ == "__main__":
    print(json.dumps(main(Path(sys.argv[1])), indent=2))
