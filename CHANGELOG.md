# Changelog

## 0.2.0

- Crates in a dependency cycle, and everything above them, now appear in layers, longest chain and chain-through results.
- An empty or fully cyclic folder no longer panics.
- The given directory's own Cargo.toml is read; renamed, build and target dependencies are recognised.
- Bisimilarity is computed by partition refinement; the earlier pairing could miss pairs.
- Symbolic link loops end; unreadable manifests and duplicate names are reported.
- Every member of each cycle is reported; duplicate names are an error when building a graph.
- README corrected (layer definition, algorithms) and an unrelated passage removed.
