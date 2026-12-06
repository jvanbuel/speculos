//! Text renderings: an outline for humans and agents, and exports to other
//! diagram-as-code tools (Mermaid C4, Structurizr DSL).

use crate::model::{Element, Interaction, Kind, Model, Status, Term};
use crate::view::View;
use std::fmt::Write;

fn element_line(e: &Element) -> String {
    let mut s = format!("{} [{}", e.name, e.archetype_or_default());
    if e.kind == Kind::System && e.external {
        s += ", external";
    }
    if let Some(t) = &e.technology {
        s += &format!(": {t}");
    }
    s += "]";
    if e.status != Status::Existing {
        s += &format!(" <{}>", e.status.as_str());
    }
    if let Some(t) = &e.team {
        s += &format!(" @{t}");
    }
    if let Some(c) = &e.context {
        s += &format!(" {{{c}}}");
    }
    s += &format!("  #{}", e.id);
    if let Some(d) = &e.description {
        s += &format!("\n      {d}");
    }
    s
}

/// Compact, indented outline of the whole model. Designed to be read by an
/// agent before it proposes changes.
pub fn outline(model: &Model) -> String {
    let mut out = format!("# {}\n", model.name);
    if let Some(d) = &model.description {
        let _ = writeln!(out, "{d}");
    }
    out.push_str("\n## Elements\n");
    fn walk(model: &Model, out: &mut String, parent: Option<&str>, depth: usize) {
        for e in model.elements.iter().filter(|e| e.parent.as_deref() == parent) {
            let indent = "  ".repeat(depth);
            let line = element_line(e).replace("\n      ", &format!("\n{indent}      "));
            let _ = writeln!(out, "{indent}- {} {line}", e.kind.as_str());
            walk(model, out, Some(&e.id), depth + 1);
        }
    }
    walk(model, &mut out, None, 0);
    out.push_str("\n## Relationships\n");
    for r in &model.relationships {
        let arrow = match r.interaction {
            Interaction::Sync => "->",
            Interaction::Async => "~>",
            Interaction::Data => "=>",
        };
        let _ = write!(out, "- {} {arrow} {}", r.from, r.to);
        if let Some(l) = &r.label {
            let _ = write!(out, ": {l}");
        }
        if let Some(t) = &r.technology {
            let _ = write!(out, " [{t}]");
        }
        if r.status != Status::Existing {
            let _ = write!(out, " <{}>", r.status.as_str());
        }
        out.push('\n');
    }
    if !model.flows.is_empty() {
        out.push_str("\n## Flows\n");
        for f in &model.flows {
            let _ = writeln!(out, "- {} #{}", f.name, f.id);
            for (i, s) in f.steps.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "  {}. {} -> {}{}",
                    i + 1,
                    s.from,
                    s.to,
                    s.label.as_deref().map(|l| format!(": {l}")).unwrap_or_default()
                );
            }
        }
    }
    if !model.contexts.is_empty() || !model.terms.is_empty() {
        out.push_str("\n## Bounded contexts\n");
        for c in &model.contexts {
            let _ = write!(out, "- {} [{} domain]", c.name, c.subdomain.as_str());
            if let Some(t) = &c.team {
                let _ = write!(out, " @{t}");
            }
            let _ = writeln!(out, "  #{}", c.id);
            if let Some(d) = &c.description {
                let _ = writeln!(out, "      {d}");
            }
        }
        if !model.context_map.is_empty() {
            out.push_str("\n## Context map\n");
            for r in &model.context_map {
                let _ = write!(out, "- {} -> {}", r.upstream, r.downstream);
                if !r.patterns.is_empty() {
                    let _ = write!(out, " ({})", r.patterns.iter().map(|p| p.as_str()).collect::<Vec<_>>().join(", "));
                }
                if let Some(d) = &r.description {
                    let _ = write!(out, ": {d}");
                }
                out.push('\n');
            }
        }
        out.push_str("\n## Ubiquitous language\n");
        out.push_str(&glossary_body(model, None, true));
    }
    out
}

fn term_line(model: &Model, t: &Term, with_ids: bool) -> String {
    let mut s = format!("- {} ({})", t.name, t.kind.as_str().replace('-', " "));
    if with_ids {
        s += &format!("  #{}", t.id);
    }
    if let Some(d) = &t.definition {
        s += &format!("\n    {d}");
    }
    let name = |id: &str| -> String {
        match model.term(id) {
            Some(o) if o.context != t.context => format!("{} ({})", o.name, o.context.as_deref().unwrap_or("-")),
            Some(o) => o.name.clone(),
            None => id.to_string(),
        }
    };
    let mut facts = vec![];
    if !t.aliases.is_empty() {
        facts.push(format!("also: {}", t.aliases.join(", ")));
    }
    if !t.avoid.is_empty() {
        facts.push(format!("avoid: {}", t.avoid.join(", ")));
    }
    if let Some(a) = &t.aggregate {
        facts.push(format!("part of {}", name(a)));
    }
    if let Some(a) = &t.is_a {
        facts.push(format!("is a {}", name(a)));
    }
    for r in &t.relations {
        facts.push(format!(
            "{} {}{}",
            r.verb,
            r.cardinality.as_deref().map(|c| format!("{c} ")).unwrap_or_default(),
            name(&r.to)
        ));
    }
    if !t.maps_to.is_empty() {
        facts.push(format!(
            "translates to {}",
            t.maps_to.iter().map(|m| name(m)).collect::<Vec<_>>().join(", ")
        ));
    }
    if !t.implemented_by.is_empty() {
        facts.push(format!("implemented by {}", t.implemented_by.join(", ")));
    }
    for f in facts {
        s += &format!("\n    · {f}");
    }
    s
}

fn glossary_body(model: &Model, only: Option<&str>, with_ids: bool) -> String {
    let mut out = String::new();
    let mut groups: Vec<(Option<&str>, String)> = model.contexts.iter().map(|c| (Some(c.id.as_str()), c.name.clone())).collect();
    groups.push((None, "(no context)".into()));
    for (cid, cname) in groups {
        if only.is_some() && only != cid {
            continue;
        }
        let mut terms: Vec<&Term> = model.terms.iter().filter(|t| t.context.as_deref() == cid).collect();
        if terms.is_empty() {
            continue;
        }
        terms.sort_by_key(|t| t.name.to_lowercase());
        let _ = writeln!(out, "\n### {cname}");
        for t in terms {
            let _ = writeln!(out, "{}", term_line(model, t, with_ids));
        }
    }
    out
}

/// The ubiquitous language as a glossary, per bounded context.
pub fn glossary(model: &Model, context: Option<&str>) -> String {
    let mut out = format!("# Ubiquitous language of {}\n", model.name);
    out.push_str(&glossary_body(model, context, false));
    out
}

fn q(s: &str) -> String {
    s.replace('"', "'")
}

fn mermaid_id(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect()
}

/// Domain views as a Mermaid flowchart (Mermaid has no DDD diagram type).
fn mermaid_flowchart(view: &View) -> String {
    let mut out = format!("flowchart LR\n  %% {}\n", q(&view.title));
    fn emit(view: &View, out: &mut String, boundary: Option<&str>, depth: usize) {
        let pad = "  ".repeat(depth + 1);
        for n in view.nodes.iter().filter(|n| n.boundary.as_deref() == boundary) {
            let id = mermaid_id(&n.id);
            if n.is_boundary {
                let _ = writeln!(out, "{pad}subgraph {id}[\"{}\"]", q(&n.name));
                emit(view, out, Some(&n.id), depth + 1);
                let _ = writeln!(out, "{pad}end");
                continue;
            }
            let kind = n.archetype.as_deref().unwrap_or("").replace('-', " ");
            let label = if n.kind == "context" {
                format!("{}<br/><i>{kind} domain</i>", q(&n.name))
            } else {
                format!("{}<br/><i>{kind}</i>", q(&n.name))
            };
            let _ = writeln!(out, "{pad}{id}[\"{label}\"]");
            if n.kind == "term" {
                let _ = writeln!(
                    out,
                    "{pad}class {id} {}",
                    n.archetype.as_deref().unwrap_or("concept").replace('-', "_")
                );
            }
        }
    }
    emit(view, &mut out, None, 0);
    for e in &view.edges {
        let arrow = if e.edge_kind == "translation" { "-.-" } else { "-->" };
        let mut label = e
            .label
            .clone()
            .unwrap_or_else(|| if e.edge_kind == "is-a" { "is a".into() } else { String::new() });
        if !e.upstream.is_empty() || !e.downstream.is_empty() {
            label = format!("{} → {} {label}", e.upstream.join(","), e.downstream.join(","));
        }
        if label.trim().is_empty() {
            let _ = writeln!(out, "  {} {arrow} {}", mermaid_id(&e.from), mermaid_id(&e.to));
        } else {
            let _ = writeln!(
                out,
                "  {} {arrow}|\"{}\"| {}",
                mermaid_id(&e.from),
                q(label.trim()),
                mermaid_id(&e.to)
            );
        }
    }
    for (k, c) in [
        ("domain_event", "#ff9f43"),
        ("command", "#4aa3ff"),
        ("aggregate", "#ffd84d"),
        ("policy", "#c18cff"),
        ("read_model", "#5ee39a"),
        ("entity", "#ffc46b"),
        ("value_object", "#9be7c4"),
        ("role", "#fff3a0"),
        ("service", "#6fd6e8"),
        ("concept", "#cfd6e4"),
    ] {
        let _ = writeln!(out, "  classDef {k} fill:{c},color:#111,stroke:#0003");
    }
    out
}

/// Mermaid C4 diagram for a computed view.
pub fn mermaid(view: &View) -> String {
    let header = if view.key == "landscape" || view.key.starts_with("context:") {
        "C4Context"
    } else if view.key.starts_with("containers:") {
        "C4Container"
    } else {
        "C4Component"
    };
    if view.key == "contextmap" || view.key.starts_with("domain:") {
        return mermaid_flowchart(view);
    }
    let mut out = format!("{header}\n  title {}\n", q(&view.title));
    fn emit(view: &View, out: &mut String, boundary: Option<&str>, depth: usize) {
        for n in view.nodes.iter().filter(|n| n.boundary.as_deref() == boundary) {
            let e = n;
            let pad = "  ".repeat(depth + 1);
            let id = mermaid_id(&e.id);
            let d = q(e.description.as_deref().unwrap_or(""));
            let t = q(e.technology.as_deref().unwrap_or(""));
            if n.is_boundary {
                let kw = if e.kind == "system" {
                    "System_Boundary"
                } else {
                    "Container_Boundary"
                };
                let _ = writeln!(out, "{pad}{kw}({id}, \"{}\") {{", q(&e.name));
                emit(view, out, Some(&e.id), depth + 1);
                let _ = writeln!(out, "{pad}}}");
                continue;
            }
            let ext = if e.external { "_Ext" } else { "" };
            let line = match (e.kind.as_str(), e.archetype_or_default()) {
                ("person", _) => format!("Person{ext}({id}, \"{}\", \"{d}\")", q(&e.name)),
                ("system", _) => format!("System{ext}({id}, \"{}\", \"{d}\")", q(&e.name)),
                ("container", "database" | "cache" | "storage") => format!("ContainerDb({id}, \"{}\", \"{t}\", \"{d}\")", q(&e.name)),
                ("container", "queue" | "topic") => format!("ContainerQueue({id}, \"{}\", \"{t}\", \"{d}\")", q(&e.name)),
                ("component", _) => format!("Component({id}, \"{}\", \"{t}\", \"{d}\")", q(&e.name)),
                _ => format!("Container({id}, \"{}\", \"{t}\", \"{d}\")", q(&e.name)),
            };
            let _ = writeln!(out, "{pad}{line}");
        }
    }
    emit(view, &mut out, None, 0);
    for e in &view.edges {
        let _ = writeln!(
            out,
            "  Rel({}, {}, \"{}\", \"{}\")",
            mermaid_id(&e.from),
            mermaid_id(&e.to),
            q(e.label.as_deref().unwrap_or("Uses")),
            q(e.technology.as_deref().unwrap_or(""))
        );
    }
    out
}

/// Structurizr DSL workspace for the whole model.
pub fn structurizr(model: &Model) -> String {
    let mut out = format!(
        "workspace \"{}\" \"{}\" {{\n  !identifiers hierarchical\n  model {{\n",
        q(&model.name),
        q(model.description.as_deref().unwrap_or(""))
    );
    fn sid(s: &str) -> String {
        s.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect()
    }
    fn walk(model: &Model, out: &mut String, parent: Option<&str>, depth: usize) {
        for e in model.elements.iter().filter(|e| e.parent.as_deref() == parent) {
            let pad = "  ".repeat(depth + 2);
            let kw = match e.kind {
                Kind::Person => "person",
                Kind::System => "softwareSystem",
                Kind::Container => "container",
                Kind::Component => "component",
            };
            let mut tags = vec![e.archetype_or_default().to_string(), e.status.as_str().to_string()];
            if e.external {
                tags.push("external".into());
            }
            tags.extend(e.tags.iter().cloned());
            let tech = if matches!(e.kind, Kind::Container | Kind::Component) {
                format!(" \"{}\"", q(e.technology.as_deref().unwrap_or("")))
            } else {
                String::new()
            };
            let _ = writeln!(
                out,
                "{pad}{} = {kw} \"{}\" \"{}\"{tech} \"{}\" {{",
                sid(&e.id),
                q(&e.name),
                q(e.description.as_deref().unwrap_or("")),
                tags.join(",")
            );
            walk(model, out, Some(&e.id), depth + 1);
            let _ = writeln!(out, "{pad}}}");
        }
    }
    walk(model, &mut out, None, 0);
    let full = |id: &str| model.path(id).iter().map(|p| sid(p)).collect::<Vec<_>>().join(".");
    for r in &model.relationships {
        let _ = writeln!(
            out,
            "    {} -> {} \"{}\" \"{}\" \"{}\"",
            full(&r.from),
            full(&r.to),
            q(r.label.as_deref().unwrap_or("")),
            q(r.technology.as_deref().unwrap_or("")),
            r.interaction.as_str()
        );
    }
    out.push_str("  }\n  views {\n    systemLandscape {\n      include *\n      autoLayout\n    }\n");
    for e in &model.elements {
        let has_kids = model.children(&e.id).next().is_some();
        match e.kind {
            Kind::System if has_kids => {
                let _ = writeln!(out, "    container {} {{\n      include *\n      autoLayout\n    }}", full(&e.id));
            }
            Kind::Container if has_kids => {
                let _ = writeln!(out, "    component {} {{\n      include *\n      autoLayout\n    }}", full(&e.id));
            }
            _ => {}
        }
    }
    out.push_str("  }\n}\n");
    out
}
