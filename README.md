# Crate Graph

**Crate Graph** is a Rust CLI tool for analyzing dependency graphs of Rust crate fleets — scanning Cargo.toml manifests, building a dependency graph with `petgraph`, computing layered architecture, critical paths, impact analysis, and bisimulation of structurally equivalent subgraphs.

## Why It Matters

When a monorepo or fleet contains dozens to hundreds of crates, understanding the dependency topology becomes critical for maintenance: which crates are most depended-on (highest blast radius for breaking changes), what is the longest dependency chain (critical path for compilation time), and are there circular dependencies (which Cargo cannot resolve)? Crate Graph answers these questions by building the full dependency graph and applying graph algorithms. It identifies the layer structure (a topological sort into levels), finds the critical path (longest path in the DAG), and detects bisimilar subgraphs — pairs of crates with structurally identical dependency neighborhoods, indicating potential for consolidation.

## How It Works

**Graph construction:**
1. Scan directory for `Cargo.toml` files
2. Parse each with `toml` crate to extract crate name and dependencies
3. Build a `petgraph` directed graph where nodes are crates and edges run from a dependency to its dependent (normal, dev, build and target dependencies)
4. Find cycles as strongly connected components (O(V + E))

**Layer computation (topological layering):**
```text
layer(v) = 0  if v has no in-fleet dependencies
         = 1 + max(layer(u) for all u that v depends on)
```
Crates at layer 0 are leaf crates (depended-on by others but depend on nothing in-fleet). Higher layers are higher-level crates. Crates in a dependency cycle share one layer, so every crate appears in the report.

**Critical path:**
The longest path in the DAG, computed via dynamic programming on the topologically sorted graph:

```text
dist(v) = max(dist(u) + 1) for all edges (u, v)
```

This represents the longest compilation chain — if crate A depends on B depends on C, the path length is 2 (two sequential compilation steps). A dependency cycle counts as one step.

**Impact analysis:**
For each crate, count how many other crates transitively depend on it (downstream impact):

```text
downstream(v) = |{u : v ∈ ancestors(u)}|
```

Computed via reverse BFS from each node. O(V × (V + E)) for all nodes.

**Bisimulation:**
Two crates are bisimilar if their dependencies can be paired off into bisimilar pairs, so their dependency trees have the same shape. Dependents are not considered. Found by partition refinement.

## Quick Start

```bash
# Analyze a fleet directory
cargo run -- /path/to/fleet

# Show impact for a specific crate
cargo run -- --impact fleet-auth

# Show critical path
cargo run -- --critical-path

# Find bisimilar pairs
cargo run -- --bisimilar
```

## API

| Module | Description |
|--------|-------------|
| `DependencyGraph` | Graph construction with cycle detection |
| `LayerCalculator` | Topological layering |
| `CriticalPath` | Longest dependency chain |
| `ImpactAnalyzer` | Downstream impact per crate |
| `BisimulationChecker` | Structural equivalence detection |

## Architecture Notes

Crate Graph provides the **fleet topology analysis** for the SuperInstance ecosystem. Within γ + η = C, it maps the dependency relationships between γ-layer (computation) and η-layer (intelligence) crates, identifying which crates are critical for conservation-law maintenance and which can be refactored without cascading impact.

See [ARCHITECTURE.md](https://github.com/SuperInstance/SuperInstance/blob/main/ARCHITECTURE.md).

## References

1. Sangiorgi, D. (2009). "On the Origins of Bisimulation and Coinduction." *ACM Transactions on Programming Languages and Systems*, 31(4).

## Installation

```toml
[dependencies]
crate-graph = "0.2"
```

## Limitations

This is a 0.x research-grade crate: the API may change between minor versions, and it has not been independently audited. Where results are numerical, they are computed in floating point with tolerances, so validate against your own references before relying on them in production.

## Links

- API docs: https://docs.rs/crate-graph
- crates.io: https://crates.io/crates/crate-graph

## License

MIT
