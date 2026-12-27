use crate_graph::*;
use std::process::Command;

fn krate(name: &str, deps: &[&str]) -> CrateNode {
    CrateNode {
        name: name.into(),
        version: "0.1.0".into(),
        dependencies: deps.iter().map(|d| d.to_string()).collect(),
        features: vec![],
        path: format!("{name}.toml"),
    }
}

fn cyclic() -> DependencyGraph {
    DependencyGraph::build_allow_cycles(vec![
        krate("base", &[]),
        krate("a", &["base", "b"]),
        krate("b", &["a"]),
        krate("top", &["b"]),
    ])
    .unwrap()
    .0
}

#[test]
fn cycles_lose_no_crates() {
    let g = cyclic();
    let layers = LayerCalculator::compute(&g);
    assert_eq!(layers.iter().map(|l| l.len()).sum::<usize>(), 4);
    assert_eq!(LayerCalculator::layer_of(&g, "top"), Some(2));
    assert_eq!(CriticalPath::find(&g).0, 2);
    assert_eq!(CriticalPath::find_through(&g, "a").0, 2);
    assert_eq!(ImpactAnalyzer::new(&g).downstream_count("a"), 2);
}

#[test]
fn every_cycle_member_is_reported() {
    let (_, cycle) = DependencyGraph::build_allow_cycles(vec![
        krate("a", &["b"]),
        krate("b", &["a"]),
        krate("c", &["d"]),
        krate("d", &["c"]),
    ])
    .unwrap();
    assert_eq!(cycle, ["a", "b", "c", "d"]);
}

#[test]
fn self_dependency_is_not_a_cycle_and_duplicates_are_refused() {
    assert!(DependencyGraph::build(vec![krate("a", &["a"])]).is_ok());
    assert!(DependencyGraph::build(vec![krate("a", &[]), krate("a", &[])]).is_err());
}

#[test]
fn renamed_target_and_build_dependencies_are_read() {
    let toml = r#"
[package]
name = "x"
[dependencies]
alias = { package = "real", version = "1" }
[build-dependencies]
gen = "1"
[target.'cfg(unix)'.dependencies]
unixy = "1"
"#;
    let deps = CrateNode::from_toml_str(toml, "p").unwrap().dependencies;
    assert_eq!(deps, ["gen", "real", "unixy"]);
}

#[test]
fn the_given_directory_is_scanned_and_link_loops_end() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"root\"\n",
    )
    .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.path(), dir.path().join("again")).unwrap();
    let found = scan_cargo_tomls(dir.path().to_str().unwrap()).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].name, "root");
}

#[test]
fn empty_folder_is_an_error_not_a_panic() {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_crate-graph"))
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("no crates found") && !err.contains("panicked"),
        "{err}"
    );
}

/// Greatest bisimulation by brute force: start with all pairs, delete pairs
/// whose dependencies cannot be matched one to one, until nothing changes.
fn slow(deps: &[Vec<usize>]) -> Vec<Vec<bool>> {
    fn matches(a: &[usize], b: &[usize], r: &[Vec<bool>]) -> bool {
        match a.split_first() {
            None => b.is_empty(),
            Some((&x, rest)) => (0..b.len()).any(|i| {
                let mut left = b.to_vec();
                let y = left.remove(i);
                r[x][y] && matches(rest, &left, r)
            }),
        }
    }
    let n = deps.len();
    let mut r = vec![vec![true; n]; n];
    loop {
        let mut changed = false;
        for a in 0..n {
            for b in 0..n {
                if r[a][b] && !matches(&deps[a], &deps[b], &r) {
                    r[a][b] = false;
                    changed = true;
                }
            }
        }
        if !changed {
            return r;
        }
    }
}

#[test]
fn bisimilarity_agrees_with_brute_force() {
    let mut seed = 11u64;
    let mut next = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        seed >> 40
    };
    for _ in 0..1500 {
        let n = 4 + next() as usize % 7;
        let deps: Vec<Vec<usize>> = (0..n)
            .map(|i| (0..i).filter(|_| next() % 3 == 0).collect())
            .collect();
        let names: Vec<String> = (0..n).map(|i| format!("c{i}")).collect();
        let crates = (0..n)
            .map(|i| {
                let d: Vec<&str> = deps[i].iter().map(|&j| names[j].as_str()).collect();
                krate(&names[i], &d)
            })
            .collect();
        let g = DependencyGraph::build(crates).unwrap();
        let want = slow(&deps);
        for a in 0..n {
            for b in 0..n {
                assert_eq!(
                    BisimulationChecker::check(&g, &names[a], &names[b]),
                    want[a][b],
                    "{deps:?} {a} {b}"
                );
            }
        }
    }
}
