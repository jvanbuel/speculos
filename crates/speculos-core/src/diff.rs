//! Structural diff between two models.
//!
//! Items are matched by id (context-map relations by `upstream->downstream`).
//! A changed item lists the top-level fields that differ, so a reviewer sees
//! "technology, status" instead of a YAML line diff.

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Element, Kind};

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
