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

use crate::model::{
    slugify, BoundedContext, ContextRelation, Element, Flow, Interaction, Kind, Model, Relationship, Status, SubdomainType, Term, TermKind,
    TermRelation,
};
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
    icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    team: Option<String>,
    #[serde(default, skip_serializing_if = "Status::is_default")]
    status: Status,
    #[serde(default, skip_serializing_if = "is_false")]
    external: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    children: Vec<FileElement>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileTerm {
    /// Omitted when it is the slug of the name; local to the context otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    name: String,
    #[serde(default, skip_serializing_if = "TermKind::is_default")]
    kind: TermKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    definition: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    aliases: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    avoid: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    aggregate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    is_a: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    relations: Vec<TermRelation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    maps_to: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    implemented_by: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct FileContext {
    id: String,
    name: String,
    #[serde(rename = "type", default, skip_serializing_if = "SubdomainType::is_default")]
    subdomain: SubdomainType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    team: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    terms: Vec<FileTerm>,
}

/// Term id: `<context>.<local>` inside a context, `<local>` otherwise.
pub fn term_id(context: Option<&str>, local: &str) -> String {
    match context {
        Some(c) => format!("{c}.{local}"),
        None => local.to_string(),
    }
}

fn term_from_file(ft: FileTerm, context: Option<&str>) -> Term {
    let local = ft.id.clone().unwrap_or_else(|| slugify(&ft.name));
    let id = if local.contains('.') { local } else { term_id(context, &local) };
    Term {
        id,
        name: ft.name,
        context: context.map(String::from),
        kind: ft.kind,
        definition: ft.definition,
        aliases: ft.aliases,
        avoid: ft.avoid,
        aggregate: ft.aggregate,
        is_a: ft.is_a,
        relations: ft.relations,
        maps_to: ft.maps_to,
        implemented_by: ft.implemented_by,
    }
}

fn term_to_file(t: &Term) -> FileTerm {
    let derived = term_id(t.context.as_deref(), &slugify(&t.name));
    let local = match &t.context {
        Some(c) => {
            t.id.strip_prefix(&format!("{c}."))
                .map(String::from)
                .unwrap_or_else(|| t.id.clone())
        }
        None => t.id.clone(),
    };
    FileTerm {
        id: (t.id != derived).then_some(local),
        name: t.name.clone(),
        kind: t.kind,
        definition: t.definition.clone(),
        aliases: t.aliases.clone(),
        avoid: t.avoid.clone(),
        aggregate: t.aggregate.clone(),
        is_a: t.is_a.clone(),
        relations: t.relations.clone(),
        maps_to: t.maps_to.clone(),
        implemented_by: t.implemented_by.clone(),
    }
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    contexts: Vec<FileContext>,
    #[serde(rename = "contextMap", default, skip_serializing_if = "Vec::is_empty")]
    context_map: Vec<ContextRelation>,
    /// Terms that belong to no bounded context.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    terms: Vec<FileTerm>,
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
        icon: fe.icon,
        team: fe.team,
        status: fe.status,
        external: fe.external,
        tags: fe.tags,
        parent,
        context: fe.context,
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
            icon: e.icon.clone(),
            team: e.team.clone(),
            status: e.status,
            external: e.external,
            tags: e.tags.clone(),
            context: e.context.clone(),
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
    let mut contexts = vec![];
    let mut terms = vec![];
    for fc in fm.contexts {
        for ft in fc.terms {
            terms.push(term_from_file(ft, Some(&fc.id)));
        }
        contexts.push(BoundedContext {
            id: fc.id,
            name: fc.name,
            subdomain: fc.subdomain,
            description: fc.description,
            team: fc.team,
            namespace: fc.namespace,
        });
    }
    for ft in fm.terms {
        terms.push(term_from_file(ft, None));
    }
    let model = Model {
        name: fm.name,
        description: fm.description,
        elements,
        relationships,
        flows: fm.flows,
        namespace: fm.namespace,
        contexts,
        context_map: fm.context_map,
        terms,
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
        namespace: model.namespace.clone(),
        contexts: model
            .contexts
            .iter()
            .map(|c| FileContext {
                id: c.id.clone(),
                name: c.name.clone(),
                subdomain: c.subdomain,
                team: c.team.clone(),
                namespace: c.namespace.clone(),
                description: c.description.clone(),
                terms: model
                    .terms
                    .iter()
                    .filter(|t| t.context.as_deref() == Some(c.id.as_str()))
                    .map(term_to_file)
                    .collect(),
            })
            .collect(),
        context_map: model.context_map.clone(),
        terms: model.terms.iter().filter(|t| t.context.is_none()).map(term_to_file).collect(),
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
    fn domain_roundtrip() {
        let src = r#"
name: Shop
elements:
  - id: shop
    kind: system
    name: Shop
    context: sales
contexts:
  - id: sales
    name: Sales
    type: core
    terms:
      - name: Order
        kind: aggregate
        definition: A customer's request to buy products.
        aliases: [purchase]
        avoid: [basket]
        relations:
          - verb: contains
            to: sales.order-line
            cardinality: 1..*
      - name: Order Line
        kind: entity
        aggregate: sales.order
  - id: billing
    name: Billing
    terms:
      - id: customer
        name: Account Holder
        mapsTo: [glossary-customer]
contextMap:
  - upstream: sales
    downstream: billing
    patterns: [open-host-service, conformist]
terms:
  - name: Glossary Customer
    id: glossary-customer
"#;
        let m = parse_yaml(src).unwrap();
        assert_eq!(m.terms.len(), 4);
        assert_eq!(m.terms[0].id, "sales.order");
        assert_eq!(m.terms[2].id, "billing.customer");
        assert_eq!(m.element("shop").unwrap().context.as_deref(), Some("sales"));
        let out = to_yaml(&m);
        assert_eq!(parse_yaml(&out).unwrap(), m);
        assert!(out.contains("id: customer"));
        assert!(!out.contains("id: order\n"));
    }

    #[test]
    fn rejects_bad_nesting() {
        let bad = "name: x\nelements:\n  - id: c\n    kind: container\n    name: C\n";
        assert!(parse_yaml(bad).is_err());
    }
}
