//! The speculos metamodel.
//!
//! C4 gives four levels of abstraction (person / software system, container,
//! component). Speculos keeps those levels but makes every element and
//! relationship *typed*, so diagrams can be derived, checked and styled
//! consistently instead of drawn by hand:
//!
//! * **archetypes** refine a level (a container is a `service`, `database`,
//!   `queue`, `webapp`, ...), which drives shape and icon;
//! * **status** (`existing`, `proposed`, `deprecated`, `removed`) lets the same
//!   model show the as-is and the to-be architecture;
//! * **team** records ownership;
//! * **interaction** on relationships distinguishes synchronous calls,
//!   asynchronous messaging and plain data flow;
//! * **flows** are ordered walks over relationships (dynamic views).
//!
//! In memory the model is flat (every element knows its `parent`). On disk it
//! is nested, which reads much better in code review.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Person,
    System,
    Container,
    Component,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Person, Kind::System, Kind::Container, Kind::Component];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Person => "person",
            Kind::System => "system",
            Kind::Container => "container",
            Kind::Component => "component",
        }
    }

    /// The kind an element of this kind must be nested in (`None` = top level).
    pub fn parent_kind(self) -> Option<Kind> {
        match self {
            Kind::Person | Kind::System => None,
            Kind::Container => Some(Kind::System),
            Kind::Component => Some(Kind::Container),
        }
    }

    /// Archetypes known for this kind. Unknown archetypes are allowed but
    /// reported by the linter, so the vocabulary stays small and shared.
    pub fn archetypes(self) -> &'static [&'static str] {
        match self {
            Kind::Person => &["person", "team", "role"],
            Kind::System => &["system"],
            Kind::Container => &[
                "service", "webapp", "mobile", "desktop", "cli", "database", "cache", "queue", "topic", "storage", "function", "gateway",
                "batch", "file", "library",
            ],
            Kind::Component => &[
                "component",
                "module",
                "controller",
                "repository",
                "worker",
                "ui",
                "adapter",
                "store",
            ],
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for Kind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "person" | "user" | "actor" => Ok(Kind::Person),
            "system" | "softwaresystem" | "software-system" => Ok(Kind::System),
            "container" => Ok(Kind::Container),
            "component" => Ok(Kind::Component),
            other => Err(format!("unknown kind `{other}` (expected person, system, container or component)")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Existing,
    Proposed,
    Deprecated,
    Removed,
}

impl Status {
    pub fn is_default(&self) -> bool {
        *self == Status::Existing
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Existing => "existing",
            Status::Proposed => "proposed",
            Status::Deprecated => "deprecated",
            Status::Removed => "removed",
        }
    }
}

impl std::str::FromStr for Status {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "existing" | "current" | "live" => Ok(Status::Existing),
            "proposed" | "planned" | "new" | "future" => Ok(Status::Proposed),
            "deprecated" | "legacy" => Ok(Status::Deprecated),
            "removed" | "decommissioned" => Ok(Status::Removed),
            other => Err(format!("unknown status `{other}`")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Interaction {
    /// Request/response (HTTP, gRPC, function call, SQL query ...).
    #[default]
    Sync,
    /// Fire-and-forget messaging (events, queues, pub/sub).
    Async,
    /// Data moves without a request (replication, batch export, file drop).
    Data,
}

impl Interaction {
    pub fn is_default(&self) -> bool {
        *self == Interaction::Sync
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Interaction::Sync => "sync",
            Interaction::Async => "async",
            Interaction::Data => "data",
        }
    }
}

impl std::str::FromStr for Interaction {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "sync" | "synchronous" | "request" => Ok(Interaction::Sync),
            "async" | "asynchronous" | "event" | "message" => Ok(Interaction::Async),
            "data" | "dataflow" | "data-flow" => Ok(Interaction::Data),
            other => Err(format!("unknown interaction `{other}` (expected sync, async or data)")),
        }
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub archetype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub technology: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    #[serde(default, skip_serializing_if = "Status::is_default")]
    pub status: Status,
    #[serde(default, skip_serializing_if = "is_false")]
    pub external: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
}

impl Element {
    pub fn new(id: impl Into<String>, kind: Kind, name: impl Into<String>) -> Self {
        Element {
            id: id.into(),
            kind,
            name: name.into(),
            archetype: None,
            description: None,
            technology: None,
            team: None,
            status: Status::Existing,
            external: false,
            tags: vec![],
            parent: None,
        }
    }

    /// Archetype, falling back to the kind's default.
    pub fn archetype_or_default(&self) -> &str {
        match &self.archetype {
            Some(a) => a,
            None => match self.kind {
                Kind::Person => "person",
                Kind::System => "system",
                Kind::Container => "service",
                Kind::Component => "component",
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Relationship {
    pub id: String,
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub technology: Option<String>,
    #[serde(default, skip_serializing_if = "Interaction::is_default")]
    pub interaction: Interaction,
    #[serde(default, skip_serializing_if = "Status::is_default")]
    pub status: Status,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlowStep {
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Flow {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub steps: Vec<FlowStep>,
}

/// The whole architecture model, flat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Model {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub elements: Vec<Element>,
    #[serde(default)]
    pub relationships: Vec<Relationship>,
    #[serde(default)]
    pub flows: Vec<Flow>,
}

impl Model {
    pub fn new(name: impl Into<String>) -> Self {
        Model {
            name: name.into(),
            ..Default::default()
        }
    }

    pub fn element(&self, id: &str) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }

    pub fn element_mut(&mut self, id: &str) -> Option<&mut Element> {
        self.elements.iter_mut().find(|e| e.id == id)
    }

    pub fn relationship(&self, id: &str) -> Option<&Relationship> {
        self.relationships.iter().find(|r| r.id == id)
    }

    pub fn children<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.elements.iter().filter(move |e| e.parent.as_deref() == Some(id))
    }

    pub fn top_level(&self) -> impl Iterator<Item = &Element> {
        self.elements.iter().filter(|e| e.parent.is_none())
    }

    /// Ancestors from the root down to (and including) `id`.
    pub fn path(&self, id: &str) -> Vec<String> {
        let mut out = vec![];
        let mut cur = Some(id.to_string());
        let mut guard = 0;
        while let Some(c) = cur {
            guard += 1;
            if guard > 64 {
                break;
            }
            let parent = self.element(&c).and_then(|e| e.parent.clone());
            out.push(c);
            cur = parent;
        }
        out.reverse();
        out
    }

    pub fn is_ancestor_or_self(&self, ancestor: &str, id: &str) -> bool {
        self.path(id).iter().any(|p| p == ancestor)
    }

    /// All descendants of `id` (not including `id`), depth first.
    pub fn descendants(&self, id: &str) -> Vec<String> {
        let mut out = vec![];
        let mut stack: Vec<String> = self.children(id).map(|e| e.id.clone()).collect();
        stack.reverse();
        while let Some(c) = stack.pop() {
            let mut kids: Vec<String> = self.children(&c).map(|e| e.id.clone()).collect();
            kids.reverse();
            out.push(c);
            stack.extend(kids);
        }
        out
    }

    pub fn index(&self) -> HashMap<&str, &Element> {
        self.elements.iter().map(|e| (e.id.as_str(), e)).collect()
    }

    pub fn display_name(&self, id: &str) -> String {
        self.element(id).map(|e| e.name.clone()).unwrap_or_else(|| id.to_string())
    }
}

/// Turn a display name into an identifier: `Order Service` -> `order-service`.
pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in name.chars() {
        if ch.is_alphanumeric() {
            for l in ch.to_lowercase() {
                out.push(l);
            }
            dash = false;
        } else if !out.is_empty() && !dash {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "element".into()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slugify("Order Service"), "order-service");
        assert_eq!(slugify("  Web/App (v2) "), "web-app-v2");
        assert_eq!(slugify("!!!"), "element");
    }

    #[test]
    fn paths_and_descendants() {
        let mut m = Model::new("t");
        m.elements.push(Element::new("s", Kind::System, "S"));
        let mut c = Element::new("c", Kind::Container, "C");
        c.parent = Some("s".into());
        m.elements.push(c);
        let mut k = Element::new("k", Kind::Component, "K");
        k.parent = Some("c".into());
        m.elements.push(k);
        assert_eq!(m.path("k"), vec!["s", "c", "k"]);
        assert_eq!(m.descendants("s"), vec!["c", "k"]);
        assert!(m.is_ancestor_or_self("s", "k"));
        assert!(!m.is_ancestor_or_self("k", "s"));
    }
}
