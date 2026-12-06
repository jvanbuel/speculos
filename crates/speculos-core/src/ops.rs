//! Operations: the one way to change a model.
//!
//! The web UI, the CLI, agents and the voice interpreters all produce the same
//! JSON operations, e.g.
//!
//! ```json
//! {"op": "add", "kind": "container", "name": "Order Service", "in": "shop", "type": "service", "technology": "Go"}
//! {"op": "relate", "from": "web", "to": "order service", "label": "Places orders", "technology": "HTTPS"}
//! ```
//!
//! Every reference (`in`, `from`, `to`, `target`) may be an id or a name; it
//! is resolved with [`crate::resolve`]. A batch is applied atomically.

use crate::format::relationship_id;
use crate::model::{slugify, Element, Flow, FlowStep, Interaction, Kind, Model, Relationship, Status};
use crate::resolve::resolve;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Fields that can be changed on an element. `Some("")` clears a field.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ElementPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub archetype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub technology: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RelationshipPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub technology: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interaction: Option<Interaction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Op {
    /// Add an element.
    Add {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        kind: Kind,
        name: String,
        #[serde(rename = "in", alias = "parent", default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
        #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
        archetype: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        technology: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        team: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<Status>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        external: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tags: Vec<String>,
    },
    /// Change fields of an element.
    Update {
        target: String,
        #[serde(default)]
        set: ElementPatch,
    },
    /// Remove an element, its descendants and every relationship touching them.
    Remove {
        target: String,
    },
    /// Re-parent an element (`in: null` moves it to the top level).
    Move {
        target: String,
        #[serde(rename = "in", alias = "parent", default)]
        parent: Option<String>,
    },
    /// Add a relationship.
    Relate {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        from: String,
        to: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        technology: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        interaction: Option<Interaction>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<Status>,
    },
    /// Change a relationship, addressed by id or by `from` + `to`.
    UpdateRelationship {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
        #[serde(default)]
        set: RelationshipPatch,
    },
    /// Remove relationship(s), by id or by `from` + `to` (all between them).
    Unrelate {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
    },
    /// Set model name / description.
    Meta {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
    /// Add or replace a flow (dynamic view).
    Flow {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        steps: Vec<FlowStep>,
    },
    RemoveFlow {
        target: String,
    },
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum OpError {
    #[error(transparent)]
    Resolve(#[from] crate::resolve::ResolveError),
    #[error("{0}")]
    Invalid(String),
}

/// What an operation did, in resolved terms.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "camelCase")]
pub enum Change {
    Added { id: String, kind: Kind },
    Updated { id: String },
    Removed { ids: Vec<String>, relationships: Vec<String> },
    Moved { id: String, parent: Option<String> },
    Related { id: String },
    RelationshipUpdated { id: String },
    Unrelated { ids: Vec<String> },
    Meta,
    FlowSet { id: String },
    FlowRemoved { id: String },
}

impl Change {
    pub fn describe(&self, m: &Model) -> String {
        match self {
            Change::Added { id, kind } => format!("added {kind} {} ({id})", m.display_name(id)),
            Change::Updated { id } => format!("updated {}", m.display_name(id)),
            Change::Removed { ids, relationships } => {
                format!(
                    "removed {} element(s) and {} relationship(s): {}",
                    ids.len(),
                    relationships.len(),
                    ids.join(", ")
                )
            }
            Change::Moved { id, parent } => {
                format!(
                    "moved {} into {}",
                    m.display_name(id),
                    parent.as_deref().map(|p| m.display_name(p)).unwrap_or("top level".into())
                )
            }
            Change::Related { id } => {
                let r = m.relationship(id);
                match r {
                    Some(r) => format!(
                        "related {} -> {}{}",
                        m.display_name(&r.from),
                        m.display_name(&r.to),
                        r.label.as_deref().map(|l| format!(" ({l})")).unwrap_or_default()
                    ),
                    None => format!("related {id}"),
                }
            }
            Change::RelationshipUpdated { id } => format!("updated relationship {id}"),
            Change::Unrelated { ids } => format!("removed relationship(s) {}", ids.join(", ")),
            Change::Meta => "updated model metadata".into(),
            Change::FlowSet { id } => format!("set flow {id}"),
            Change::FlowRemoved { id } => format!("removed flow {id}"),
        }
    }
}

fn blank_to_none(s: Option<String>) -> Option<String> {
    s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn apply_opt(field: &mut Option<String>, v: &Option<String>) {
    if let Some(v) = v {
        *field = blank_to_none(Some(v.clone()));
    }
}

fn unique_id(model: &Model, base: &str) -> String {
    if model.element(base).is_none() {
        return base.to_string();
    }
    (2..).map(|n| format!("{base}-{n}")).find(|c| model.element(c).is_none()).unwrap()
}

/// Check nesting rules: containers live in systems, components in containers.
pub fn check_parent(model: &Model, kind: Kind, parent: Option<&str>) -> Result<(), String> {
    let pk = parent.map(|p| model.element(p).map(|e| e.kind).ok_or_else(|| format!("unknown parent `{p}`")));
    match (kind.parent_kind(), pk) {
        (None, None) => Ok(()),
        (None, Some(Ok(k))) => Err(format!("a {kind} is top-level and cannot be placed inside a {k}")),
        (Some(want), None) => Err(format!("a {kind} must be placed inside a {want} (use `in`)")),
        (Some(want), Some(Ok(k))) if k == want => Ok(()),
        (Some(want), Some(Ok(k))) => Err(format!("a {kind} must be placed inside a {want}, not a {k}")),
        (_, Some(Err(e))) => Err(e),
    }
}

/// Structural invariants of a whole model (used after parsing).
pub fn check_structure(model: &Model) -> Result<(), String> {
    let mut ids = HashSet::new();
    for e in &model.elements {
        if !ids.insert(e.id.as_str()) {
            return Err(format!("duplicate element id `{}`", e.id));
        }
    }
    for e in &model.elements {
        check_parent(model, e.kind, e.parent.as_deref()).map_err(|m| format!("{}: {m}", e.id))?;
    }
    let mut rids = HashSet::new();
    for r in &model.relationships {
        if !rids.insert(r.id.as_str()) {
            return Err(format!("duplicate relationship id `{}`", r.id));
        }
        for end in [&r.from, &r.to] {
            if !ids.contains(end.as_str()) {
                return Err(format!("relationship {} refers to unknown element `{end}`", r.id));
            }
        }
    }
    Ok(())
}

fn find_relationships(model: &Model, id: &Option<String>, from: &Option<String>, to: &Option<String>) -> Result<Vec<String>, OpError> {
    if let Some(id) = id {
        return if model.relationship(id).is_some() {
            Ok(vec![id.clone()])
        } else {
            Err(OpError::Invalid(format!("no relationship with id `{id}`")))
        };
    }
    let (Some(f), Some(t)) = (from, to) else {
        return Err(OpError::Invalid("address a relationship with `id` or with `from` and `to`".into()));
    };
    let f = resolve(model, f)?;
    let t = resolve(model, t)?;
    let ids: Vec<String> = model
        .relationships
        .iter()
        .filter(|r| r.from == f && r.to == t)
        .map(|r| r.id.clone())
        .collect();
    if ids.is_empty() {
        Err(OpError::Invalid(format!("no relationship from `{f}` to `{t}`")))
    } else {
        Ok(ids)
    }
}

/// Apply one operation in place.
pub fn apply_op(model: &mut Model, op: &Op) -> Result<Change, OpError> {
    match op {
        Op::Add {
            id,
            kind,
            name,
            parent,
            archetype,
            description,
            technology,
            team,
            status,
            external,
            tags,
        } => {
            let name = name.trim();
            if name.is_empty() {
                return Err(OpError::Invalid("an element needs a name".into()));
            }
            let parent = match parent.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
                Some(p) => Some(resolve(model, p)?),
                None => None,
            };
            check_parent(model, *kind, parent.as_deref()).map_err(OpError::Invalid)?;
            let id = match id {
                Some(id) if model.element(id).is_some() => {
                    return Err(OpError::Invalid(format!("an element with id `{id}` already exists")))
                }
                Some(id) => id.clone(),
                None => unique_id(model, &slugify(name)),
            };
            let mut e = Element::new(id.clone(), *kind, name);
            e.parent = parent;
            e.archetype = blank_to_none(archetype.clone()).map(|a| a.to_lowercase());
            e.description = blank_to_none(description.clone());
            e.technology = blank_to_none(technology.clone());
            e.team = blank_to_none(team.clone());
            e.status = status.unwrap_or_default();
            e.external = *external;
            e.tags = tags.clone();
            model.elements.push(e);
            Ok(Change::Added { id, kind: *kind })
        }
        Op::Update { target, set } => {
            let id = resolve(model, target)?;
            let e = model.element_mut(&id).unwrap();
            if let Some(n) = &set.name {
                if n.trim().is_empty() {
                    return Err(OpError::Invalid("name cannot be empty".into()));
                }
                e.name = n.trim().to_string();
            }
            apply_opt(&mut e.archetype, &set.archetype.as_ref().map(|a| a.to_lowercase()));
            apply_opt(&mut e.description, &set.description);
            apply_opt(&mut e.technology, &set.technology);
            apply_opt(&mut e.team, &set.team);
            if let Some(s) = set.status {
                e.status = s;
            }
            if let Some(x) = set.external {
                e.external = x;
            }
            if let Some(t) = &set.tags {
                e.tags = t.clone();
            }
            Ok(Change::Updated { id })
        }
        Op::Remove { target } => {
            let id = resolve(model, target)?;
            let mut ids = vec![id.clone()];
            ids.extend(model.descendants(&id));
            let set: HashSet<&str> = ids.iter().map(String::as_str).collect();
            let rels: Vec<String> = model
                .relationships
                .iter()
                .filter(|r| set.contains(r.from.as_str()) || set.contains(r.to.as_str()))
                .map(|r| r.id.clone())
                .collect();
            model.elements.retain(|e| !set.contains(e.id.as_str()));
            model.relationships.retain(|r| !rels.contains(&r.id));
            for f in &mut model.flows {
                f.steps.retain(|s| !set.contains(s.from.as_str()) && !set.contains(s.to.as_str()));
            }
            Ok(Change::Removed { ids, relationships: rels })
        }
        Op::Move { target, parent } => {
            let id = resolve(model, target)?;
            let parent = match parent.as_deref().filter(|p| !p.trim().is_empty()) {
                Some(p) => Some(resolve(model, p)?),
                None => None,
            };
            if let Some(p) = &parent {
                if model.is_ancestor_or_self(&id, p) {
                    return Err(OpError::Invalid("cannot move an element into itself".into()));
                }
            }
            let kind = model.element(&id).unwrap().kind;
            check_parent(model, kind, parent.as_deref()).map_err(OpError::Invalid)?;
            model.element_mut(&id).unwrap().parent = parent.clone();
            Ok(Change::Moved { id, parent })
        }
        Op::Relate {
            id,
            from,
            to,
            label,
            technology,
            interaction,
            status,
        } => {
            let f = resolve(model, from)?;
            let t = resolve(model, to)?;
            if f == t {
                return Err(OpError::Invalid("an element cannot relate to itself".into()));
            }
            let taken: HashSet<String> = model.relationships.iter().map(|r| r.id.clone()).collect();
            let rid = match id {
                Some(i) if taken.contains(i) => return Err(OpError::Invalid(format!("relationship `{i}` already exists"))),
                Some(i) => i.clone(),
                None => relationship_id(&f, &t, &taken),
            };
            model.relationships.push(Relationship {
                id: rid.clone(),
                from: f,
                to: t,
                label: blank_to_none(label.clone()),
                technology: blank_to_none(technology.clone()),
                interaction: interaction.unwrap_or_default(),
                status: status.unwrap_or_default(),
                tags: vec![],
            });
            Ok(Change::Related { id: rid })
        }
        Op::UpdateRelationship { id, from, to, set } => {
            let ids = find_relationships(model, id, from, to)?;
            let rid = ids[0].clone();
            let r = model.relationships.iter_mut().find(|r| r.id == rid).unwrap();
            apply_opt(&mut r.label, &set.label);
            apply_opt(&mut r.technology, &set.technology);
            if let Some(i) = set.interaction {
                r.interaction = i;
            }
            if let Some(s) = set.status {
                r.status = s;
            }
            Ok(Change::RelationshipUpdated { id: rid })
        }
        Op::Unrelate { id, from, to } => {
            let ids = find_relationships(model, id, from, to)?;
            model.relationships.retain(|r| !ids.contains(&r.id));
            Ok(Change::Unrelated { ids })
        }
        Op::Meta { name, description } => {
            if let Some(n) = name {
                model.name = n.clone();
            }
            if let Some(d) = description {
                model.description = blank_to_none(Some(d.clone()));
            }
            Ok(Change::Meta)
        }
        Op::Flow {
            id,
            name,
            description,
            steps,
        } => {
            let fid = id.clone().unwrap_or_else(|| slugify(name));
            let mut resolved = vec![];
            for s in steps {
                resolved.push(FlowStep {
                    from: resolve(model, &s.from)?,
                    to: resolve(model, &s.to)?,
                    label: s.label.clone(),
                });
            }
            let flow = Flow {
                id: fid.clone(),
                name: name.clone(),
                description: blank_to_none(description.clone()),
                steps: resolved,
            };
            if let Some(existing) = model.flows.iter_mut().find(|f| f.id == fid) {
                *existing = flow;
            } else {
                model.flows.push(flow);
            }
            Ok(Change::FlowSet { id: fid })
        }
        Op::RemoveFlow { target } => {
            let t = slugify(target);
            let before = model.flows.len();
            model.flows.retain(|f| f.id != *target && f.id != t);
            if model.flows.len() == before {
                return Err(OpError::Invalid(format!("no flow `{target}`")));
            }
            Ok(Change::FlowRemoved { id: target.clone() })
        }
    }
}

/// Apply a batch atomically: either every operation succeeds or the model is
/// unchanged. Errors carry the index of the failing operation.
pub fn apply_all(model: &Model, ops: &[Op]) -> Result<(Model, Vec<Change>), (usize, OpError)> {
    let mut m = model.clone();
    let mut changes = vec![];
    for (i, op) in ops.iter().enumerate() {
        changes.push(apply_op(&mut m, op).map_err(|e| (i, e))?);
    }
    Ok((m, changes))
}

/// Parse operations from JSON: a single op, an array, or `{"ops": [...]}`.
pub fn parse_ops(src: &str) -> Result<Vec<Op>, String> {
    let v: serde_json::Value = serde_json::from_str(src).map_err(|e| format!("invalid JSON: {e}"))?;
    let arr = match v {
        serde_json::Value::Array(a) => a,
        serde_json::Value::Object(ref o) if o.contains_key("ops") => match o.get("ops") {
            Some(serde_json::Value::Array(a)) => a.clone(),
            _ => return Err("`ops` must be an array".into()),
        },
        other => vec![other],
    };
    arr.into_iter()
        .enumerate()
        .map(|(i, v)| serde_json::from_value::<Op>(v).map_err(|e| format!("operation {i}: {e}")))
        .collect()
}

/// Human-readable one-liner for an operation (used for suggestions).
pub fn summarize(op: &Op) -> String {
    match op {
        Op::Add {
            kind,
            name,
            parent,
            archetype,
            technology,
            ..
        } => {
            let mut s = format!("Add {} “{name}”", archetype.as_deref().unwrap_or(kind.as_str()));
            if let Some(p) = parent {
                s += &format!(" in {p}");
            }
            if let Some(t) = technology {
                s += &format!(" [{t}]");
            }
            s
        }
        Op::Update { target, set } => {
            let fields: Vec<String> = serde_json::to_value(set)
                .ok()
                .and_then(|v| v.as_object().cloned())
                .map(|o| {
                    o.iter()
                        .map(|(k, v)| format!("{k}={}", v.as_str().map(String::from).unwrap_or(v.to_string())))
                        .collect()
                })
                .unwrap_or_default();
            format!("Update {target}: {}", fields.join(", "))
        }
        Op::Remove { target } => format!("Remove {target}"),
        Op::Move { target, parent } => format!("Move {target} into {}", parent.as_deref().unwrap_or("top level")),
        Op::Relate {
            from,
            to,
            label,
            technology,
            interaction,
            ..
        } => {
            let arrow = if *interaction == Some(Interaction::Async) { "⇢" } else { "→" };
            let mut s = format!("{from} {arrow} {to}");
            if let Some(l) = label {
                s += &format!(" “{l}”");
            }
            if let Some(t) = technology {
                s += &format!(" [{t}]");
            }
            s
        }
        Op::UpdateRelationship { id, from, to, .. } => {
            format!(
                "Update relationship {}",
                id.clone()
                    .unwrap_or(format!("{} → {}", from.as_deref().unwrap_or("?"), to.as_deref().unwrap_or("?")))
            )
        }
        Op::Unrelate { id, from, to } => {
            format!(
                "Disconnect {}",
                id.clone()
                    .unwrap_or(format!("{} → {}", from.as_deref().unwrap_or("?"), to.as_deref().unwrap_or("?")))
            )
        }
        Op::Meta { .. } => "Update model metadata".into(),
        Op::Flow { name, steps, .. } => format!("Flow “{name}” ({} steps)", steps.len()),
        Op::RemoveFlow { target } => format!("Remove flow {target}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ops(s: &str) -> Vec<Op> {
        parse_ops(s).unwrap()
    }

    #[test]
    fn build_and_cascade() {
        let m = Model::new("t");
        let (m, ch) = apply_all(
            &m,
            &ops(r#"[
              {"op":"add","kind":"person","name":"Customer"},
              {"op":"add","kind":"system","name":"Shop"},
              {"op":"add","kind":"container","name":"Order Service","in":"shop","type":"Service","technology":"Go"},
              {"op":"add","kind":"component","name":"API","in":"order service"},
              {"op":"relate","from":"customer","to":"api","label":"Orders"}
            ]"#),
        )
        .unwrap();
        assert_eq!(ch.len(), 5);
        assert_eq!(m.element("order-service").unwrap().archetype.as_deref(), Some("service"));
        assert_eq!(m.element("api").unwrap().parent.as_deref(), Some("order-service"));
        let (m2, ch) = apply_all(&m, &ops(r#"{"op":"remove","target":"Order Service"}"#)).unwrap();
        assert!(matches!(&ch[0], Change::Removed { ids, relationships } if ids.len() == 2 && relationships.len() == 1));
        assert!(m2.relationships.is_empty());
    }

    #[test]
    fn atomic_and_validated() {
        let m = Model::new("t");
        let err = apply_all(
            &m,
            &ops(r#"[{"op":"add","kind":"system","name":"S"},{"op":"add","kind":"container","name":"C"}]"#),
        )
        .unwrap_err();
        assert_eq!(err.0, 1);
        assert!(err.1.to_string().contains("must be placed inside a system"));
        let err = apply_all(
            &m,
            &ops(r#"[{"op":"add","kind":"system","name":"S"},{"op":"add","kind":"system","name":"T","in":"S"}]"#),
        )
        .unwrap_err();
        assert!(err.1.to_string().contains("top-level"));
    }

    #[test]
    fn unique_ids_and_relationship_ids() {
        let (m, _) = apply_all(
            &Model::new("t"),
            &ops(r#"[{"op":"add","kind":"system","name":"A"},{"op":"add","kind":"system","name":"A"},
                     {"op":"relate","from":"a","to":"a-2"},{"op":"relate","from":"a","to":"a-2","label":"again"}]"#),
        )
        .unwrap();
        assert_eq!(m.elements[1].id, "a-2");
        assert_eq!(m.relationships[1].id, "a->a-2#2");
        let (m, _) = apply_all(&m, &ops(r#"{"op":"unrelate","from":"a","to":"a-2"}"#)).unwrap();
        assert!(m.relationships.is_empty());
    }

    #[test]
    fn move_checks_cycles_and_kinds() {
        let (m, _) = apply_all(
            &Model::new("t"),
            &ops(r#"[{"op":"add","kind":"system","name":"A"},{"op":"add","kind":"system","name":"B"},
                     {"op":"add","kind":"container","name":"C","in":"A"}]"#),
        )
        .unwrap();
        let (m, _) = apply_all(&m, &ops(r#"{"op":"move","target":"c","in":"b"}"#)).unwrap();
        assert_eq!(m.element("c").unwrap().parent.as_deref(), Some("b"));
        assert!(apply_all(&m, &ops(r#"{"op":"move","target":"c","in":null}"#)).is_err());
    }
}
