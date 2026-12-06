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

    domain(model, &mut out);

    out.sort_by(|a, b| a.severity.cmp(&b.severity).then(a.rule.cmp(b.rule)).then(a.target.cmp(&b.target)));
    out
}

/// Does `text` contain `word` as a whole word (case-insensitive)?
pub fn contains_word(text: &str, word: &str) -> bool {
    let t = text.to_lowercase();
    let w = word.trim().to_lowercase();
    if w.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(i) = t[start..].find(&w) {
        let a = start + i;
        let b = a + w.len();
        let before = t[..a].chars().next_back().map(|c| c.is_alphanumeric()).unwrap_or(false);
        let after = t[b..].chars().next().map(|c| c.is_alphanumeric()).unwrap_or(false);
        // allow simple plurals: "boxes", "nodes"
        let plural = ["s", "es"]
            .iter()
            .any(|suf| t[b..].starts_with(suf) && !t[b + suf.len()..].chars().next().map(|c| c.is_alphanumeric()).unwrap_or(false));
        if !before && (!after || plural) {
            return true;
        }
        start = a + w.len().max(1);
    }
    false
}

/// The bounded context of an element: its own, or its nearest ancestor's.
pub fn element_context<'a>(model: &'a Model, id: &str) -> Option<&'a str> {
    model
        .path(id)
        .iter()
        .rev()
        .find_map(|a| model.element(a).and_then(|e| e.context.as_deref()))
}

fn domain(model: &Model, out: &mut Vec<Issue>) {
    if model.contexts.is_empty() && model.terms.is_empty() {
        return;
    }
    // dangling references (hand-edited files)
    for t in &model.terms {
        let refs = t
            .aggregate
            .iter()
            .chain(t.is_a.iter())
            .chain(t.relations.iter().map(|r| &r.to))
            .chain(t.maps_to.iter());
        for r in refs {
            if model.term(r).is_none() {
                out.push(issue(
                    Severity::Error,
                    "dangling-term",
                    Some(&t.id),
                    format!("{} refers to unknown term `{r}`", t.name),
                ));
            }
        }
        for e in &t.implemented_by {
            if model.element(e).is_none() {
                out.push(issue(
                    Severity::Error,
                    "dangling-term",
                    Some(&t.id),
                    format!("{} is implemented by unknown element `{e}`", t.name),
                ));
            }
        }
        if t.definition.is_none() {
            out.push(issue(
                Severity::Warning,
                "term-missing-definition",
                Some(&t.id),
                format!("term {} has no definition", t.name),
            ));
        }
        if let Some(a) = t.aggregate.as_deref().and_then(|a| model.term(a)) {
            if a.kind != crate::model::TermKind::Aggregate {
                out.push(issue(
                    Severity::Warning,
                    "not-an-aggregate",
                    Some(&t.id),
                    format!(
                        "{} is part of {}, which is a {} rather than an aggregate",
                        t.name,
                        a.name,
                        a.kind.as_str().replace('-', " ")
                    ),
                ));
            }
            if a.context != t.context {
                out.push(issue(
                    Severity::Warning,
                    "aggregate-crosses-context",
                    Some(&t.id),
                    format!("{} belongs to aggregate {} in another bounded context", t.name, a.name),
                ));
            }
        }
        if t.context.is_none() && !model.contexts.is_empty() {
            out.push(issue(
                Severity::Info,
                "term-without-context",
                Some(&t.id),
                format!("term {} is not in a bounded context", t.name),
            ));
        }
    }

    // the same word in several contexts should be an explicit translation
    let mut by_name: HashMap<String, Vec<&crate::model::Term>> = HashMap::new();
    for t in &model.terms {
        by_name.entry(t.name.to_lowercase()).or_default().push(t);
    }
    for terms in by_name.values().filter(|v| v.len() > 1) {
        for (i, a) in terms.iter().enumerate() {
            for b in &terms[i + 1..] {
                if a.context != b.context {
                    if !a.maps_to.contains(&b.id) && !b.maps_to.contains(&a.id) {
                        out.push(issue(
                            Severity::Info,
                            "ambiguous-term",
                            Some(&a.id),
                            format!(
                                "“{}” means something in {} and in {}; say how they translate (mapsTo) so nobody assumes they are the same",
                                a.name,
                                a.context.as_deref().unwrap_or("-"),
                                b.context.as_deref().unwrap_or("-")
                            ),
                        ));
                    }
                } else {
                    out.push(issue(
                        Severity::Warning,
                        "duplicate-term",
                        Some(&a.id),
                        format!("{} and {} have the same name in one context", a.id, b.id),
                    ));
                }
            }
        }
    }

    // words the team agreed not to use
    for t in &model.terms {
        for word in &t.avoid {
            let ctx = t.context.as_deref();
            let mut hits: Vec<String> = vec![];
            for o in model.terms.iter().filter(|o| o.context.as_deref() == ctx) {
                if o.name.eq_ignore_ascii_case(word) || o.aliases.iter().any(|a| a.eq_ignore_ascii_case(word)) {
                    out.push(issue(
                        Severity::Warning,
                        "avoided-word-is-a-term",
                        Some(&o.id),
                        format!("“{word}” is to be avoided for {}, but it names {}", t.name, o.id),
                    ));
                }
                if o.definition.as_deref().is_some_and(|d| contains_word(d, word)) {
                    hits.push(format!("the definition of {}", o.name));
                }
            }
            for e in &model.elements {
                if ctx.is_some() && element_context(model, &e.id) != ctx {
                    continue;
                }
                if contains_word(&e.name, word) || e.description.as_deref().is_some_and(|d| contains_word(d, word)) {
                    hits.push(e.name.clone());
                }
            }
            for r in &model.relationships {
                if ctx.is_some() && element_context(model, &r.from) != ctx {
                    continue;
                }
                if r.label.as_deref().is_some_and(|l| contains_word(l, word)) {
                    hits.push(format!("relationship {}", r.id));
                }
            }
            if !hits.is_empty() {
                out.push(issue(
                    Severity::Warning,
                    "avoided-word",
                    Some(&t.id),
                    format!(
                        "“{word}” should be “{}” in {}: used in {}",
                        t.name,
                        ctx.unwrap_or("this model"),
                        hits.join(", ")
                    ),
                ));
            }
        }
    }

    if model.contexts.len() > 1 {
        for c in &model.contexts {
            if !model.context_map.iter().any(|r| r.upstream == c.id || r.downstream == c.id) {
                out.push(issue(
                    Severity::Info,
                    "context-unmapped",
                    Some(&c.id),
                    format!("bounded context {} is not on the context map", c.name),
                ));
            }
        }
    }
    for c in &model.contexts {
        if !model.terms.iter().any(|t| t.context.as_deref() == Some(c.id.as_str())) {
            out.push(issue(
                Severity::Info,
                "empty-language",
                Some(&c.id),
                format!("bounded context {} has no terms yet", c.name),
            ));
        }
        if c.description.is_none() {
            out.push(issue(
                Severity::Info,
                "missing-description",
                Some(&c.id),
                format!("bounded context {} has no description", c.name),
            ));
        }
    }
    if !model.contexts.is_empty() {
        for e in model.elements.iter().filter(|e| e.kind == Kind::Container) {
            let internal = e
                .parent
                .as_deref()
                .and_then(|p| model.element(p))
                .map(|p| !p.external)
                .unwrap_or(true);
            if internal && element_context(model, &e.id).is_none() {
                out.push(issue(
                    Severity::Info,
                    "element-without-context",
                    Some(&e.id),
                    format!("{} is not assigned to a bounded context", e.name),
                ));
            }
        }
    }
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

    #[test]
    fn words() {
        assert!(contains_word("Draws boxes and arrows", "box"));
        assert!(contains_word("Draws nodes and arrows", "node"));
        assert!(contains_word("A Node.", "node"));
        assert!(!contains_word("nodejs", "node"));
    }

    #[test]
    fn language_issues() {
        let ops = parse_ops(
            r#"[{"op":"add","kind":"system","name":"S","description":"d"},
                {"op":"add","kind":"container","name":"Basket Service","in":"S","technology":"Go","description":"d"},
                {"op":"context","name":"Sales"},
                {"op":"context","name":"Billing"},
                {"op":"update","target":"basket service","set":{"context":"sales"}},
                {"op":"define","name":"Order","context":"sales","kind":"aggregate","avoid":["basket"],"definition":"d"},
                {"op":"define","name":"Order","context":"billing","kind":"value-object"},
                {"op":"define","name":"Line","context":"sales","aggregate":"sales.order","definition":"d"},
                {"op":"define","name":"Fee","context":"billing","aggregate":"billing.order","definition":"d"}]"#,
        )
        .unwrap();
        let m = apply_all(&Model::new("t"), &ops).unwrap().0;
        let rules: Vec<&str> = lint(&m).iter().map(|i| i.rule).collect();
        assert!(rules.contains(&"avoided-word"), "{rules:?}");
        assert!(rules.contains(&"ambiguous-term"));
        assert!(rules.contains(&"term-missing-definition"));
        assert!(rules.contains(&"not-an-aggregate"));
        assert!(rules.contains(&"context-unmapped"));
    }
}
