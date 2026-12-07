//! Views are *queries* over the model, not hand-drawn pictures.
//!
//! * `landscape` — every person and software system;
//! * `context:<system>` — one system and everything it talks to;
//! * `containers:<system>` — the inside of a system;
//! * `components:<container>` — the inside of a container;
//! * `contextmap` — bounded contexts and how they relate (strategic DDD);
//! * `domain:<context>` — the ubiquitous language of one bounded context.
//!
//! Relationships are modelled once, at the most detailed level you know, and
//! **rolled up**: an edge between two components shows up as an edge between
//! their containers in a container view and between their systems in the
//! landscape. A view is therefore always consistent with every other view.

use crate::model::{BoundedContext, ContextPattern, Element, Interaction, Kind, Model, Status, SubdomainType, Term};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "focus", rename_all = "lowercase")]
pub enum ViewKind {
    Landscape,
    Context(String),
    Containers(String),
    Components(String),
    #[serde(rename = "contextmap")]
    ContextMap,
    Domain(String),
}

impl ViewKind {
    pub fn parse(s: &str) -> Result<ViewKind, String> {
        let s = s.trim();
        if s.is_empty() || s == "landscape" {
            return Ok(ViewKind::Landscape);
        }
        if matches!(s, "contextmap" | "context-map" | "contexts") {
            return Ok(ViewKind::ContextMap);
        }
        let (k, f) = s.split_once(':').ok_or_else(|| {
            format!(
                "invalid view `{s}` (expected landscape, context:<id>, containers:<id>, components:<id>, contextmap or domain:<context>)"
            )
        })?;
        let f = f.to_string();
        match k {
            "context" => Ok(ViewKind::Context(f)),
            "containers" => Ok(ViewKind::Containers(f)),
            "components" => Ok(ViewKind::Components(f)),
            "domain" | "language" => Ok(ViewKind::Domain(f)),
            _ => Err(format!("unknown view kind `{k}`")),
        }
    }

    pub fn key(&self) -> String {
        match self {
            ViewKind::Landscape => "landscape".into(),
            ViewKind::Context(f) => format!("context:{f}"),
            ViewKind::Containers(f) => format!("containers:{f}"),
            ViewKind::Components(f) => format!("components:{f}"),
            ViewKind::ContextMap => "contextmap".into(),
            ViewKind::Domain(f) => format!("domain:{f}"),
        }
    }

    /// The natural "drill into" view for an element.
    pub fn zoom_into(model: &Model, id: &str) -> Option<ViewKind> {
        if model.context(id).is_some() {
            return Some(ViewKind::Domain(id.into()));
        }
        let e = model.element(id)?;
        match e.kind {
            Kind::System => Some(ViewKind::Containers(id.into())),
            Kind::Container => Some(ViewKind::Components(id.into())),
            Kind::Component => e.parent.clone().map(ViewKind::Components),
            Kind::Person => Some(ViewKind::Landscape),
        }
    }

    /// One level up.
    pub fn zoom_out(&self, model: &Model) -> ViewKind {
        match self {
            ViewKind::Components(c) => match model.element(c).and_then(|e| e.parent.clone()) {
                Some(s) => ViewKind::Containers(s),
                None => ViewKind::Landscape,
            },
            ViewKind::Domain(_) => ViewKind::ContextMap,
            _ => ViewKind::Landscape,
        }
    }
}

/// Which lifecycle states to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Lens {
    /// Everything except removed elements, styled by status.
    #[default]
    All,
    /// As-is: hide proposed and removed. Deprecated elements are drawn as
    /// existing: they are still live today.
    Current,
    /// To-be: hide removed. Deprecated elements stay visible, styled as
    /// being phased out.
    Target,
}

impl Lens {
    pub fn shows(self, s: Status) -> bool {
        match self {
            Lens::All => s != Status::Removed,
            Lens::Current => matches!(s, Status::Existing | Status::Deprecated),
            Lens::Target => matches!(s, Status::Existing | Status::Proposed | Status::Deprecated),
        }
    }
    pub fn parse(s: &str) -> Result<Lens, String> {
        match s {
            "" | "all" => Ok(Lens::All),
            "current" | "as-is" | "asis" => Ok(Lens::Current),
            "target" | "to-be" | "tobe" => Ok(Lens::Target),
            _ => Err(format!("unknown lens `{s}` (all, current, target)")),
        }
    }
}

/// A node of a view: an element, a bounded context, a term, or a boundary
/// drawn around other nodes. Element-shaped so that every view renders alike.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewNode {
    pub id: String,
    /// person, system, container, component, context, term, aggregate (boundary)
    pub kind: String,
    pub name: String,
    /// Archetype for elements, subdomain type for contexts, tactical kind for terms.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub archetype: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub technology: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    #[serde(default)]
    pub status: Status,
    #[serde(default)]
    pub external: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// Bounded context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub avoid: Vec<String>,
    /// The boundary this node is drawn inside (`None` = top level of the view).
    pub boundary: Option<String>,
    /// True when the node is drawn as an open boundary around other nodes.
    pub is_boundary: bool,
    /// Number of children, i.e. whether it can be zoomed into.
    pub child_count: usize,
    /// The view to open when the node is zoomed into.
    pub zoom: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewEdge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub technology: Option<String>,
    pub interaction: Interaction,
    pub status: Status,
    /// Model relationships this edge stands for (more than one when rolled up).
    pub relationships: Vec<String>,
    /// True when at least one underlying relationship is between descendants.
    pub derived: bool,
    /// relationship, association, is-a, translation, context-map
    #[serde(default = "default_edge_kind")]
    pub edge_kind: String,
    /// Context-map patterns drawn at the upstream end (OHS, PL, SK, ...).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub upstream: Vec<String>,
    /// Context-map patterns drawn at the downstream end (CF, ACL, ...).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub downstream: Vec<String>,
}

fn default_edge_kind() -> String {
    "relationship".into()
}

impl ViewNode {
    pub fn from_element(e: &Element) -> ViewNode {
        ViewNode {
            id: e.id.clone(),
            kind: e.kind.as_str().into(),
            name: e.name.clone(),
            archetype: e.archetype.clone(),
            description: e.description.clone(),
            technology: e.technology.clone(),
            icon: e.icon.clone(),
            team: e.team.clone(),
            status: e.status,
            external: e.external,
            tags: e.tags.clone(),
            parent: e.parent.clone(),
            context: e.context.clone(),
            aliases: vec![],
            avoid: vec![],
            boundary: None,
            is_boundary: false,
            child_count: 0,
            zoom: None,
        }
    }

    /// Archetype, falling back to the kind's default.
    pub fn archetype_or_default(&self) -> &str {
        match (&self.archetype, self.kind.as_str()) {
            (Some(a), _) => a,
            (None, "container") => "service",
            (None, k) => k,
        }
    }
}

impl ViewEdge {
    fn simple(id: String, from: &str, to: &str, kind: &str, label: Option<String>) -> ViewEdge {
        ViewEdge {
            id,
            from: from.into(),
            to: to.into(),
            label,
            technology: None,
            interaction: Interaction::Sync,
            status: Status::Existing,
            relationships: vec![],
            derived: false,
            edge_kind: kind.into(),
            upstream: vec![],
            downstream: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Crumb {
    pub view: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowHighlight {
    pub index: usize,
    pub edge: Option<String>,
    pub from: String,
    pub to: String,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub lens: Lens,
    pub nodes: Vec<ViewNode>,
    pub edges: Vec<ViewEdge>,
    pub breadcrumbs: Vec<Crumb>,
    pub parent_view: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flow: Option<Vec<FlowHighlight>>,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ViewError {
    #[error("unknown element `{0}`")]
    Unknown(String),
    #[error("`{0}` is a {1}; this view needs a {2}")]
    WrongKind(String, Kind, Kind),
    #[error("unknown bounded context `{0}`")]
    UnknownContext(String),
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

pub fn compute(model: &Model, kind: &ViewKind, lens: Lens, flow: Option<&str>) -> Result<View, ViewError> {
    let mut v = match kind {
        ViewKind::ContextMap => context_map(model, lens),
        ViewKind::Domain(c) => domain(model, c, lens)?,
        _ => compute_c4(model, kind, lens, flow)?,
    };
    // As-is shows today's landscape: what is deprecated is still live.
    if lens == Lens::Current {
        let live = |s: &mut Status| {
            if *s == Status::Deprecated {
                *s = Status::Existing;
            }
        };
        v.nodes.iter_mut().for_each(|n| live(&mut n.status));
        v.edges.iter_mut().for_each(|e| live(&mut e.status));
    }
    Ok(v)
}

fn compute_c4(model: &Model, kind: &ViewKind, lens: Lens, flow: Option<&str>) -> Result<View, ViewError> {
    let idx = model.index();
    let visible_el = |id: &str| -> bool {
        // An element is visible if it and all its ancestors pass the lens.
        model
            .path(id)
            .iter()
            .all(|p| idx.get(p.as_str()).map(|e| lens.shows(e.status)).unwrap_or(false))
    };
    let need = |id: &String, want: Kind| -> Result<(), ViewError> {
        let e = idx.get(id.as_str()).ok_or_else(|| ViewError::Unknown(id.clone()))?;
        if e.kind != want {
            return Err(ViewError::WrongKind(id.clone(), e.kind, want));
        }
        Ok(())
    };

    // `path`: expanded elements, drawn as nested boundaries.
    let (path, focus): (Vec<String>, Option<String>) = match kind {
        ViewKind::Landscape => (vec![], None),
        ViewKind::Context(s) => {
            need(s, Kind::System)?;
            (vec![], Some(s.clone()))
        }
        ViewKind::Containers(s) => {
            need(s, Kind::System)?;
            (vec![s.clone()], Some(s.clone()))
        }
        ViewKind::Components(c) => {
            need(c, Kind::Container)?;
            (model.path(c), Some(c.clone()))
        }
        _ => unreachable!(),
    };
    let path_set: HashSet<&str> = path.iter().map(String::as_str).collect();

    // Representative of an element in this view: the child of the deepest
    // expanded ancestor on the way to it, or its top-level ancestor.
    let rep = |id: &str| -> Option<String> {
        let p = model.path(id);
        let deepest = p.iter().rposition(|a| path_set.contains(a.as_str()));
        let r = match deepest {
            None => p.first().cloned(),
            Some(i) if i + 1 == p.len() => Some(p[i].clone()),
            Some(i) => Some(p[i + 1].clone()),
        };
        r.filter(|r| visible_el(r))
    };
    let inside_focus = |id: &str| -> bool {
        match (&focus, kind) {
            (Some(f), ViewKind::Containers(_) | ViewKind::Components(_)) => model.is_ancestor_or_self(f, id),
            _ => false,
        }
    };

    // Roll up relationships.
    let mut shown: Vec<String> = vec![];
    let mut shown_set: HashSet<String> = HashSet::new();
    let mut add = |id: String, shown: &mut Vec<String>| {
        if shown_set.insert(id.clone()) {
            shown.push(id);
        }
    };
    match kind {
        ViewKind::Landscape => {
            for e in model.top_level() {
                if visible_el(&e.id) {
                    add(e.id.clone(), &mut shown);
                }
            }
        }
        ViewKind::Context(s) => add(s.clone(), &mut shown),
        _ => {
            for p in &path {
                add(p.clone(), &mut shown);
            }
            for c in model.children(focus.as_deref().unwrap()) {
                if visible_el(&c.id) {
                    add(c.id.clone(), &mut shown);
                }
            }
        }
    }

    // (from, to) -> edge accumulator, ordered for determinism.
    let mut acc: BTreeMap<(String, String), ViewEdge> = BTreeMap::new();
    let mut order: Vec<(String, String)> = vec![];
    for r in &model.relationships {
        if !lens.shows(r.status) {
            continue;
        }
        let (Some(a), Some(b)) = (rep(&r.from), rep(&r.to)) else { continue };
        if a == b || model.is_ancestor_or_self(&a, &b) || model.is_ancestor_or_self(&b, &a) {
            continue;
        }
        let relevant = match kind {
            ViewKind::Landscape => true,
            ViewKind::Context(s) => a == *s || b == *s,
            _ => inside_focus(&a) || inside_focus(&b),
        };
        if !relevant {
            continue;
        }
        add(a.clone(), &mut shown);
        add(b.clone(), &mut shown);
        let derived = a != r.from || b != r.to;
        let key = (a.clone(), b.clone());
        match acc.get_mut(&key) {
            Some(e) => {
                e.relationships.push(r.id.clone());
                e.derived |= derived;
                if e.technology != r.technology {
                    e.technology = match (&e.technology, &r.technology) {
                        (Some(x), Some(y)) if !x.split(", ").any(|t| t == y) => Some(format!("{x}, {y}")),
                        (None, y) => y.clone(),
                        (x, _) => x.clone(),
                    };
                }
                if e.label.is_none() {
                    e.label = r.label.clone();
                }
                // Mixed styles: show as synchronous if any underlying call is.
                if r.interaction == Interaction::Sync {
                    e.interaction = Interaction::Sync;
                }
                if r.status == Status::Existing {
                    e.status = Status::Existing;
                }
            }
            None => {
                order.push(key.clone());
                acc.insert(
                    key,
                    ViewEdge {
                        id: format!("{a}->{b}"),
                        from: a,
                        to: b,
                        label: r.label.clone(),
                        technology: r.technology.clone(),
                        interaction: r.interaction,
                        status: r.status,
                        relationships: vec![r.id.clone()],
                        derived,
                        edge_kind: default_edge_kind(),
                        upstream: vec![],
                        downstream: vec![],
                    },
                );
            }
        }
    }
    let mut edges: Vec<ViewEdge> = order.into_iter().map(|k| acc.remove(&k).unwrap()).collect();
    for e in &mut edges {
        let n = e.relationships.len();
        if n > 1 {
            let base = e.label.clone().unwrap_or_else(|| "Uses".into());
            e.label = Some(format!("{base} (+{} more)", n - 1));
        }
    }

    // Nodes, with boundary assignment.
    let nodes: Vec<ViewNode> = shown
        .iter()
        .filter_map(|id| idx.get(id.as_str()).copied())
        .map(|e| {
            let is_boundary = path_set.contains(e.id.as_str());
            let boundary = model.path(&e.id).into_iter().rev().skip(1).find(|a| path_set.contains(a.as_str()));
            let child_count = model.children(&e.id).filter(|c| lens.shows(c.status)).count();
            let zoom = if child_count > 0 && !is_boundary {
                ViewKind::zoom_into(model, &e.id).map(|v| v.key())
            } else {
                None
            };
            ViewNode {
                boundary,
                is_boundary,
                child_count,
                zoom,
                ..ViewNode::from_element(e)
            }
        })
        .collect();

    // Titles and breadcrumbs.
    let name = |id: &str| model.display_name(id);
    let mut breadcrumbs = vec![Crumb {
        view: "landscape".into(),
        label: "Landscape".into(),
    }];
    let (title, subtitle) = match kind {
        ViewKind::Landscape => (
            "System landscape".to_string(),
            format!("{} · {}", model.name, plural(nodes.len(), "element")),
        ),
        ViewKind::Context(s) => {
            breadcrumbs.push(Crumb {
                view: kind.key(),
                label: format!("{} context", name(s)),
            });
            (
                format!("{} — system context", name(s)),
                format!("{} around {}", plural(nodes.len() - 1, "neighbour"), name(s)),
            )
        }
        ViewKind::Containers(s) => {
            breadcrumbs.push(Crumb {
                view: kind.key(),
                label: name(s),
            });
            let n = nodes.iter().filter(|n| n.boundary.as_deref() == Some(s)).count();
            (format!("{} — containers", name(s)), plural(n, "container"))
        }
        ViewKind::Components(c) => {
            if let Some(s) = model.element(c).and_then(|e| e.parent.clone()) {
                breadcrumbs.push(Crumb {
                    view: ViewKind::Containers(s.clone()).key(),
                    label: name(&s),
                });
            }
            breadcrumbs.push(Crumb {
                view: kind.key(),
                label: name(c),
            });
            let n = nodes.iter().filter(|n| n.boundary.as_deref() == Some(c)).count();
            (format!("{} — components", name(c)), plural(n, "component"))
        }
        _ => unreachable!(),
    };

    let flow = flow.and_then(|fid| model.flows.iter().find(|f| f.id == fid)).map(|f| {
        f.steps
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let a = rep(&s.from).unwrap_or(s.from.clone());
                let b = rep(&s.to).unwrap_or(s.to.clone());
                let edge = edges
                    .iter()
                    .find(|e| (e.from == a && e.to == b) || (e.from == b && e.to == a))
                    .map(|e| e.id.clone());
                FlowHighlight {
                    index: i + 1,
                    edge,
                    from: a,
                    to: b,
                    label: s.label.clone(),
                }
            })
            .collect()
    });

    let parent_view = match kind {
        ViewKind::Landscape => None,
        k => Some(k.zoom_out(model).key()),
    };
    Ok(View {
        key: kind.key(),
        title,
        subtitle,
        lens,
        nodes,
        edges,
        breadcrumbs,
        parent_view,
        flow,
    })
}

/// All views that make sense for a model, in a stable order.
pub fn available_views(model: &Model) -> Vec<(String, String)> {
    let mut out = vec![("landscape".to_string(), "System landscape".to_string())];
    let mut kids: HashMap<&str, usize> = HashMap::new();
    for e in &model.elements {
        if let Some(p) = &e.parent {
            *kids.entry(p.as_str()).or_default() += 1;
        }
    }
    if !model.contexts.is_empty() {
        out.push((ViewKind::ContextMap.key(), "Context map".into()));
        for c in &model.contexts {
            out.push((ViewKind::Domain(c.id.clone()).key(), format!("{} — language", c.name)));
        }
    }
    for e in &model.elements {
        match e.kind {
            Kind::System if !e.external => {
                out.push((ViewKind::Context(e.id.clone()).key(), format!("{} — context", e.name)));
                if kids.contains_key(e.id.as_str()) {
                    out.push((ViewKind::Containers(e.id.clone()).key(), format!("{} — containers", e.name)));
                }
            }
            Kind::Container if kids.contains_key(e.id.as_str()) => {
                out.push((ViewKind::Components(e.id.clone()).key(), format!("{} — components", e.name)));
            }
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------------------
// domain views
// ---------------------------------------------------------------------------

fn domain_crumbs() -> Vec<Crumb> {
    vec![
        Crumb {
            view: "landscape".into(),
            label: "Landscape".into(),
        },
        Crumb {
            view: "contextmap".into(),
            label: "Context map".into(),
        },
    ]
}

fn context_node(model: &Model, c: &BoundedContext) -> ViewNode {
    let terms = model.terms.iter().filter(|t| t.context.as_deref() == Some(c.id.as_str())).count();
    let elements: Vec<&str> = model
        .elements
        .iter()
        .filter(|e| e.context.as_deref() == Some(c.id.as_str()))
        .map(|e| e.name.as_str())
        .collect();
    ViewNode {
        id: c.id.clone(),
        kind: "context".into(),
        name: c.name.clone(),
        archetype: Some(c.subdomain.as_str().into()),
        description: c.description.clone(),
        icon: None,
        technology: if elements.is_empty() { None } else { Some(elements.join(", ")) },
        team: c.team.clone(),
        status: Status::Existing,
        external: false,
        tags: vec![],
        parent: None,
        context: Some(c.id.clone()),
        aliases: vec![],
        avoid: vec![],
        boundary: None,
        is_boundary: false,
        child_count: terms,
        zoom: Some(ViewKind::Domain(c.id.clone()).key()),
    }
}

/// Bounded contexts and the relationships between them.
pub fn context_map(model: &Model, lens: Lens) -> View {
    let nodes: Vec<ViewNode> = model.contexts.iter().map(|c| context_node(model, c)).collect();
    let edges = model
        .context_map
        .iter()
        .map(|r| {
            let (mut up, mut down, mut mid) = (vec![], vec![], vec![]);
            for p in &r.patterns {
                match p {
                    ContextPattern::OpenHostService | ContextPattern::PublishedLanguage => up.push(p.abbreviation().to_string()),
                    ContextPattern::Conformist | ContextPattern::AnticorruptionLayer => down.push(p.abbreviation().to_string()),
                    _ => mid.push(p.label()),
                }
            }
            let symmetric = !r.patterns.is_empty() && r.patterns.iter().all(|p| p.symmetric());
            if !symmetric {
                up.insert(0, "U".into());
                down.insert(0, "D".into());
            }
            let label = match (mid.is_empty(), &r.description) {
                (false, _) => Some(mid.join(" · ")),
                (true, Some(d)) => Some(d.clone()),
                _ => None,
            };
            let mut e = ViewEdge::simple(
                format!("{}=>{}", r.upstream, r.downstream),
                &r.upstream,
                &r.downstream,
                "context-map",
                label,
            );
            e.technology = if mid.is_empty() { None } else { r.description.clone() };
            e.upstream = up;
            e.downstream = down;
            e
        })
        .collect();
    let core = model.contexts.iter().filter(|c| c.subdomain == SubdomainType::Core).count();
    View {
        key: ViewKind::ContextMap.key(),
        title: "Context map".into(),
        subtitle: format!(
            "{} · {} core · {} terms",
            plural(model.contexts.len(), "bounded context"),
            core,
            model.terms.len()
        ),
        lens,
        nodes,
        edges,
        breadcrumbs: domain_crumbs(),
        parent_view: Some("landscape".into()),
        flow: None,
    }
}

fn term_node(model: &Model, t: &Term, external: bool) -> ViewNode {
    let mut facts = vec![];
    if let Some(p) = t.is_a.as_deref().and_then(|p| model.term(p)) {
        facts.push(format!("a kind of {}", p.name));
    }
    ViewNode {
        id: t.id.clone(),
        kind: "term".into(),
        name: t.name.clone(),
        archetype: Some(t.kind.as_str().into()),
        description: t.definition.clone(),
        icon: None,
        technology: if external {
            t.context.as_deref().and_then(|c| model.context(c)).map(|c| c.name.clone())
        } else if facts.is_empty() {
            None
        } else {
            Some(facts.join(" · "))
        },
        team: None,
        status: Status::Existing,
        external,
        tags: t.implemented_by.clone(),
        parent: t.aggregate.clone(),
        context: t.context.clone(),
        aliases: t.aliases.clone(),
        avoid: t.avoid.clone(),
        boundary: None,
        is_boundary: false,
        child_count: 0,
        zoom: if external {
            t.context.clone().map(|c| ViewKind::Domain(c).key())
        } else {
            None
        },
    }
}

/// The ubiquitous language of one bounded context: its terms, grouped by
/// aggregate, with associations, generalisations and translations to the
/// terms of other contexts.
pub fn domain(model: &Model, ctx: &str, lens: Lens) -> Result<View, ViewError> {
    let c = model.context(ctx).ok_or_else(|| ViewError::UnknownContext(ctx.into()))?;
    let local: Vec<&Term> = model.terms.iter().filter(|t| t.context.as_deref() == Some(ctx)).collect();
    let local_ids: HashSet<&str> = local.iter().map(|t| t.id.as_str()).collect();
    // aggregates with members become boundaries around root and members
    let mut members: BTreeMap<&str, usize> = BTreeMap::new();
    for t in &local {
        if let Some(a) = t.aggregate.as_deref().filter(|a| local_ids.contains(a)) {
            *members.entry(a).or_default() += 1;
        }
    }
    let agg_box = |id: &str| format!("agg:{id}");
    let mut nodes = vec![];
    for t in &local {
        if members.contains_key(t.id.as_str()) {
            nodes.push(ViewNode {
                id: agg_box(&t.id),
                kind: "aggregate".into(),
                name: format!("{} aggregate", t.name),
                archetype: Some("aggregate".into()),
                is_boundary: true,
                child_count: members[t.id.as_str()] + 1,
                ..term_node(model, t, false)
            });
        }
    }
    for t in &local {
        let mut n = term_node(model, t, false);
        n.boundary = if members.contains_key(t.id.as_str()) {
            Some(agg_box(&t.id))
        } else {
            t.aggregate.as_deref().filter(|a| members.contains_key(a)).map(agg_box)
        };
        nodes.push(n);
    }
    let mut edges = vec![];
    let mut outside: Vec<String> = vec![];
    let see = |id: &str, outside: &mut Vec<String>| {
        if !local_ids.contains(id) && model.term(id).is_some() && !outside.iter().any(|o| o == id) {
            outside.push(id.to_string());
        }
    };
    for t in &local {
        for (i, r) in t.relations.iter().enumerate() {
            see(&r.to, &mut outside);
            let label = match &r.cardinality {
                Some(card) => format!("{} {card}", r.verb),
                None => r.verb.clone(),
            };
            edges.push(ViewEdge::simple(format!("{}~{i}", t.id), &t.id, &r.to, "association", Some(label)));
        }
        if let Some(p) = &t.is_a {
            see(p, &mut outside);
            edges.push(ViewEdge::simple(format!("{}^{p}", t.id), &t.id, p, "is-a", None));
        }
        for m in &t.maps_to {
            // one edge per pair inside the context
            if local_ids.contains(m.as_str()) && m.as_str() < t.id.as_str() {
                continue;
            }
            see(m, &mut outside);
            edges.push(ViewEdge::simple(
                format!("{}<>{m}", t.id),
                &t.id,
                m,
                "translation",
                Some("translates to".into()),
            ));
        }
    }
    // terms elsewhere that refer to ours
    for t in model.terms.iter().filter(|t| !local_ids.contains(t.id.as_str())) {
        for (i, r) in t.relations.iter().enumerate().filter(|(_, r)| local_ids.contains(r.to.as_str())) {
            see(&t.id, &mut outside);
            let label = r
                .cardinality
                .as_ref()
                .map(|c| format!("{} {c}", r.verb))
                .unwrap_or_else(|| r.verb.clone());
            edges.push(ViewEdge::simple(format!("{}~{i}", t.id), &t.id, &r.to, "association", Some(label)));
        }
    }
    for o in &outside {
        nodes.push(term_node(model, model.term(o).unwrap(), true));
    }
    let mut breadcrumbs = domain_crumbs();
    breadcrumbs.push(Crumb {
        view: ViewKind::Domain(ctx.into()).key(),
        label: c.name.clone(),
    });
    Ok(View {
        key: ViewKind::Domain(ctx.into()).key(),
        title: format!("{} — ubiquitous language", c.name),
        subtitle: format!("{} domain · {}", c.subdomain.as_str(), plural(local.len(), "term")),
        lens,
        nodes,
        edges,
        breadcrumbs,
        parent_view: Some(ViewKind::ContextMap.key()),
        flow: None,
    })
}

/// Group the nodes of a C4 view by bounded context: nodes that sit in the
/// same boundary and belong to a context are wrapped in a `ctx:<id>` boundary.
pub fn group_by_context(model: &Model, view: &mut View) {
    let mut added: Vec<ViewNode> = vec![];
    for n in view.nodes.iter_mut() {
        if n.is_boundary || n.kind == "person" {
            continue;
        }
        let Some(c) = n.context.clone().and_then(|c| model.context(&c).cloned()) else {
            continue;
        };
        let id = format!("ctx:{}:{}", n.boundary.as_deref().unwrap_or(""), c.id);
        if !added.iter().any(|a| a.id == id) {
            let mut b = context_node(model, &c);
            b.id = id.clone();
            b.is_boundary = true;
            b.boundary = n.boundary.clone();
            b.child_count = 0;
            b.technology = None;
            added.push(b);
        }
        added.iter_mut().find(|a| a.id == id).unwrap().child_count += 1;
        n.boundary = Some(id);
    }
    // boundaries first so that they precede their children
    let pos = view.nodes.iter().position(|n| !n.is_boundary).unwrap_or(view.nodes.len());
    for (i, b) in added.into_iter().enumerate() {
        view.nodes.insert(pos + i, b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{apply_all, parse_ops};

    fn shop() -> Model {
        let ops = parse_ops(
            r#"[
          {"op":"add","kind":"person","name":"Customer"},
          {"op":"add","kind":"system","name":"Shop"},
          {"op":"add","kind":"system","name":"Stripe","external":true},
          {"op":"add","kind":"system","name":"Mailer","status":"proposed"},
          {"op":"add","kind":"container","name":"Web","in":"shop","type":"webapp"},
          {"op":"add","kind":"container","name":"Orders","in":"shop"},
          {"op":"add","kind":"container","name":"DB","in":"shop","type":"database"},
          {"op":"add","kind":"component","name":"Checkout","in":"orders"},
          {"op":"add","kind":"component","name":"Repo","in":"orders"},
          {"op":"relate","from":"customer","to":"web","label":"Shops"},
          {"op":"relate","from":"web","to":"checkout","label":"Checks out","technology":"HTTPS"},
          {"op":"relate","from":"checkout","to":"repo","label":"Saves order"},
          {"op":"relate","from":"repo","to":"db","label":"SQL"},
          {"op":"relate","from":"checkout","to":"stripe","label":"Charges"},
          {"op":"relate","from":"orders","to":"mailer","label":"Sends mail","interaction":"async"},
          {"op":"flow","name":"Checkout","steps":[{"from":"customer","to":"web"},{"from":"web","to":"checkout"},{"from":"checkout","to":"stripe"}]}
        ]"#,
        )
        .unwrap();
        apply_all(&Model::new("Shop"), &ops).unwrap().0
    }

    fn edge_pairs(v: &View) -> Vec<(String, String)> {
        v.edges.iter().map(|e| (e.from.clone(), e.to.clone())).collect()
    }

    fn p(a: &str, b: &str) -> (String, String) {
        (a.into(), b.into())
    }

    #[test]
    fn landscape_rolls_up() {
        let v = compute(&shop(), &ViewKind::Landscape, Lens::All, None).unwrap();
        assert_eq!(v.nodes.len(), 4);
        assert_eq!(
            edge_pairs(&v),
            vec![p("customer", "shop"), p("shop", "stripe"), p("shop", "mailer")]
        );
        assert!(v.edges[0].derived);
        let shop = v.nodes.iter().find(|n| n.id == "shop").unwrap();
        assert_eq!(shop.zoom.as_deref(), Some("containers:shop"));
    }

    #[test]
    fn lens_hides_proposed() {
        let v = compute(&shop(), &ViewKind::Landscape, Lens::Current, None).unwrap();
        assert!(v.nodes.iter().all(|n| n.id != "mailer"));
        assert_eq!(v.edges.len(), 2);
    }

    #[test]
    fn deprecated_is_plain_as_is_and_marked_to_be() {
        let mut m = shop();
        m.elements.iter_mut().find(|e| e.id == "stripe").unwrap().status = Status::Deprecated;
        let st = |l| {
            compute(&m, &ViewKind::Landscape, l, None)
                .unwrap()
                .nodes
                .into_iter()
                .find(|n| n.id == "stripe")
                .map(|n| n.status)
        };
        assert_eq!(st(Lens::Current), Some(Status::Existing));
        assert_eq!(st(Lens::Target), Some(Status::Deprecated));
    }

    #[test]
    fn container_view() {
        let v = compute(&shop(), &ViewKind::Containers("shop".into()), Lens::All, None).unwrap();
        let ids: Vec<&str> = v.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, vec!["shop", "web", "orders", "db", "customer", "stripe", "mailer"]);
        assert!(v.nodes[0].is_boundary);
        assert_eq!(v.nodes[1].boundary.as_deref(), Some("shop"));
        assert_eq!(v.nodes[4].boundary, None);
        assert!(edge_pairs(&v).contains(&p("web", "orders")));
        assert!(edge_pairs(&v).contains(&p("orders", "db")));
        assert_eq!(v.breadcrumbs.len(), 2);
    }

    #[test]
    fn component_view() {
        let v = compute(&shop(), &ViewKind::Components("orders".into()), Lens::All, Some("checkout")).unwrap();
        let ids: Vec<&str> = v.nodes.iter().map(|n| n.id.as_str()).collect();
        // Path boundaries, components, then related neighbours.
        assert_eq!(&ids[..4], &["shop", "orders", "checkout", "repo"]);
        assert!(ids.contains(&"web") && ids.contains(&"db") && ids.contains(&"stripe"));
        assert!(!ids.contains(&"customer"));
        let web = v.nodes.iter().find(|n| n.id == "web").unwrap();
        assert_eq!(web.boundary.as_deref(), Some("shop"));
        // The orders->mailer relationship touches the boundary itself.
        assert!(edge_pairs(&v).contains(&p("orders", "mailer")));
        let flow = v.flow.unwrap();
        assert_eq!(flow[0].edge, None); // customer not in this view
        assert_eq!(flow[1].edge.as_deref(), Some("web->checkout"));
    }

    #[test]
    fn context_view() {
        let v = compute(&shop(), &ViewKind::Context("shop".into()), Lens::All, None).unwrap();
        assert_eq!(v.nodes.len(), 4);
        assert!(compute(&shop(), &ViewKind::Context("web".into()), Lens::All, None).is_err());
    }

    #[test]
    fn domain_views() {
        let ops = parse_ops(
            r#"[
          {"op":"context","name":"Sales","type":"core"},
          {"op":"context","name":"Billing"},
          {"op":"mapContexts","upstream":"sales","downstream":"billing","patterns":["open-host-service","conformist"]},
          {"op":"define","name":"Order","context":"sales","kind":"aggregate"},
          {"op":"define","name":"Order Line","context":"sales","kind":"entity","aggregate":"order"},
          {"op":"relateTerms","from":"order","verb":"contains","to":"order line","cardinality":"1..*"},
          {"op":"define","name":"Invoice","context":"billing","kind":"aggregate"},
          {"op":"relateTerms","from":"invoice","verb":"bills","to":"sales.order"},
          {"op":"update","target":"orders","set":{"context":"sales"}}
        ]"#,
        );
        let m = apply_all(&shop(), &ops.unwrap()).map_err(|(i, e)| format!("{i}: {e}")).unwrap().0;
        let cm = compute(&m, &ViewKind::ContextMap, Lens::All, None).unwrap();
        assert_eq!(cm.nodes.len(), 2);
        assert_eq!(cm.edges[0].upstream, vec!["U", "OHS"]);
        assert_eq!(cm.edges[0].downstream, vec!["D", "CF"]);
        let d = compute(&m, &ViewKind::parse("domain:sales").unwrap(), Lens::All, None).unwrap();
        let ids: Vec<&str> = d.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, vec!["agg:sales.order", "sales.order", "sales.order-line", "billing.invoice"]);
        assert_eq!(d.nodes[2].boundary.as_deref(), Some("agg:sales.order"));
        assert!(d.nodes[3].external);
        assert_eq!(d.edges.len(), 2);
        let mut v = compute(&m, &ViewKind::Containers("shop".into()), Lens::All, None).unwrap();
        group_by_context(&m, &mut v);
        let orders = v.nodes.iter().find(|n| n.id == "orders").unwrap();
        assert_eq!(orders.boundary.as_deref(), Some("ctx:shop:sales"));
        assert!(available_views(&m).iter().any(|(k, _)| k == "domain:billing"));
    }

    #[test]
    fn deterministic() {
        let m = shop();
        let a = serde_json::to_string(&compute(&m, &ViewKind::Containers("shop".into()), Lens::All, None).unwrap()).unwrap();
        let b = serde_json::to_string(&compute(&m, &ViewKind::Containers("shop".into()), Lens::All, None).unwrap()).unwrap();
        assert_eq!(a, b);
    }
}
