//! Views are *queries* over the model, not hand-drawn pictures.
//!
//! * `landscape` — every person and software system;
//! * `context:<system>` — one system and everything it talks to;
//! * `containers:<system>` — the inside of a system;
//! * `components:<container>` — the inside of a container.
//!
//! Relationships are modelled once, at the most detailed level you know, and
//! **rolled up**: an edge between two components shows up as an edge between
//! their containers in a container view and between their systems in the
//! landscape. A view is therefore always consistent with every other view.

use crate::model::{Element, Interaction, Kind, Model, Status};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "focus", rename_all = "lowercase")]
pub enum ViewKind {
    Landscape,
    Context(String),
    Containers(String),
    Components(String),
}

impl ViewKind {
    pub fn parse(s: &str) -> Result<ViewKind, String> {
        let s = s.trim();
        if s.is_empty() || s == "landscape" {
            return Ok(ViewKind::Landscape);
        }
        let (k, f) = s
            .split_once(':')
            .ok_or_else(|| format!("invalid view `{s}` (expected landscape, context:<id>, containers:<id> or components:<id>)"))?;
        let f = f.to_string();
        match k {
            "context" => Ok(ViewKind::Context(f)),
            "containers" => Ok(ViewKind::Containers(f)),
            "components" => Ok(ViewKind::Components(f)),
            _ => Err(format!("unknown view kind `{k}`")),
        }
    }

    pub fn key(&self) -> String {
        match self {
            ViewKind::Landscape => "landscape".into(),
            ViewKind::Context(f) => format!("context:{f}"),
            ViewKind::Containers(f) => format!("containers:{f}"),
            ViewKind::Components(f) => format!("components:{f}"),
        }
    }

    /// The natural "drill into" view for an element.
    pub fn zoom_into(model: &Model, id: &str) -> Option<ViewKind> {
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
    /// As-is: hide proposed and removed.
    Current,
    /// To-be: hide deprecated and removed.
    Target,
}

impl Lens {
    pub fn shows(self, s: Status) -> bool {
        match self {
            Lens::All => s != Status::Removed,
            Lens::Current => matches!(s, Status::Existing | Status::Deprecated),
            Lens::Target => matches!(s, Status::Existing | Status::Proposed),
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewNode {
    #[serde(flatten)]
    pub element: Element,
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
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

pub fn compute(model: &Model, kind: &ViewKind, lens: Lens, flow: Option<&str>) -> Result<View, ViewError> {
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
        ViewKind::Containers(_) | ViewKind::Components(_) => {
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
                element: e.clone(),
                boundary,
                is_boundary,
                child_count,
                zoom,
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
        let shop = v.nodes.iter().find(|n| n.element.id == "shop").unwrap();
        assert_eq!(shop.zoom.as_deref(), Some("containers:shop"));
    }

    #[test]
    fn lens_hides_proposed() {
        let v = compute(&shop(), &ViewKind::Landscape, Lens::Current, None).unwrap();
        assert!(v.nodes.iter().all(|n| n.element.id != "mailer"));
        assert_eq!(v.edges.len(), 2);
    }

    #[test]
    fn container_view() {
        let v = compute(&shop(), &ViewKind::Containers("shop".into()), Lens::All, None).unwrap();
        let ids: Vec<&str> = v.nodes.iter().map(|n| n.element.id.as_str()).collect();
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
        let ids: Vec<&str> = v.nodes.iter().map(|n| n.element.id.as_str()).collect();
        // Path boundaries, components, then related neighbours.
        assert_eq!(&ids[..4], &["shop", "orders", "checkout", "repo"]);
        assert!(ids.contains(&"web") && ids.contains(&"db") && ids.contains(&"stripe"));
        assert!(!ids.contains(&"customer"));
        let web = v.nodes.iter().find(|n| n.element.id == "web").unwrap();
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
    fn deterministic() {
        let m = shop();
        let a = serde_json::to_string(&compute(&m, &ViewKind::Containers("shop".into()), Lens::All, None).unwrap()).unwrap();
        let b = serde_json::to_string(&compute(&m, &ViewKind::Containers("shop".into()), Lens::All, None).unwrap()).unwrap();
        assert_eq!(a, b);
    }
}
