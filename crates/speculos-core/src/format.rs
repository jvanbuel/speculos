//! On-disk format: YAML with nested elements.
//!
//! ```yaml
//! name: Speculos
//! elements:
//!   - id: speculos
//!     kind: system
//!     name: Speculos
//!     children:
//!       - id: server
//!         kind: container
//!         type: service
//!         technology: Rust, axum
//! relationships:
//!   - from: web
//!     to: server
//!     label: Applies operations
//! ```
//!
//! Relationship ids are optional on disk; missing ids are derived
//! deterministically from the endpoints.

use crate::model::{Element, Flow, Interaction, Kind, Model, Relationship, Status};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("invalid YAML: {0}")]
    Yaml(#[from] serde_yaml::Error),
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(String),
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Serialize, Deserialize)]
struct FileElement {
    id: String,
    kind: Kind,
    name: String,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    archetype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    technology: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    team: Option<String>,
    #[serde(default, skip_serializing_if = "Status::is_default")]
    status: Status,
    #[serde(default, skip_serializing_if = "is_false")]
    external: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    children: Vec<FileElement>,
}

#[derive(Debug, Serialize, Deserialize)]
struct FileRelationship {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    from: String,
    to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    technology: Option<String>,
    #[serde(default, skip_serializing_if = "Interaction::is_default")]
    interaction: Interaction,
    #[serde(default, skip_serializing_if = "Status::is_default")]
    status: Status,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct FileModel {
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default)]
    elements: Vec<FileElement>,
    #[serde(default)]
    relationships: Vec<FileRelationship>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    flows: Vec<Flow>,
}

/// Deterministic relationship id: `from->to`, suffixed on collision.
pub fn relationship_id(from: &str, to: &str, taken: &HashSet<String>) -> String {
    let base = format!("{from}->{to}");
    if !taken.contains(&base) {
        return base;
    }
    (2..).map(|n| format!("{base}#{n}")).find(|c| !taken.contains(c)).unwrap()
}

fn flatten(out: &mut Vec<Element>, fe: FileElement, parent: Option<String>) {
    let id = fe.id.clone();
    out.push(Element {
        id: fe.id,
        kind: fe.kind,
        name: fe.name,
        archetype: fe.archetype,
        description: fe.description,
        technology: fe.technology,
        team: fe.team,
        status: fe.status,
        external: fe.external,
        tags: fe.tags,
        parent,
    });
    for c in fe.children {
        flatten(out, c, Some(id.clone()));
    }
}

fn nest(model: &Model, parent: Option<&str>) -> Vec<FileElement> {
    model
        .elements
        .iter()
        .filter(|e| e.parent.as_deref() == parent)
        .map(|e| FileElement {
            id: e.id.clone(),
            kind: e.kind,
            name: e.name.clone(),
            archetype: e.archetype.clone(),
            technology: e.technology.clone(),
            team: e.team.clone(),
            status: e.status,
            external: e.external,
            tags: e.tags.clone(),
            description: e.description.clone(),
            children: nest(model, Some(&e.id)),
        })
        .collect()
}

fn from_file(fm: FileModel) -> Result<Model, FormatError> {
    let mut elements = vec![];
    for fe in fm.elements {
        flatten(&mut elements, fe, None);
    }
    let mut seen = HashSet::new();
    for e in &elements {
        if !seen.insert(e.id.clone()) {
            return Err(FormatError::Invalid(format!("duplicate element id `{}`", e.id)));
        }
    }
    let mut taken: HashSet<String> = fm.relationships.iter().filter_map(|r| r.id.clone()).collect();
    let mut relationships = vec![];
    for r in fm.relationships {
        let id = match r.id {
            Some(id) => id,
            None => {
                let id = relationship_id(&r.from, &r.to, &taken);
                taken.insert(id.clone());
                id
            }
        };
        relationships.push(Relationship {
            id,
            from: r.from,
            to: r.to,
            label: r.label,
            technology: r.technology,
            interaction: r.interaction,
            status: r.status,
            tags: r.tags,
        });
    }
    let model = Model {
        name: fm.name,
        description: fm.description,
        elements,
        relationships,
        flows: fm.flows,
    };
    crate::ops::check_structure(&model).map_err(FormatError::Invalid)?;
    Ok(model)
}

fn to_file(model: &Model) -> FileModel {
    FileModel {
        name: model.name.clone(),
        description: model.description.clone(),
        elements: nest(model, None),
        relationships: model
            .relationships
            .iter()
            .map(|r| {
                let derived = r.id.starts_with(&format!("{}->{}", r.from, r.to));
                FileRelationship {
                    // Only persist ids that cannot be re-derived.
                    id: if derived && !r.id.contains('#') { None } else { Some(r.id.clone()) },
                    from: r.from.clone(),
                    to: r.to.clone(),
                    label: r.label.clone(),
                    technology: r.technology.clone(),
                    interaction: r.interaction,
                    status: r.status,
                    tags: r.tags.clone(),
                }
            })
            .collect(),
        flows: model.flows.clone(),
    }
}

pub fn parse_yaml(src: &str) -> Result<Model, FormatError> {
    from_file(serde_yaml::from_str(src)?)
}

pub fn to_yaml(model: &Model) -> String {
    let header = "# Speculos architecture model. Edit by hand, with `speculos` commands, by voice or through an agent.\n";
    format!("{header}{}", serde_yaml::to_string(&to_file(model)).expect("model serializes"))
}

/// Parse either the nested file format or the flat JSON shape used by the API.
pub fn parse_any(src: &str) -> Result<Model, FormatError> {
    let trimmed = src.trim_start();
    if trimmed.starts_with('{') {
        if let Ok(m) = serde_json::from_str::<Model>(trimmed) {
            crate::ops::check_structure(&m).map_err(FormatError::Invalid)?;
            return Ok(m);
        }
    }
    parse_yaml(src)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = r#"
name: Shop
elements:
  - id: customer
    kind: person
    name: Customer
  - id: shop
    kind: system
    name: Shop
    children:
      - id: web
        kind: container
        type: webapp
        name: Web
        technology: React
      - id: db
        kind: container
        type: database
        name: DB
relationships:
  - from: customer
    to: web
    label: Browses
  - from: web
    to: db
  - from: web
    to: db
    label: Second
"#;

    #[test]
    fn roundtrip() {
        let m = parse_yaml(SRC).unwrap();
        assert_eq!(m.elements.len(), 4);
        assert_eq!(m.element("web").unwrap().parent.as_deref(), Some("shop"));
        assert_eq!(m.relationships[1].id, "web->db");
        assert_eq!(m.relationships[2].id, "web->db#2");
        let out = to_yaml(&m);
        let again = parse_yaml(&out).unwrap();
        assert_eq!(m, again);
        // Output is stable.
        assert_eq!(out, to_yaml(&again));
    }

    #[test]
    fn rejects_bad_nesting() {
        let bad = "name: x\nelements:\n  - id: c\n    kind: container\n    name: C\n";
        assert!(parse_yaml(bad).is_err());
    }
}
