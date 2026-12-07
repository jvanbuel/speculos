//! Structural diff between two models.
//!
//! Items are matched by id (context-map relations by `upstream->downstream`).
//! A changed item lists the top-level fields that differ, so a reviewer sees
//! "technology, status" instead of a YAML line diff.

use crate::view::{View, ViewEdge, ViewNode};
use crate::Model;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// One added, removed or changed item.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    /// Fields that differ; empty for added and removed items.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<String>,
}

/// Differences in one collection of the model.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Section {
    pub added: Vec<Item>,
    pub removed: Vec<Item>,
    pub changed: Vec<Item>,
}

impl Section {
    /// True when nothing in this collection changed.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }
}

/// Differences between two models, per collection.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diff {
    /// Model-level fields (name, description, namespace) that differ.
    pub model: Vec<String>,
    pub elements: Section,
    pub relationships: Section,
    pub flows: Section,
    pub contexts: Section,
    pub context_map: Section,
    pub terms: Section,
}

impl Diff {
    /// True when the two models are equal.
    pub fn is_empty(&self) -> bool {
        self.model.is_empty()
            && [
                &self.elements,
                &self.relationships,
                &self.flows,
                &self.contexts,
                &self.context_map,
                &self.terms,
            ]
            .iter()
            .all(|s| s.is_empty())
    }
}

/// Compares `old` with `new`.
pub fn diff(old: &Model, new: &Model) -> Diff {
    let names = |m: &Model| -> BTreeMap<String, String> { m.elements.iter().map(|e| (e.id.clone(), e.name.clone())).collect() };
    let (old_names, new_names) = (names(old), names(new));
    let el_name = |id: &str| {
        new_names
            .get(id)
            .or_else(|| old_names.get(id))
            .cloned()
            .unwrap_or_else(|| id.to_string())
    };

    let model_fields = ["name", "description", "namespace"];
    let (om, nm) = (to_map(old), to_map(new));
    Diff {
        model: model_fields
            .iter()
            .filter(|f| om.get(**f) != nm.get(**f))
            .map(|f| f.to_string())
            .collect(),
        elements: section(&old.elements, &new.elements, |e| (e.id.clone(), e.name.clone())),
        relationships: section(&old.relationships, &new.relationships, |r| {
            let label = r.label.as_deref().map(|l| format!(": {l}")).unwrap_or_default();
            (r.id.clone(), format!("{} -> {}{label}", el_name(&r.from), el_name(&r.to)))
        }),
        flows: section(&old.flows, &new.flows, |f| (f.id.clone(), f.name.clone())),
        contexts: section(&old.contexts, &new.contexts, |c| (c.id.clone(), c.name.clone())),
        context_map: section(&old.context_map, &new.context_map, |r| {
            let key = format!("{}->{}", r.upstream, r.downstream);
            (key.clone(), key)
        }),
        terms: section(&old.terms, &new.terms, |t| (t.id.clone(), t.name.clone())),
    }
}

fn to_map<T: Serialize>(v: &T) -> serde_json::Map<String, Value> {
    match serde_json::to_value(v) {
        Ok(Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    }
}

fn section<T: Serialize + PartialEq>(old: &[T], new: &[T], key: impl Fn(&T) -> (String, String)) -> Section {
    let index = |items: &[T]| -> BTreeMap<String, (String, usize)> {
        items
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let (id, name) = key(x);
                (id, (name, i))
            })
            .collect()
    };
    let (oi, ni) = (index(old), index(new));
    let mut s = Section::default();
    for (id, (name, i)) in &ni {
        match oi.get(id) {
            None => s.added.push(Item {
                id: id.clone(),
                name: name.clone(),
                fields: vec![],
            }),
            Some((_, j)) if old[*j] != new[*i] => {
                let (a, b) = (to_map(&old[*j]), to_map(&new[*i]));
                let mut fields: Vec<String> = a.keys().chain(b.keys()).filter(|k| a.get(*k) != b.get(*k)).cloned().collect();
                fields.sort();
                fields.dedup();
                s.changed.push(Item {
                    id: id.clone(),
                    name: name.clone(),
                    fields,
                });
            }
            Some(_) => {}
        }
    }
    for (id, (name, _)) in &oi {
        if !ni.contains_key(id) {
            s.removed.push(Item {
                id: id.clone(),
                name: name.clone(),
                fields: vec![],
            });
        }
    }
    s
}

/// How a node or edge of a diffed view differs between the two sides.
///
/// Not a lifecycle [`crate::model::Status`]: a removed node here is gone from
/// the model, not marked `removed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    Added,
    Removed,
    Changed,
    /// Unchanged itself, but something drawn inside it at a lower level changed.
    Inside,
}

/// One field of a node with its value on each side.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FieldChange {
    pub field: &'static str,
    pub old: Option<String>,
    pub new: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NodeChange {
    pub change: Change,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldChange>,
    /// Changed elements and relationships at lower levels inside this node.
    #[serde(skip_serializing_if = "is_zero")]
    pub inside: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// The changes of a merged view, keyed by node and edge id. Unchanged items are absent.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ViewDiff {
    pub nodes: BTreeMap<String, NodeChange>,
    pub edges: BTreeMap<String, Change>,
}

fn node_fields(a: &ViewNode, b: &ViewNode) -> Vec<FieldChange> {
    let text = |o: &Option<String>| o.clone().filter(|s| !s.is_empty());
    let mut out = Vec::new();
    let mut cmp = |field: &'static str, old: Option<String>, new: Option<String>| {
        if old != new {
            out.push(FieldChange { field, old, new });
        }
    };
    cmp("name", Some(a.name.clone()), Some(b.name.clone()));
    cmp("type", text(&a.archetype), text(&b.archetype));
    cmp("technology", text(&a.technology), text(&b.technology));
    cmp("logo", text(&a.icon), text(&b.icon));
    cmp("description", text(&a.description), text(&b.description));
    cmp("team", text(&a.team), text(&b.team));
    cmp(
        "status",
        Some(format!("{:?}", a.status).to_lowercase()),
        Some(format!("{:?}", b.status).to_lowercase()),
    );
    cmp("external", Some(a.external.to_string()), Some(b.external.to_string()));
    cmp("parent", text(&a.parent), text(&b.parent));
    cmp("context", text(&a.context), text(&b.context));
    cmp(
        "tags",
        Some(a.tags.join(", ")).filter(|s| !s.is_empty()),
        Some(b.tags.join(", ")).filter(|s| !s.is_empty()),
    );
    out
}

fn edge_differs(a: &ViewEdge, b: &ViewEdge) -> bool {
    a.label != b.label
        || a.technology != b.technology
        || a.interaction != b.interaction
        || a.status != b.status
        || a.edge_kind != b.edge_kind
        || a.relationships != b.relationships
}

/// Changed elements and relationships strictly inside each element, on either side.
fn inside_counts(old: &Model, new: &Model) -> BTreeMap<String, usize> {
    let d = diff(old, new);
    let parent = |id: &str| {
        let find = |m: &Model| m.elements.iter().find(|e| e.id == id).and_then(|e| e.parent.clone());
        find(new).or_else(|| find(old))
    };
    let mut counts = BTreeMap::new();
    let mut bump_ancestors = |id: &str| {
        let mut cur = parent(id);
        while let Some(p) = cur {
            *counts.entry(p.clone()).or_insert(0) += 1;
            cur = parent(&p);
        }
    };
    for s in [&d.elements.added, &d.elements.removed, &d.elements.changed] {
        s.iter().for_each(|i| bump_ancestors(&i.id));
    }
    let ends = |id: &str| {
        let find = |m: &Model| m.relationships.iter().find(|r| r.id == id).map(|r| (r.from.clone(), r.to.clone()));
        find(new).or_else(|| find(old))
    };
    for s in [&d.relationships.added, &d.relationships.removed, &d.relationships.changed] {
        for i in s {
            // A relationship counts inside the deepest element holding both ends.
            if let Some((a, b)) = ends(&i.id) {
                let chain = |mut id: Option<String>| {
                    let mut v = vec![];
                    while let Some(x) = id {
                        id = parent(&x);
                        v.push(x);
                    }
                    v
                };
                let (ca, cb) = (chain(Some(a)), chain(Some(b)));
                for anc in ca.iter().filter(|x| cb.contains(x)) {
                    *counts.entry(anc.clone()).or_insert(0) += 1;
                }
            }
        }
    }
    counts
}

/// Merge the same view computed on two models into one, with what changed.
///
/// `old_view` or `new_view` is `None` when the view does not exist on that
/// side (a system added or removed, the first commit). Nodes and edges only
/// on the old side are kept, so the merged view draws removed things where
/// they were.
///
/// # Panics
///
/// Never; with both sides `None` it returns `None`.
pub fn merge_views(old_view: Option<View>, new_view: Option<View>, old: &Model, new: &Model) -> Option<(View, ViewDiff)> {
    let mut out = ViewDiff::default();
    let (mut merged, old_view) = match (new_view, old_view) {
        (Some(n), o) => (n, o),
        (None, Some(o)) => {
            // Removed altogether: draw the old view, everything marked removed.
            let mut v = o;
            v.nodes.iter().for_each(|n| {
                out.nodes.insert(
                    n.id.clone(),
                    NodeChange {
                        change: Change::Removed,
                        fields: vec![],
                        inside: 0,
                    },
                );
            });
            v.edges.iter().for_each(|e| {
                out.edges.insert(e.id.clone(), Change::Removed);
            });
            v.subtitle = format!("{} · removed", v.subtitle);
            return Some((v, out));
        }
        (None, None) => return None,
    };
    let old_nodes: BTreeMap<&str, &ViewNode> = old_view.iter().flat_map(|v| v.nodes.iter()).map(|n| (n.id.as_str(), n)).collect();
    let old_edges: BTreeMap<&str, &ViewEdge> = old_view.iter().flat_map(|v| v.edges.iter()).map(|e| (e.id.as_str(), e)).collect();
    let inside = inside_counts(old, new);

    for n in &merged.nodes {
        let change = match old_nodes.get(n.id.as_str()) {
            None => Some(NodeChange {
                change: Change::Added,
                fields: vec![],
                inside: 0,
            }),
            Some(o) => {
                let fields = node_fields(o, n);
                let count = inside.get(&n.id).copied().unwrap_or(0);
                match (fields.is_empty(), count) {
                    (false, _) => Some(NodeChange {
                        change: Change::Changed,
                        fields,
                        inside: count,
                    }),
                    (true, 0) => None,
                    (true, c) => Some(NodeChange {
                        change: Change::Inside,
                        fields,
                        inside: c,
                    }),
                }
            }
        };
        if let Some(c) = change {
            out.nodes.insert(n.id.clone(), c);
        }
    }
    for e in &merged.edges {
        match old_edges.get(e.id.as_str()) {
            None => {
                out.edges.insert(e.id.clone(), Change::Added);
            }
            Some(o) if edge_differs(o, e) => {
                out.edges.insert(e.id.clone(), Change::Changed);
            }
            Some(_) => {}
        }
    }
    let new_ids: std::collections::BTreeSet<String> = merged.nodes.iter().map(|n| n.id.clone()).collect();
    let new_edge_ids: std::collections::BTreeSet<String> = merged.edges.iter().map(|e| e.id.clone()).collect();
    if let Some(o) = old_view {
        // Boundaries first, so a removed child never precedes its removed boundary.
        let mut gone: Vec<ViewNode> = o.nodes.into_iter().filter(|n| !new_ids.contains(&n.id)).collect();
        gone.sort_by_key(|n| !n.is_boundary);
        for n in gone {
            out.nodes.insert(
                n.id.clone(),
                NodeChange {
                    change: Change::Removed,
                    fields: vec![],
                    inside: 0,
                },
            );
            merged.nodes.push(n);
        }
        for e in o.edges.into_iter().filter(|e| !new_edge_ids.contains(&e.id)) {
            out.edges.insert(e.id.clone(), Change::Removed);
            merged.edges.push(e);
        }
    }
    Some((merged, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{apply_all, parse_ops};
    use crate::view::{compute, Lens, ViewKind};
    use crate::{Element, Kind};

    fn apply(m: &Model, ops: &str) -> Model {
        apply_all(m, &parse_ops(ops).unwrap()).unwrap().0
    }

    fn merged(old: &Model, new: &Model, kind: ViewKind) -> (View, ViewDiff) {
        let v = |m: &Model| compute(m, &kind, Lens::All, None).ok();
        merge_views(v(old), v(new), old, new).unwrap()
    }

    #[test]
    fn view_diff_at_every_level() {
        let old = apply(
            &Model::new("Shop"),
            r#"[
          {"op":"add","kind":"person","name":"Customer"},
          {"op":"add","kind":"system","name":"Shop"},
          {"op":"add","kind":"container","name":"Web","in":"shop"},
          {"op":"add","kind":"container","name":"Orders","in":"shop"},
          {"op":"add","kind":"container","name":"Legacy","in":"shop"},
          {"op":"add","kind":"component","name":"Checkout","in":"orders"},
          {"op":"relate","from":"customer","to":"web","label":"Shops"},
          {"op":"relate","from":"web","to":"legacy","label":"Old calls"}
        ]"#,
        );
        let new = apply(
            &old,
            r#"[
          {"op":"add","kind":"component","name":"Repo","in":"orders"},
          {"op":"relate","from":"checkout","to":"repo","label":"Saves"},
          {"op":"remove","target":"legacy"},
          {"op":"update","target":"web","set":{"technology":"React"}}
        ]"#,
        );

        // Landscape: Shop is unchanged itself, the changes are inside it.
        let (_, d) = merged(&old, &new, ViewKind::Landscape);
        let shop = &d.nodes["shop"];
        assert_eq!(shop.change, Change::Inside);
        assert!(shop.inside >= 4, "{shop:?}");
        assert!(!d.nodes.contains_key("customer"));

        // Containers: Legacy is drawn as removed, with its edge; Web changed.
        let (v, d) = merged(&old, &new, ViewKind::Containers("shop".into()));
        assert!(v.nodes.iter().any(|n| n.id == "legacy"), "removed node is kept");
        assert_eq!(d.nodes["legacy"].change, Change::Removed);
        assert_eq!(d.nodes["web"].change, Change::Changed);
        assert_eq!(
            d.nodes["web"].fields,
            vec![FieldChange {
                field: "technology",
                old: None,
                new: Some("React".into())
            }]
        );
        assert_eq!(d.nodes["orders"].change, Change::Inside);
        let removed: Vec<_> = d.edges.iter().filter(|(_, c)| **c == Change::Removed).collect();
        assert_eq!(removed.len(), 1, "{:?}", d.edges);

        // Components: Repo and its relationship are new.
        let (_, d) = merged(&old, &new, ViewKind::Components("orders".into()));
        assert_eq!(d.nodes["repo"].change, Change::Added);
        assert!(d.edges.values().any(|c| *c == Change::Added));

        // Swapped sides: Legacy comes back as added.
        let (_, d) = merged(&new, &old, ViewKind::Containers("shop".into()));
        assert_eq!(d.nodes["legacy"].change, Change::Added);

        // A view that only exists on the old side: drawn, everything removed.
        let gone = apply(&new, r#"{"op":"remove","target":"orders"}"#);
        let (v, d) = merged(&new, &gone, ViewKind::Components("orders".into()));
        assert!(v.nodes.iter().any(|n| n.id == "repo"));
        assert!(d.nodes.values().all(|c| c.change == Change::Removed));
    }

    #[test]
    fn finds_added_removed_and_changed() {
        let mut old = Model::new("m");
        old.elements.push(Element::new("api", Kind::System, "API"));
        old.elements.push(Element::new("db", Kind::System, "DB"));
        let mut new = old.clone();
        new.elements.retain(|e| e.id != "db");
        new.elements[0].technology = Some("Rust".into());
        new.elements.push(Element::new("web", Kind::System, "Web"));

        let d = diff(&old, &new);
        assert_eq!(d.elements.added.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["web"]);
        assert_eq!(d.elements.removed.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["db"]);
        assert_eq!(d.elements.changed[0].fields, ["technology"]);
        assert!(d.relationships.is_empty() && d.model.is_empty());
        assert!(diff(&old, &old).is_empty());
    }
}
