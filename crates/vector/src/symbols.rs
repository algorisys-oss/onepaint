//! Symbols (happypaint `engine/vector/symbols.ts` and `symbol-library.ts`):
//! a set of shapes saved once and placed many times. A placed copy is
//! ordinary shapes (its parts) sharing a [`SymbolLink`] `{id, instance}`;
//! they draw, hit-test and export as plain shapes, and [`affine`] keeps the
//! link's transform (symbol space → document) up to date. The document
//! keeps a library of masters, so a symbol outlives its last copy.
//!
//! New ids come from the caller (`fresh`), so this stays deterministic.

use crate::gradient::invert;
use onepaint_stroke::bezier::{Affine, PathSpec, SymbolLink, affine};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// The longest symbol name kept.
const NAME_MAX: usize = 60;

/// A library entry: a symbol's master parts, in symbol space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SymbolDef {
    pub id: String,
    pub name: String,
    pub master: Vec<PathSpec>,
}

/// A library entry with how many copies the drawing has.
#[derive(Clone, Debug, PartialEq)]
pub struct SymbolEntry {
    pub def: SymbolDef,
    pub instances: usize,
}

/// A shape without its symbol link or id (a copy, a geometry result).
pub fn unlinked(spec: &PathSpec) -> PathSpec {
    PathSpec { symbol: None, id: None, ..spec.clone() }
}

/// The shapes as one copy of a new symbol, placed at identity. Shape ids
/// stay (the shapes keep their places in groups).
pub fn make_symbol(specs: &[PathSpec], name: &str, id: &str, instance: &str) -> Vec<PathSpec> {
    specs
        .iter()
        .map(|s| PathSpec {
            symbol: Some(SymbolLink { id: id.into(), name: name.into(), instance: instance.into(), transform: Affine::default() }),
            ..s.clone()
        })
        .collect()
}

fn same_copy(a: &SymbolLink, b: &SymbolLink) -> bool {
    a.id == b.id && a.instance == b.instance
}

/// Every part of the copy shape `i` belongs to (just `i` for a plain shape).
pub fn instance_parts(paths: &[PathSpec], i: usize) -> Vec<usize> {
    let Some(p) = paths.get(i) else { return Vec::new() };
    let Some(link) = &p.symbol else { return vec![i] };
    (0..paths.len()).filter(|&k| paths[k].symbol.as_ref().is_some_and(|s| same_copy(s, link))).collect()
}

/// Indices grown to whole copies, sorted.
pub fn expand_to_instances(paths: &[PathSpec], indices: &[usize]) -> Vec<usize> {
    let mut out: Vec<usize> = indices.iter().flat_map(|&i| instance_parts(paths, i)).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Copies of copies: each original copy gets one new instance id; shape
/// ids drop (paste, duplicate).
pub fn reinstance(specs: &[PathSpec], fresh: &mut dyn FnMut() -> String) -> Vec<PathSpec> {
    let mut map: HashMap<(String, String), String> = HashMap::new();
    specs
        .iter()
        .map(|s| {
            let symbol = s.symbol.as_ref().map(|l| {
                let inst = map.entry((l.id.clone(), l.instance.clone())).or_insert_with(&mut *fresh).clone();
                SymbolLink { instance: inst, ..l.clone() }
            });
            PathSpec { id: None, symbol, ..s.clone() }
        })
        .collect()
}

/// The link when `indices` are exactly one whole copy.
pub fn sole_instance<'a>(paths: &'a [PathSpec], indices: &[usize]) -> Option<&'a SymbolLink> {
    let first = *indices.first()?;
    let link = paths.get(first)?.symbol.as_ref()?;
    let mut sorted = indices.to_vec();
    sorted.sort_unstable();
    (instance_parts(paths, first) == sorted).then_some(link)
}

/// Every symbol the layers use: id, name and copy count, first seen first.
pub fn symbols_in(layers: &[Vec<PathSpec>]) -> Vec<(String, String, usize)> {
    let mut order: Vec<(String, String, HashSet<String>)> = Vec::new();
    for p in layers.iter().flatten() {
        let Some(s) = &p.symbol else { continue };
        match order.iter_mut().find(|e| e.0 == s.id) {
            Some(e) => {
                e.2.insert(s.instance.clone());
            }
            None => order.push((s.id.clone(), s.name.clone(), HashSet::from([s.instance.clone()]))),
        }
    }
    order.into_iter().map(|(id, name, inst)| (id, name, inst.len())).collect()
}

/// The master, mapped back from the first copy found.
pub fn symbol_master(layers: &[Vec<PathSpec>], id: &str) -> Option<Vec<PathSpec>> {
    for paths in layers {
        let Some(first) = paths.iter().position(|p| p.symbol.as_ref().is_some_and(|s| s.id == id)) else { continue };
        let Some(inv) = paths[first].symbol.as_ref().and_then(|s| invert(&s.transform)) else { continue };
        return Some(instance_parts(paths, first).into_iter().map(|k| affine(&paths[k], &inv)).collect());
    }
    None
}

/// A new copy of `master` placed by `m`.
pub fn place_instance(master: &[PathSpec], m: &Affine, instance: &str) -> Vec<PathSpec> {
    master
        .iter()
        .map(|p| {
            let mut placed = affine(p, m);
            if let Some(l) = placed.symbol.as_mut() {
                l.instance = instance.into();
            }
            placed
        })
        .collect()
}

/// Redefine from one edited copy (`source`, whole, in `source_paths`):
/// every other copy, on every layer, rebuilt from it at its first part's
/// place. The changed layers by index; `None` when `source` isn't one whole
/// copy or its placement is squashed flat.
pub fn redefine_symbol(layers: &[Vec<PathSpec>], source_paths: &[PathSpec], source: &[usize]) -> Option<HashMap<usize, Vec<PathSpec>>> {
    let link = sole_instance(source_paths, source)?.clone();
    let inv = invert(&link.transform)?;
    let mut sorted = source.to_vec();
    sorted.sort_unstable();
    let master: Vec<PathSpec> = sorted.iter().map(|&k| affine(&source_paths[k], &inv)).collect();
    let mut out = HashMap::new();
    for (li, paths) in layers.iter().enumerate() {
        let other = |p: &PathSpec| p.symbol.as_ref().is_some_and(|s| s.id == link.id && s.instance != link.instance);
        if !paths.iter().any(other) {
            continue;
        }
        let mut next = Vec::with_capacity(paths.len());
        let mut done: HashSet<String> = HashSet::new();
        for p in paths {
            let Some(s) = p.symbol.as_ref().filter(|_| other(p)) else {
                next.push(p.clone());
                continue;
            };
            if !done.insert(s.instance.clone()) {
                continue; // rebuilt at its first part
            }
            for mut part in place_instance(&master, &s.transform, &s.instance) {
                if let Some(l) = part.symbol.as_mut() {
                    l.name.clone_from(&link.name);
                }
                next.push(part);
            }
        }
        out.insert(li, next);
    }
    Some(out)
}

/// One whole copy mapped back to symbol space.
pub fn instance_master(paths: &[PathSpec], indices: &[usize]) -> Option<Vec<PathSpec>> {
    let link = sole_instance(paths, indices)?;
    let inv = invert(&link.transform)?;
    let mut sorted = indices.to_vec();
    sorted.sort_unstable();
    Some(sorted.into_iter().map(|k| affine(&paths[k], &inv)).collect())
}

// ── The library ──

fn clean_name(name: &str) -> String {
    let n: String = name.trim().chars().take(NAME_MAX).collect();
    if n.is_empty() { "Symbol".into() } else { n }
}

/// A stored library, junk and duplicate ids dropped, names cleaned.
pub fn sanitize_library(raw: Option<&serde_json::Value>) -> Vec<SymbolDef> {
    let Some(list) = raw.and_then(|v| v.as_array()) else { return Vec::new() };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for r in list {
        let Some(id) = r.get("id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else { continue };
        let Some(master) = r.get("master").and_then(|v| v.as_array()) else { continue };
        if seen.contains(id) {
            continue;
        }
        let parts: Vec<PathSpec> = master
            .iter()
            .filter(|p| p.get("subpaths").is_some_and(|s| s.is_array()))
            .filter_map(|p| serde_json::from_value(p.clone()).ok())
            .collect();
        if parts.is_empty() {
            continue;
        }
        seen.insert(id.to_string());
        let name = clean_name(r.get("name").and_then(|v| v.as_str()).unwrap_or(""));
        out.push(SymbolDef { id: id.into(), name, master: parts });
    }
    out
}

/// Copies per symbol.
pub fn instance_counts(layers: &[Vec<PathSpec>]) -> HashMap<String, usize> {
    symbols_in(layers).into_iter().map(|(id, _, n)| (id, n)).collect()
}

fn strip_instance(p: PathSpec) -> PathSpec {
    let symbol = p.symbol.map(|l| SymbolLink { instance: String::new(), transform: Affine::default(), ..l });
    PathSpec { symbol, ..p }
}

/// The library plus every symbol the copies use that it lacks (library
/// order first, then first seen).
pub fn merge_library(lib: &[SymbolDef], layers: &[Vec<PathSpec>]) -> Vec<SymbolDef> {
    let mut out = lib.to_vec();
    let mut have: HashSet<String> = out.iter().map(|d| d.id.clone()).collect();
    for p in layers.iter().flatten() {
        let Some(s) = &p.symbol else { continue };
        if have.contains(&s.id) {
            continue;
        }
        let Some(master) = symbol_master(layers, &s.id).filter(|m| !m.is_empty()) else { continue };
        have.insert(s.id.clone());
        out.push(SymbolDef { id: s.id.clone(), name: s.name.clone(), master: master.into_iter().map(strip_instance).collect() });
    }
    out
}

/// The merged library with copy counts.
pub fn symbol_entries(lib: &[SymbolDef], layers: &[Vec<PathSpec>]) -> Vec<SymbolEntry> {
    let counts = instance_counts(layers);
    merge_library(lib, layers)
        .into_iter()
        .map(|def| {
            let instances = counts.get(&def.id).copied().unwrap_or(0);
            SymbolEntry { def, instances }
        })
        .collect()
}

/// A symbol's master: the library's, else from a copy.
pub fn library_master(lib: &[SymbolDef], layers: &[Vec<PathSpec>], id: &str) -> Option<Vec<PathSpec>> {
    lib.iter().find(|d| d.id == id).map(|d| d.master.clone()).or_else(|| symbol_master(layers, id))
}

/// The library with `def` added, or replacing the entry with its id.
pub fn upsert_symbol(lib: &[SymbolDef], def: SymbolDef) -> Vec<SymbolDef> {
    let mut out = lib.to_vec();
    match out.iter_mut().find(|d| d.id == def.id) {
        Some(d) => *d = def,
        None => out.push(def),
    }
    out
}

/// Rename a symbol in the library and on every copy: the library and the
/// changed layers by index.
pub fn rename_symbol(lib: &[SymbolDef], layers: &[Vec<PathSpec>], id: &str, name: &str) -> (Vec<SymbolDef>, HashMap<usize, Vec<PathSpec>>) {
    let clean = clean_name(name);
    let next: Vec<SymbolDef> =
        merge_library(lib, layers).into_iter().map(|d| if d.id == id { SymbolDef { name: clean.clone(), ..d } } else { d }).collect();
    let mut changed = HashMap::new();
    for (li, paths) in layers.iter().enumerate() {
        if !paths.iter().any(|p| p.symbol.as_ref().is_some_and(|s| s.id == id)) {
            continue;
        }
        let renamed = paths
            .iter()
            .map(|p| {
                let mut c = p.clone();
                if let Some(s) = c.symbol.as_mut().filter(|s| s.id == id) {
                    s.name.clone_from(&clean);
                }
                c
            })
            .collect();
        changed.insert(li, renamed);
    }
    (next, changed)
}

/// The library without `id`; `None` while copies remain.
pub fn delete_symbol(lib: &[SymbolDef], layers: &[Vec<PathSpec>], id: &str) -> Option<Vec<SymbolDef>> {
    if instance_counts(layers).get(id).copied().unwrap_or(0) > 0 {
        return None;
    }
    Some(lib.iter().filter(|d| d.id != id).cloned().collect())
}

/// "Symbol n", the first n free.
pub fn next_symbol_name<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let used: HashSet<&str> = names.into_iter().collect();
    (1..).map(|n| format!("Symbol {n}")).find(|n| !used.contains(n.as_str())).unwrap_or_default()
}

/// The parts of the first copy of `id` in `paths`.
pub fn first_instance(paths: &[PathSpec], id: &str) -> Vec<usize> {
    paths.iter().position(|p| p.symbol.as_ref().is_some_and(|s| s.id == id)).map_or_else(Vec::new, |i| instance_parts(paths, i))
}

#[cfg(test)]
mod tests {
    //! Ported from `symbols.test.ts` and `symbol-library.test.ts`.
    use super::*;
    use onepaint_stroke::bezier::{PathAnchor, PathFill, Subpath};

    fn square(x: f64, y: f64, s: f64) -> PathSpec {
        PathSpec {
            subpaths: vec![Subpath {
                anchors: [[x, y], [x + s, y], [x + s, y + s], [x, y + s]].iter().map(|p| PathAnchor::corner(p[0], p[1])).collect(),
                closed: true,
            }],
            fill: Some(PathFill { color: [1.0, 0.0, 0.0], opacity: 1.0, ..Default::default() }),
            ..Default::default()
        }
    }
    fn first(p: &PathSpec) -> [f64; 2] {
        let a = &p.subpaths[0].anchors[0];
        [a.x, a.y]
    }
    fn at(e: f64, f: f64, k: f64) -> Affine {
        Affine { a: k, b: 0.0, c: 0.0, d: k, e, f }
    }

    #[test]
    fn make_symbol_links_one_copy_at_identity_and_affine_carries_it() {
        let parts = make_symbol(&[square(0.0, 0.0, 10.0), square(20.0, 0.0, 10.0)], "Symbol 1", "S", "A");
        assert!(parts.iter().all(|p| p.symbol.as_ref().is_some_and(|s| s.id == "S" && s.instance == "A")));
        assert_eq!(parts[0].symbol.as_ref().map(|s| s.transform), Some(Affine::default()));
        let moved = affine(&parts[0], &at(5.0, 7.0, 2.0));
        assert_eq!(moved.symbol.as_ref().map(|s| s.transform), Some(at(5.0, 7.0, 2.0)));
        assert_eq!(affine(&moved, &at(1.0, 1.0, 1.0)).symbol.map(|s| s.transform.e), Some(6.0));
        assert_eq!(affine(&moved, &at(0.0, 0.0, 3.0)).symbol.map(|s| s.transform.a), Some(6.0));
    }

    #[test]
    fn copies_select_whole() {
        let a = make_symbol(&[square(0.0, 0.0, 10.0), square(20.0, 0.0, 10.0)], "S1", "S", "A");
        let b = make_symbol(&[square(0.0, 50.0, 10.0)], "S1", "S", "B");
        let paths = vec![a[0].clone(), square(100.0, 100.0, 10.0), a[1].clone(), b[0].clone()];
        assert_eq!(instance_parts(&paths, 2), [0, 2]);
        assert_eq!(instance_parts(&paths, 1), [1]);
        assert_eq!(expand_to_instances(&paths, &[0, 3]), [0, 2, 3]);
        assert_eq!(sole_instance(&paths, &[0, 2]).map(|l| l.instance.as_str()), Some("A"));
        assert!(sole_instance(&paths, &[0]).is_none());
        assert!(sole_instance(&paths, &[0, 2, 3]).is_none());
    }

    #[test]
    fn reinstance_gives_one_new_id_per_copy() {
        let a = make_symbol(&[square(0.0, 0.0, 10.0), square(20.0, 0.0, 10.0)], "S1", "S", "A");
        let mut n = 0;
        let copy = reinstance(&a, &mut || {
            n += 1;
            format!("i{n}")
        });
        let inst = |p: &PathSpec| p.symbol.as_ref().map(|s| s.instance.clone());
        assert_ne!(inst(&copy[0]).as_deref(), Some("A"));
        assert_eq!(inst(&copy[0]), inst(&copy[1]));
        assert!(unlinked(&copy[0]).symbol.is_none());
    }

    #[test]
    fn master_from_a_copy_and_place() {
        let a = make_symbol(&[square(0.0, 0.0, 10.0)], "S1", "S", "A");
        let placed: Vec<PathSpec> = a.iter().map(|p| affine(p, &at(100.0, 50.0, 1.0))).collect();
        let master = symbol_master(std::slice::from_ref(&placed), "S").unwrap_or_default();
        assert_eq!(first(&master[0]), [0.0, 0.0]);
        let inst = place_instance(&master, &at(300.0, 0.0, 1.0), "C");
        assert_eq!(first(&inst[0]), [300.0, 0.0]);
        assert_eq!(inst[0].symbol.as_ref().map(|s| s.instance.as_str()), Some("C"));
        assert_eq!(symbols_in(&[[placed, inst].concat()]), [("S".to_string(), "S1".to_string(), 2)]);
    }

    #[test]
    fn redefine_rebuilds_other_copies_in_place() {
        let base = make_symbol(&[square(0.0, 0.0, 10.0)], "S1", "S", "A");
        let b = place_instance(&base, &at(100.0, 100.0, 2.0), "B");
        let edited = vec![
            PathSpec { fill: Some(PathFill { color: [0.0, 0.0, 1.0], opacity: 1.0, ..Default::default() }), ..base[0].clone() },
            PathSpec { symbol: base[0].symbol.clone(), ..square(20.0, 0.0, 5.0) },
        ];
        let layers = vec![edited.clone(), [vec![square(500.0, 500.0, 10.0)], b, vec![square(600.0, 600.0, 10.0)]].concat()];
        let out = redefine_symbol(&layers, &edited, &[0, 1]).unwrap_or_default();
        assert_eq!(out.keys().copied().collect::<Vec<_>>(), [1]);
        let l1 = &out[&1];
        assert_eq!(l1.len(), 4);
        assert_eq!(first(&l1[0])[0], 500.0);
        assert_eq!(l1[1].fill.as_ref().map(|f| f.color), Some([0.0, 0.0, 1.0]));
        assert_eq!(first(&l1[1]), [100.0, 100.0]);
        assert_eq!(first(&l1[2]), [140.0, 100.0]);
        let a2 = &l1[2].subpaths[0].anchors[2];
        assert_eq!([a2.x, a2.y], [150.0, 110.0]);
        assert!(l1[1..3].iter().all(|p| p.symbol.as_ref().is_some_and(|s| s.instance == "B")));
        assert_eq!(first(&l1[3])[0], 600.0);
    }

    #[test]
    fn shape_ids_drop_on_copies_and_stay_on_a_new_symbol() {
        let base = PathSpec { id: Some("shape1".into()), ..square(0.0, 0.0, 1.0) };
        assert!(reinstance(std::slice::from_ref(&base), &mut String::new)[0].id.is_none());
        assert_eq!(make_symbol(std::slice::from_ref(&base), "Symbol 1", "S", "A")[0].id.as_deref(), Some("shape1"));
        assert!(unlinked(&base).id.is_none());
    }

    fn library_layers() -> Vec<Vec<PathSpec>> {
        let inst = make_symbol(&[square(0.0, 0.0, 10.0)], "Star", "S1", "i1");
        let moved = place_instance(&inst, &at(50.0, 0.0, 1.0), "i2");
        vec![[inst, moved].concat(), vec![square(0.0, 0.0, 10.0)]]
    }

    #[test]
    fn the_library_counts_merges_and_keeps_orphans() {
        let layers = library_layers();
        assert_eq!(instance_counts(&layers).get("S1"), Some(&2));
        let merged = merge_library(&[], &layers);
        assert_eq!(merged.iter().map(|d| (d.id.as_str(), d.name.as_str())).collect::<Vec<_>>(), [("S1", "Star")]);
        let a = &merged[0].master[0].subpaths[0].anchors[1];
        assert_eq!([a.x, a.y], [10.0, 0.0]);
        let lib = vec![SymbolDef { id: "S1".into(), name: "Renamed".into(), master: vec![square(0.0, 0.0, 10.0)] }];
        assert_eq!(merge_library(&lib, &layers)[0].name, "Renamed");
        let lib = upsert_symbol(&[], SymbolDef { id: "S9".into(), name: "Orphan".into(), master: vec![square(0.0, 0.0, 10.0)] });
        let e = symbol_entries(&lib, &[Vec::new()]);
        assert_eq!((e.len(), e[0].def.id.as_str(), e[0].instances), (1, "S9", 0));
        assert_eq!(library_master(&lib, &[], "S9").map(|m| m.len()), Some(1));
    }

    #[test]
    fn rename_delete_sanitize_and_names() {
        let layers = library_layers();
        let (lib, changed) = rename_symbol(&[], &layers, "S1", "  Badge ");
        assert_eq!(lib[0].name, "Badge");
        assert_eq!(changed.len(), 1);
        assert!(changed[&0].iter().all(|p| p.symbol.as_ref().is_some_and(|s| s.name == "Badge")));
        let lib = vec![SymbolDef { id: "S1".into(), name: "Star".into(), master: vec![square(0.0, 0.0, 10.0)] }];
        assert!(delete_symbol(&lib, &layers, "S1").is_none());
        assert_eq!(delete_symbol(&lib, &[vec![square(0.0, 0.0, 10.0)]], "S1"), Some(Vec::new()));
        let sq = serde_json::to_value(square(0.0, 0.0, 10.0)).unwrap_or_default();
        let raw = serde_json::json!([
            {"id": "a", "name": "A", "master": [sq]},
            {"id": "a", "name": "dup", "master": [sq]},
            {"id": "b", "master": []},
            null, "x",
            {"id": "c", "name": "", "master": [sq]}
        ]);
        let out = sanitize_library(Some(&raw));
        assert_eq!(out.iter().map(|d| (d.id.as_str(), d.name.as_str())).collect::<Vec<_>>(), [("a", "A"), ("c", "Symbol")]);
        assert!(sanitize_library(Some(&serde_json::json!("nope"))).is_empty());
        assert_eq!(next_symbol_name(["Symbol 1", "Symbol 3"]), "Symbol 2");
    }
}
