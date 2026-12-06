//! Text renderings: an outline for humans and agents, and exports to other
//! diagram-as-code tools (Mermaid C4, Structurizr DSL).

use crate::model::{Element, Interaction, Kind, Model, Status};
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
    out
}

fn q(s: &str) -> String {
    s.replace('"', "'")
}

fn mermaid_id(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect()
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
    let mut out = format!("{header}\n  title {}\n", q(&view.title));
    fn emit(view: &View, out: &mut String, boundary: Option<&str>, depth: usize) {
        for n in view.nodes.iter().filter(|n| n.boundary.as_deref() == boundary) {
            let e = &n.element;
            let pad = "  ".repeat(depth + 1);
            let id = mermaid_id(&e.id);
            let d = q(e.description.as_deref().unwrap_or(""));
            let t = q(e.technology.as_deref().unwrap_or(""));
            if n.is_boundary {
                let kw = if e.kind == Kind::System {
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
            let line = match (e.kind, e.archetype_or_default()) {
                (Kind::Person, _) => format!("Person{ext}({id}, \"{}\", \"{d}\")", q(&e.name)),
                (Kind::System, _) => format!("System{ext}({id}, \"{}\", \"{d}\")", q(&e.name)),
                (Kind::Container, "database" | "cache" | "storage") => format!("ContainerDb({id}, \"{}\", \"{t}\", \"{d}\")", q(&e.name)),
                (Kind::Container, "queue" | "topic") => format!("ContainerQueue({id}, \"{}\", \"{t}\", \"{d}\")", q(&e.name)),
                (Kind::Container, _) => format!("Container({id}, \"{}\", \"{t}\", \"{d}\")", q(&e.name)),
                (Kind::Component, _) => format!("Component({id}, \"{}\", \"{t}\", \"{d}\")", q(&e.name)),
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
