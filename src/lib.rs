use std::collections::{BTreeSet, HashMap, HashSet};

#[cfg(test)]
mod tests;

use anyhow::{Context, Result};
use petgraph::algo::{kosaraju_scc, toposort};
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::Direction;

/// A Rust crate with its metadata parsed from Cargo.toml.
#[derive(Debug, Clone)]
pub struct CrateNode {
    pub name: String,
    pub version: String,
    pub dependencies: Vec<String>,
    pub features: Vec<String>,
    pub path: String,
}

impl CrateNode {
    /// Parse a Cargo.toml string into a CrateNode.
    pub fn from_toml_str(content: &str, path: &str) -> Result<Self> {
        let value: toml::Value = content.parse().context("failed to parse Cargo.toml")?;

        let package = value.get("package").context("missing [package]")?;
        let name = package
            .get("name")
            .and_then(|v| v.as_str())
            .context("missing package.name")?
            .to_string();
        let version = package
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or(if package.get("version").is_some() {
                "workspace"
            } else {
                "0.0.0"
            })
            .to_string();

        let features: Vec<String> = value
            .get("features")
            .and_then(|v| v.as_table())
            .map(|t| t.keys().cloned().collect())
            .unwrap_or_default();

        // Normal, dev and build dependencies, also under [target.*]; a renamed
        // dependency counts under its package name.
        let mut tables = vec![&value];
        if let Some(targets) = value.get("target").and_then(|v| v.as_table()) {
            tables.extend(targets.values());
        }
        let mut deps = BTreeSet::new();
        for table in tables {
            for kind in ["dependencies", "dev-dependencies", "build-dependencies"] {
                if let Some(dep_table) = table.get(kind).and_then(|v| v.as_table()) {
                    for (key, spec) in dep_table {
                        let real = spec.get("package").and_then(|v| v.as_str());
                        deps.insert(real.unwrap_or(key).to_string());
                    }
                }
            }
        }
        let deps: Vec<String> = deps.into_iter().collect();

        Ok(CrateNode {
            name,
            version,
            dependencies: deps,
            features,
            path: path.to_string(),
        })
    }
}

/// A directed acyclic graph of crate dependencies built from a fleet of Cargo.toml files.
#[derive(Debug)]
pub struct DependencyGraph {
    graph: DiGraph<CrateNode, ()>,
    name_index: HashMap<String, NodeIndex>,
}

impl DependencyGraph {
    /// Build a graph from a slice of CrateNodes.
    /// Returns an error if cycles are detected.
    pub fn build(crates: Vec<CrateNode>) -> Result<Self> {
        let mut graph = DiGraph::new();
        let mut name_index = HashMap::new();

        // Add all nodes first.
        for krate in &crates {
            let idx = graph.add_node(krate.clone());
            if name_index.insert(krate.name.clone(), idx).is_some() {
                anyhow::bail!("duplicate crate name: {}", krate.name);
            }
        }

        // Add edges: dependency -> dependent (dep points to crate that depends on it).
        // We model edges as: from dependency to dependent.
        for krate in &crates {
            let dep_idx = *name_index.get(&krate.name).context("missing node")?;
            for dep_name in &krate.dependencies {
                if let Some(&src_idx) = name_index.get(dep_name) {
                    // Edge: src (dependency) -> dep_idx (dependent crate)
                    // One edge per pair; a self dev-dependency is not a cycle.
                    if src_idx != dep_idx {
                        graph.update_edge(src_idx, dep_idx, ());
                    }
                }
                // Skip deps not in our fleet (external crates).
            }
        }

        // Check for cycles.
        let sorted = toposort(&graph, None);
        if let Err(cycle) = sorted {
            let node = &graph[cycle.node_id()];
            anyhow::bail!(
                "cycle detected involving crate: {} (at {})",
                node.name,
                node.path
            );
        }

        Ok(DependencyGraph {
            graph,
            name_index,
        })
    }

    /// Build allowing cycles (returns graph + cycle info instead of erroring).
    pub fn build_allow_cycles(crates: Vec<CrateNode>) -> Result<(Self, Vec<String>)> {
        let mut graph = DiGraph::new();
        let mut name_index = HashMap::new();

        for krate in &crates {
            let idx = graph.add_node(krate.clone());
            if name_index.insert(krate.name.clone(), idx).is_some() {
                anyhow::bail!("duplicate crate name: {}", krate.name);
            }
        }

        for krate in &crates {
            let dep_idx = *name_index.get(&krate.name).context("missing node")?;
            for dep_name in &krate.dependencies {
                if let Some(&src_idx) = name_index.get(dep_name) {
                    // One edge per pair; a self dev-dependency is not a cycle.
                    if src_idx != dep_idx {
                        graph.update_edge(src_idx, dep_idx, ());
                    }
                }
            }
        }

        let mut cycle_nodes: Vec<String> = kosaraju_scc(&graph)
            .into_iter()
            .filter(|c| c.len() > 1)
            .flatten()
            .map(|i| graph[i].name.clone())
            .collect();
        cycle_nodes.sort();

        Ok((
            DependencyGraph { graph, name_index },
            cycle_nodes,
        ))
    }

    pub fn node_count(&self) -> usize {
        self.graph.node_count()
    }

    pub fn edge_count(&self) -> usize {
        self.graph.edge_count()
    }

    pub fn crates(&self) -> Vec<&CrateNode> {
        self.graph.node_indices().map(|i| &self.graph[i]).collect()
    }

    pub fn get_node(&self, name: &str) -> Option<&CrateNode> {
        self.name_index.get(name).map(|&idx| &self.graph[idx])
    }

    pub fn contains(&self, name: &str) -> bool {
        self.name_index.contains_key(name)
    }

    /// Get all crates that directly depend on the given crate.
    pub fn direct_dependents(&self, name: &str) -> Vec<&CrateNode> {
        if let Some(&idx) = self.name_index.get(name) {
            self.graph
                .neighbors_directed(idx, Direction::Outgoing)
                .map(|i| &self.graph[i])
                .collect()
        } else {
            Vec::new()
        }
    }

    /// Get all crates the given crate directly depends on.
    pub fn direct_dependencies(&self, name: &str) -> Vec<&CrateNode> {
        if let Some(&idx) = self.name_index.get(name) {
            self.graph
                .neighbors_directed(idx, Direction::Incoming)
                .map(|i| &self.graph[i])
                .collect()
        } else {
            Vec::new()
        }
    }

    pub fn graph(&self) -> &DiGraph<CrateNode, ()> {
        &self.graph
    }

    pub fn name_index(&self) -> &HashMap<String, NodeIndex> {
        &self.name_index
    }
}

/// Dependency cycles collapsed to one component each, dependencies first.
/// Returns the components (members sorted by name) and each node's component.
fn components(g: &DiGraph<CrateNode, ()>) -> (Vec<Vec<NodeIndex>>, Vec<usize>) {
    let mut comps = kosaraju_scc(g);
    comps.reverse();
    let mut of = vec![0; g.node_count()];
    for (c, members) in comps.iter_mut().enumerate() {
        members.sort_by(|&a, &b| g[a].name.cmp(&g[b].name));
        for m in members {
            of[m.index()] = c;
        }
    }
    (comps, of)
}

/// Longest chain ending (`Incoming`) or starting (`Outgoing`) at each component,
/// as its length and the neighbouring component on it.
fn longest(
    g: &DiGraph<CrateNode, ()>,
    comps: &[Vec<NodeIndex>],
    of: &[usize],
    direction: Direction,
) -> Vec<(usize, Option<usize>)> {
    let mut best = vec![(0, None); comps.len()];
    let mut order: Vec<usize> = (0..comps.len()).collect();
    if direction == Direction::Outgoing {
        order.reverse();
    }
    for c in order {
        for &m in &comps[c] {
            for n in g.neighbors_directed(m, direction) {
                let other = of[n.index()];
                if other != c && best[other].0 + 1 > best[c].0 {
                    best[c] = (best[other].0 + 1, Some(other));
                }
            }
        }
    }
    best
}

/// Computes dependency layers. Layer 0 = crates with no in-fleet dependencies.
pub struct LayerCalculator;

impl LayerCalculator {
    /// Every crate appears in exactly one layer. Crates that form a dependency
    /// cycle share a layer.
    pub fn compute(graph: &DependencyGraph) -> Vec<BTreeSet<String>> {
        let g = graph.graph();
        let (comps, of) = components(g);
        let mut layers: Vec<BTreeSet<String>> = Vec::new();
        for (members, (depth, _)) in comps.iter().zip(longest(g, &comps, &of, Direction::Incoming)) {
            if layers.len() <= depth {
                layers.resize(depth + 1, BTreeSet::new());
            }
            layers[depth].extend(members.iter().map(|&m| g[m].name.clone()));
        }
        layers
    }

    /// The layer of one crate.
    pub fn layer_of(graph: &DependencyGraph, name: &str) -> Option<usize> {
        Self::compute(graph).iter().position(|l| l.contains(name))
    }
}

/// Longest dependency chain. A dependency cycle counts as a single step and is
/// named by its first member.
pub struct CriticalPath;

impl CriticalPath {
    /// Length in edges and the chain, dependencies first.
    pub fn find(graph: &DependencyGraph) -> (usize, Vec<String>) {
        let g = graph.graph();
        let (comps, of) = components(g);
        let best = longest(g, &comps, &of, Direction::Incoming);
        let mut end = 0;
        for c in 1..comps.len() {
            if best[c].0 > best[end].0 {
                end = c;
            }
        }
        if comps.is_empty() {
            return (0, Vec::new());
        }
        let mut path = Vec::new();
        let mut cur = Some(end);
        while let Some(c) = cur {
            path.push(g[comps[c][0]].name.clone());
            cur = best[c].1;
        }
        path.reverse();
        (best[end].0, path)
    }

    /// The longest chain that passes through `name`.
    pub fn find_through(graph: &DependencyGraph, name: &str) -> (usize, Vec<String>) {
        let g = graph.graph();
        let Some(&start) = graph.name_index().get(name) else {
            return (0, Vec::new());
        };
        let (comps, of) = components(g);
        let below = longest(g, &comps, &of, Direction::Incoming);
        let above = longest(g, &comps, &of, Direction::Outgoing);
        let start_comp = of[start.index()];
        let mut path = Vec::new();
        let mut cur = below[start_comp].1;
        while let Some(c) = cur {
            path.push(g[comps[c][0]].name.clone());
            cur = below[c].1;
        }
        path.reverse();
        path.push(name.to_string());
        cur = above[start_comp].1;
        while let Some(c) = cur {
            path.push(g[comps[c][0]].name.clone());
            cur = above[c].1;
        }
        (below[start_comp].0 + above[start_comp].0, path)
    }
}

/// Analyzes the blast radius of a change to a crate.
pub struct ImpactAnalyzer<'a> {
    graph: &'a DependencyGraph,
}

impl<'a> ImpactAnalyzer<'a> {
    pub fn new(graph: &'a DependencyGraph) -> Self {
        ImpactAnalyzer { graph }
    }

    /// Count all downstream crates (direct + transitive dependents).
    pub fn downstream_count(&self, name: &str) -> usize {
        self.downstream_set(name).len()
    }

    /// Get the set of all downstream crate names.
    pub fn downstream_set(&self, name: &str) -> HashSet<String> {
        let g = self.graph.graph();
        let ni = self.graph.name_index();
        let mut visited = HashSet::new();

        if let Some(&start) = ni.get(name) {
            let mut stack = vec![start];
            while let Some(node) = stack.pop() {
                for neighbor in g.neighbors_directed(node, Direction::Outgoing) {
                    let nname = &g[neighbor].name;
                    if neighbor != start && visited.insert(nname.clone()) {
                        stack.push(neighbor);
                    }
                }
            }
        }

        visited
    }

    /// Get downstream crates organized by distance (how many hops away).
    pub fn downstream_by_depth(&self, name: &str) -> Vec<BTreeSet<String>> {
        let g = self.graph.graph();
        let ni = self.graph.name_index();
        let mut layers: Vec<BTreeSet<String>> = Vec::new();
        let mut visited: HashSet<NodeIndex> = HashSet::new();

        if let Some(&start) = ni.get(name) {
            let mut current = vec![start];
            visited.insert(start);

            while !current.is_empty() {
                let mut next = Vec::new();
                let mut layer = BTreeSet::new();

                for node in &current {
                    for neighbor in g.neighbors_directed(*node, Direction::Outgoing) {
                        if visited.insert(neighbor) {
                            layer.insert(g[neighbor].name.clone());
                            next.push(neighbor);
                        }
                    }
                }

                if !layer.is_empty() {
                    layers.push(layer);
                }
                current = next;
            }
        }

        layers
    }

    /// Find the most-depended-on crate in the fleet.
    pub fn most_depended_on(&self) -> (String, usize) {
        let g = self.graph.graph();
        let mut best_name = String::new();
        let mut best_count = 0usize;

        for idx in g.node_indices() {
            let count = self.downstream_count(&g[idx].name);
            if count > best_count {
                best_count = count;
                best_name = g[idx].name.clone();
            }
        }

        (best_name, best_count)
    }

    /// Rank all crates by downstream impact.
    pub fn rank_by_impact(&self) -> Vec<(String, usize)> {
        let g = self.graph.graph();
        let mut ranks: Vec<(String, usize)> = g
            .node_indices()
            .map(|idx| {
                let name = g[idx].name.clone();
                let count = self.downstream_count(&name);
                (name, count)
            })
            .collect();
        ranks.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        ranks
    }
}

/// Finds crates whose dependency trees have the same shape: they are bisimilar,
/// counting multiplicity, when their dependencies can be paired off into
/// bisimilar pairs.
pub struct BisimulationChecker;

impl BisimulationChecker {
    /// The coarsest such equivalence, by partition refinement: one class per node.
    fn classes(g: &DiGraph<CrateNode, ()>) -> Vec<usize> {
        let mut class = vec![0; g.node_count()];
        let mut count = 1;
        loop {
            let mut ids: HashMap<(usize, Vec<usize>), usize> = HashMap::new();
            let next: Vec<usize> = g
                .node_indices()
                .map(|n| {
                    let mut deps: Vec<usize> = g
                        .neighbors_directed(n, Direction::Incoming)
                        .map(|d| class[d.index()])
                        .collect();
                    deps.sort_unstable();
                    let fresh = ids.len();
                    *ids.entry((class[n.index()], deps)).or_insert(fresh)
                })
                .collect();
            if ids.len() == count {
                return class;
            }
            count = ids.len();
            class = next;
        }
    }

    /// Whether two crates are bisimilar; `false` if either is unknown.
    pub fn check(graph: &DependencyGraph, name_a: &str, name_b: &str) -> bool {
        let ni = graph.name_index();
        let (Some(a), Some(b)) = (ni.get(name_a), ni.get(name_b)) else {
            return false;
        };
        let class = Self::classes(graph.graph());
        class[a.index()] == class[b.index()]
    }

    /// Every bisimilar pair, each listed once, sorted.
    pub fn find_bisimilar_pairs(graph: &DependencyGraph) -> Vec<(String, String)> {
        let class = Self::classes(graph.graph());
        let mut groups: HashMap<usize, Vec<&str>> = HashMap::new();
        for (krate, &c) in graph.crates().iter().zip(&class) {
            groups.entry(c).or_default().push(&krate.name);
        }
        let mut pairs = Vec::new();
        for group in groups.values_mut() {
            group.sort_unstable();
            for (i, a) in group.iter().enumerate() {
                for b in &group[i + 1..] {
                    pairs.push((a.to_string(), b.to_string()));
                }
            }
        }
        pairs.sort();
        pairs
    }
}

/// Read every Cargo.toml in `dir` and below (`target` directories are not
/// entered). Manifests that cannot be parsed are reported on stderr; workspace
/// manifests without a package are passed over.
pub fn scan_cargo_tomls(dir: &str) -> Result<Vec<CrateNode>> {
    let mut crates = Vec::new();
    let mut seen = HashSet::new();
    let mut pending = vec![std::path::PathBuf::from(dir)];
    while let Some(path) = pending.pop() {
        // Each real directory once, so that symbolic link loops end.
        let real = std::fs::canonicalize(&path).context("cannot read dir")?;
        if !seen.insert(real) {
            continue;
        }
        let entries = std::fs::read_dir(&path).context("cannot read dir")?;
        let cargo = path.join("Cargo.toml");
        if cargo.is_file() {
            let shown = cargo.to_string_lossy().into_owned();
            let parsed = std::fs::read_to_string(&cargo)
                .map_err(anyhow::Error::from)
                .and_then(|content| {
                    let value: toml::Value = content.parse()?;
                    if value.get("package").is_none() && value.get("workspace").is_some() {
                        return Ok(None);
                    }
                    CrateNode::from_toml_str(&content, &shown).map(Some)
                });
            match parsed {
                Ok(Some(krate)) => crates.push(krate),
                Ok(None) => {}
                Err(e) => eprintln!("warning: skipped {shown}: {e:#}"),
            }
        }
        if path != std::path::Path::new(dir) && path.file_name().is_some_and(|n| n == "target") {
            continue;
        }
        for entry in entries {
            let child = entry?.path();
            if child.is_dir() {
                pending.push(child);
            }
        }
    }
    crates.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(crates)
}
