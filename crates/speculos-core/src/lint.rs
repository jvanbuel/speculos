//! Lint rules that keep a model useful as shared understanding.

use crate::model::{Kind, Model};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
    Info,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub severity: Severity,
    pub rule: &'static str,
    /// Element or relationship the issue is about.
    pub target: Option<String>,
    pub message: String,
}

fn issue(severity: Severity, rule: &'static str, target: Option<&str>, message: String) -> Issue {
    Issue {
        severity,
        rule,
        target: target.map(String::from),
        message,
    }
}

pub fn lint(model: &Model) -> Vec<Issue> {
    let mut out = vec![];
    let idx = model.index();

    // Which elements take part in a relationship, directly or via descendants.
    let mut connected: HashSet<&str> = HashSet::new();
    for r in &model.relationships {
        for end in [&r.from, &r.to] {
            for a in model.path(end) {
                if let Some(e) = idx.get(a.as_str()) {
                    connected.insert(e.id.as_str());
                }
            }
        }
    }

    let mut names: HashMap<String, Vec<&str>> = HashMap::new();
    for e in &model.elements {
        names.entry(e.name.to_lowercase()).or_default().push(&e.id);
        if e.description.is_none() && !(e.kind == Kind::Person && e.external) {
            out.push(issue(
                Severity::Info,
                "missing-description",
                Some(&e.id),
                format!("{} has no description", e.name),
            ));
        }
        if matches!(e.kind, Kind::Container | Kind::Component) && e.technology.is_none() {
            out.push(issue(
                Severity::Warning,
                "missing-technology",
                Some(&e.id),
                format!("{} {} has no technology", e.kind, e.name),
            ));
        }
        if let Some(a) = &e.archetype {
            if !e.kind.archetypes().contains(&a.as_str()) {
                out.push(issue(
                    Severity::Warning,
                    "unknown-type",
                    Some(&e.id),
                    format!("`{a}` is not a known {} type (known: {})", e.kind, e.kind.archetypes().join(", ")),
                ));
            }
        }
        if !connected.contains(e.id.as_str()) {
            out.push(issue(
                Severity::Warning,
                "orphan",
                Some(&e.id),
                format!("{} is not connected to anything", e.name),
            ));
        }
        if e.kind == Kind::System && e.external && model.children(&e.id).next().is_some() {
            out.push(issue(
                Severity::Info,
                "external-internals",
                Some(&e.id),
                format!("{} is external but its internals are modelled", e.name),
            ));
        }
        if let Some(p) = e.parent.as_deref().and_then(|p| idx.get(p)) {
            use crate::model::Status::*;
            let bad = matches!((p.status, e.status), (Removed, s) if s != Removed) || (p.status == Proposed && e.status == Existing);
            if bad {
                out.push(issue(
                    Severity::Warning,
                    "status-mismatch",
                    Some(&e.id),
                    format!(
                        "{} is {} but lives in {} which is {}",
                        e.name,
                        e.status.as_str(),
                        p.name,
                        p.status.as_str()
                    ),
                ));
            }
        }
    }
    for (_, ids) in names.iter().filter(|(_, v)| v.len() > 1) {
        let mut ids = ids.clone();
        ids.sort();
        out.push(issue(
            Severity::Warning,
            "duplicate-name",
            Some(ids[0]),
            format!("several elements share a name: {}", ids.join(", ")),
        ));
    }

    let mut pairs: HashMap<(&str, &str, Option<&str>), usize> = HashMap::new();
    for r in &model.relationships {
        if r.label.is_none() {
            out.push(issue(
                Severity::Warning,
                "missing-label",
                Some(&r.id),
                format!("relationship {} has no label", r.id),
            ));
        }
        if model.is_ancestor_or_self(&r.from, &r.to) || model.is_ancestor_or_self(&r.to, &r.from) {
            out.push(issue(
                Severity::Warning,
                "self-nested",
                Some(&r.id),
                format!("relationship {} connects an element with its own parent", r.id),
            ));
        }
        *pairs.entry((&r.from, &r.to, r.label.as_deref())).or_default() += 1;
    }
    for ((f, t, _), n) in pairs {
        if n > 1 {
            out.push(issue(
                Severity::Info,
                "duplicate-relationship",
                None,
                format!("{n} identical relationships {f} -> {t}"),
            ));
        }
    }

    // Flow steps should follow a modelled relationship (in either direction,
    // at any level of the hierarchy).
    for f in &model.flows {
        for (i, s) in f.steps.iter().enumerate() {
            let fp = model.path(&s.from);
            let tp = model.path(&s.to);
            let ok = model.relationships.iter().any(|r| {
                let rf = model.path(&r.from);
                let rt = model.path(&r.to);
                (rf.contains(&s.from) && rt.contains(&s.to))
                    || (rf.contains(&s.to) && rt.contains(&s.from))
                    || (fp.contains(&r.from) && tp.contains(&r.to))
                    || (fp.contains(&r.to) && tp.contains(&r.from))
            });
            if !ok {
                out.push(issue(
                    Severity::Warning,
                    "flow-unmodelled-step",
                    None,
                    format!("flow {} step {}: no relationship between {} and {}", f.id, i + 1, s.from, s.to),
                ));
            }
        }
    }

    out.sort_by(|a, b| a.severity.cmp(&b.severity).then(a.rule.cmp(b.rule)).then(a.target.cmp(&b.target)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{apply_all, parse_ops};

    #[test]
    fn finds_issues() {
        let ops = parse_ops(
            r#"[{"op":"add","kind":"system","name":"S","description":"d"},
                {"op":"add","kind":"container","name":"C","in":"S","type":"blob","description":"d"},
                {"op":"add","kind":"system","name":"Lonely","description":"d"},
                {"op":"add","kind":"person","name":"U","description":"d"},
                {"op":"relate","from":"u","to":"c"}]"#,
        )
        .unwrap();
        let m = apply_all(&Model::new("t"), &ops).unwrap().0;
        let rules: Vec<&str> = lint(&m).iter().map(|i| i.rule).collect();
        assert!(rules.contains(&"missing-technology"));
        assert!(rules.contains(&"unknown-type"));
        assert!(rules.contains(&"orphan"));
        assert!(rules.contains(&"missing-label"));
        // S is connected through its child C.
        assert!(!lint(&m).iter().any(|i| i.rule == "orphan" && i.target.as_deref() == Some("s")));
    }
}
