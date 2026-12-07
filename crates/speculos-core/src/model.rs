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
    /// A logo: a technology name such as `python` (optionally `tech:python`) or
    /// an image URL. Without one, a logo is looked up from `technology`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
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
    /// The bounded context this element belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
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
            icon: None,
            team: None,
            status: Status::Existing,
            external: false,
            tags: vec![],
            parent: None,
            context: None,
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

// ---------------------------------------------------------------------------
// Domain-driven design
//
// Strategic design: bounded contexts with a subdomain type, and a context map
// of the relationships between them. Tactical design and the ubiquitous
// language: terms that live in a bounded context, each with a definition,
// accepted synonyms, words to avoid, a tactical kind (entity, value object,
// aggregate, domain event, ...) and associations to other terms. The same word
// may name different terms in different contexts; `mapsTo` records how they
// translate. The whole language exports to OWL, one ontology per context.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SubdomainType {
    /// Where the business differentiates itself.
    Core,
    /// Needed, specific to the business, not differentiating.
    #[default]
    Supporting,
    /// Solved problems: buy, reuse or keep simple.
    Generic,
}

impl SubdomainType {
    pub fn is_default(&self) -> bool {
        *self == SubdomainType::Supporting
    }
    pub fn as_str(self) -> &'static str {
        match self {
            SubdomainType::Core => "core",
            SubdomainType::Supporting => "supporting",
            SubdomainType::Generic => "generic",
        }
    }
}

impl std::str::FromStr for SubdomainType {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "core" | "core domain" => Ok(SubdomainType::Core),
            "supporting" | "support" => Ok(SubdomainType::Supporting),
            "generic" => Ok(SubdomainType::Generic),
            o => Err(format!("unknown subdomain type `{o}` (core, supporting, generic)")),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundedContext {
    pub id: String,
    pub name: String,
    #[serde(rename = "type", default, skip_serializing_if = "SubdomainType::is_default")]
    pub subdomain: SubdomainType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    /// IRI namespace of this context's ontology (default derived from the model namespace).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
}

/// Context-map patterns (Evans, Vernon).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ContextPattern {
    Partnership,
    SharedKernel,
    CustomerSupplier,
    Conformist,
    AnticorruptionLayer,
    OpenHostService,
    PublishedLanguage,
    SeparateWays,
}

impl ContextPattern {
    pub const ALL: [ContextPattern; 8] = [
        ContextPattern::Partnership,
        ContextPattern::SharedKernel,
        ContextPattern::CustomerSupplier,
        ContextPattern::Conformist,
        ContextPattern::AnticorruptionLayer,
        ContextPattern::OpenHostService,
        ContextPattern::PublishedLanguage,
        ContextPattern::SeparateWays,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            ContextPattern::Partnership => "partnership",
            ContextPattern::SharedKernel => "shared-kernel",
            ContextPattern::CustomerSupplier => "customer-supplier",
            ContextPattern::Conformist => "conformist",
            ContextPattern::AnticorruptionLayer => "anticorruption-layer",
            ContextPattern::OpenHostService => "open-host-service",
            ContextPattern::PublishedLanguage => "published-language",
            ContextPattern::SeparateWays => "separate-ways",
        }
    }
    /// Short tag used on context-map diagrams.
    pub fn abbreviation(self) -> &'static str {
        match self {
            ContextPattern::Partnership => "P",
            ContextPattern::SharedKernel => "SK",
            ContextPattern::CustomerSupplier => "C/S",
            ContextPattern::Conformist => "CF",
            ContextPattern::AnticorruptionLayer => "ACL",
            ContextPattern::OpenHostService => "OHS",
            ContextPattern::PublishedLanguage => "PL",
            ContextPattern::SeparateWays => "SW",
        }
    }
    /// Symmetric patterns have no upstream/downstream.
    pub fn symmetric(self) -> bool {
        matches!(
            self,
            ContextPattern::Partnership | ContextPattern::SharedKernel | ContextPattern::SeparateWays
        )
    }
    pub fn label(self) -> String {
        if self == ContextPattern::CustomerSupplier {
            return "Customer/supplier".into();
        }
        let s = self.as_str().replace('-', " ");
        let mut c = s.chars();
        c.next()
            .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
            .unwrap_or_default()
    }
}

impl std::str::FromStr for ContextPattern {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let n: String = s.trim().to_ascii_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        Ok(match n.as_str() {
            "partnership" | "p" => ContextPattern::Partnership,
            "sharedkernel" | "sk" => ContextPattern::SharedKernel,
            "customersupplier" | "cs" | "upstreamdownstream" => ContextPattern::CustomerSupplier,
            "conformist" | "cf" => ContextPattern::Conformist,
            "anticorruptionlayer" | "acl" | "anticorruption" => ContextPattern::AnticorruptionLayer,
            "openhostservice" | "ohs" | "openhost" => ContextPattern::OpenHostService,
            "publishedlanguage" | "pl" => ContextPattern::PublishedLanguage,
            "separateways" | "sw" => ContextPattern::SeparateWays,
            _ => {
                return Err(format!(
                    "unknown context-map pattern `{s}` (one of {})",
                    ContextPattern::ALL.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(", ")
                ))
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextRelation {
    /// The context whose model the other depends on (for symmetric patterns: either side).
    pub upstream: String,
    pub downstream: String,
    /// One or more patterns, e.g. `[open-host-service, published-language]` upstream
    /// with `conformist` downstream. Pattern roles follow the usual notation.
    pub patterns: Vec<ContextPattern>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Tactical kind of a term.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum TermKind {
    #[default]
    Concept,
    Entity,
    ValueObject,
    Aggregate,
    DomainEvent,
    Command,
    Policy,
    Service,
    ReadModel,
    Role,
}

impl TermKind {
    pub const ALL: [TermKind; 10] = [
        TermKind::Concept,
        TermKind::Entity,
        TermKind::ValueObject,
        TermKind::Aggregate,
        TermKind::DomainEvent,
        TermKind::Command,
        TermKind::Policy,
        TermKind::Service,
        TermKind::ReadModel,
        TermKind::Role,
    ];
    pub fn is_default(&self) -> bool {
        *self == TermKind::Concept
    }
    pub fn as_str(self) -> &'static str {
        match self {
            TermKind::Concept => "concept",
            TermKind::Entity => "entity",
            TermKind::ValueObject => "value-object",
            TermKind::Aggregate => "aggregate",
            TermKind::DomainEvent => "domain-event",
            TermKind::Command => "command",
            TermKind::Policy => "policy",
            TermKind::Service => "service",
            TermKind::ReadModel => "read-model",
            TermKind::Role => "role",
        }
    }
    /// Class in the speculos vocabulary (`spec:Aggregate`, ...).
    pub fn owl_class(self) -> &'static str {
        match self {
            TermKind::Concept => "DomainConcept",
            TermKind::Entity => "Entity",
            TermKind::ValueObject => "ValueObject",
            TermKind::Aggregate => "Aggregate",
            TermKind::DomainEvent => "DomainEvent",
            TermKind::Command => "Command",
            TermKind::Policy => "Policy",
            TermKind::Service => "DomainService",
            TermKind::ReadModel => "ReadModel",
            TermKind::Role => "Role",
        }
    }
}

impl std::str::FromStr for TermKind {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let n: String = s.trim().to_ascii_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        Ok(match n.as_str() {
            "concept" | "term" | "domainconcept" => TermKind::Concept,
            "entity" => TermKind::Entity,
            "valueobject" | "value" | "vo" => TermKind::ValueObject,
            "aggregate" | "aggregateroot" => TermKind::Aggregate,
            "domainevent" | "event" => TermKind::DomainEvent,
            "command" => TermKind::Command,
            "policy" | "rule" | "businessrule" => TermKind::Policy,
            "service" | "domainservice" => TermKind::Service,
            "readmodel" | "view" | "projection" => TermKind::ReadModel,
            "role" | "actor" => TermKind::Role,
            _ => return Err(format!("unknown term kind `{s}`")),
        })
    }
}

/// An association between two terms ("an Order *contains* 1..* Order Lines").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TermRelation {
    pub verb: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cardinality: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Term {
    /// `<context>.<slug>` when the term lives in a context, otherwise `<slug>`.
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    #[serde(default, skip_serializing_if = "TermKind::is_default")]
    pub kind: TermKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub definition: Option<String>,
    /// Accepted synonyms.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// Words the team agreed not to use for this concept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub avoid: Vec<String>,
    /// The aggregate this term belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<String>,
    /// Generalisation: this term is a kind of another term.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_a: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relations: Vec<TermRelation>,
    /// Corresponding terms in other bounded contexts (translations on the context map).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub maps_to: Vec<String>,
    /// Elements (containers, components) that implement this concept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub implemented_by: Vec<String>,
}

impl Term {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Term {
            id: id.into(),
            name: name.into(),
            context: None,
            kind: TermKind::Concept,
            definition: None,
            aliases: vec![],
            avoid: vec![],
            aggregate: None,
            is_a: None,
            relations: vec![],
            maps_to: vec![],
            implemented_by: vec![],
        }
    }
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
    /// IRI base for the OWL export (default `urn:speculos:<model-slug>:`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub namespace: Option<String>,
    /// Bounded contexts (strategic design).
    #[serde(default)]
    pub contexts: Vec<BoundedContext>,
    /// Relationships between bounded contexts.
    #[serde(default)]
    pub context_map: Vec<ContextRelation>,
    /// The ubiquitous language: terms, each in a bounded context.
    #[serde(default)]
    pub terms: Vec<Term>,
}

impl Model {
    pub fn new(name: impl Into<String>) -> Self {
        Model {
            name: name.into(),
            ..Default::default()
        }
    }

    pub fn context(&self, id: &str) -> Option<&BoundedContext> {
        self.contexts.iter().find(|c| c.id == id)
    }

    pub fn term(&self, id: &str) -> Option<&Term> {
        self.terms.iter().find(|t| t.id == id)
    }

    pub fn term_mut(&mut self, id: &str) -> Option<&mut Term> {
        self.terms.iter_mut().find(|t| t.id == id)
    }

    /// IRI base: the model namespace, ending in `:`, `/` or `#`.
    pub fn namespace_base(&self) -> String {
        let ns = self
            .namespace
            .clone()
            .unwrap_or_else(|| format!("urn:speculos:{}:", slugify(&self.name)));
        if ns.ends_with([':', '/', '#']) {
            ns
        } else {
            format!("{ns}/")
        }
    }

    /// Namespace of a bounded context's ontology.
    pub fn context_namespace(&self, id: &str) -> String {
        match self.context(id).and_then(|c| c.namespace.clone()) {
            Some(ns) => ns,
            None => format!("{}{}#", self.namespace_base(), id),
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
