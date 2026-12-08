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
    acronyms(model, &mut out);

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

/// Acronyms that every reader of an architecture model is expected to know.
/// Anything else should be explained: in the ubiquitous language (as a term's
/// name or alias) or inline, as in “Web Ontology Language (OWL)”.
const WELL_KNOWN_ACRONYMS: &[&str] = &[
    "AI", "API", "CD", "CI", "CLI", "CPU", "CSS", "CSV", "DNS", "DSL", "GPU", "GUI", "HTML", "HTTP", "HTTPS", "ID", "IDE", "IP", "JSON",
    "JSONL", "JWT", "LLM", "OS", "PDF", "REST", "SDK", "SQL", "SSH", "SSO", "SVG", "TCP", "TLS", "UDP", "UI", "URI", "URL", "UTC", "UUID",
    "UX", "XML", "YAML", "TODO",
];

/// Small words that are skipped when matching an acronym to the initials of a name.
const STOPWORDS: &[&str] = &["a", "an", "and", "for", "in", "of", "on", "or", "the", "to", "with"];

/// The acronyms in `text`, without a plural `s`: whole words of at least two
/// capital letters (digits allowed), and hyphenated ones such as `AG-UI`.
/// File names (`SKILL.md`) and paths are skipped.
pub fn find_acronyms(text: &str) -> Vec<String> {
    fn acronym(word: &str) -> Option<String> {
        let w = word.strip_suffix('s').filter(|w| w.len() >= 2).unwrap_or(word);
        let parts_ok = w
            .split('-')
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
        let capitals = w.chars().filter(|c| c.is_ascii_uppercase()).count();
        (parts_ok && capitals >= 2 && w.starts_with(|c: char| c.is_ascii_uppercase())).then(|| w.to_string())
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < chars.len() {
        if !(chars[i].is_alphanumeric() || chars[i] == '-') {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '-') {
            i += 1;
        }
        let before = start.checked_sub(1).map(|j| chars[j]);
        let pathlike = matches!(before, Some('.' | '_' | '@' | '`' | '\\'))
            || (i + 1 < chars.len() && matches!(chars[i], '.' | '_' | '\\') && chars[i + 1].is_alphanumeric());
        if pathlike {
            continue;
        }
        let word: String = chars[start..i].iter().collect::<String>().trim_matches('-').to_string();
        match acronym(&word) {
            Some(a) => out.push(a),
            // “HTTP-based”: look at the parts on their own
            None => out.extend(word.split('-').filter_map(acronym)),
        }
    }
    out
}

/// The initials of a name, skipping small words: “Open Host Service” → `OHS`.
fn initials(name: &str) -> String {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !STOPWORDS.contains(&w.to_lowercase().as_str()))
        .filter_map(|w| w.chars().next())
        .flat_map(char::to_uppercase)
        .collect()
}

/// Is `acronym` explained inline in `text`, as “Full Name (ABC)” or “ABC (Full Name)”?
fn defined_inline(text: &str, acronym: &str) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !(c.is_alphanumeric() || c == '-'))
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect()
    };
    let letters: String = acronym.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    // Full Name (ABC)
    let paren = format!("({acronym})");
    let paren_plural = format!("({acronym}s)");
    for pat in [&paren, &paren_plural] {
        let mut from = 0;
        while let Some(i) = text[from..].find(pat.as_str()) {
            let head = &text[..from + i];
            let ws = words(head);
            let content: Vec<&String> = ws
                .iter()
                .rev()
                .filter(|w| !STOPWORDS.contains(&w.to_lowercase().as_str()))
                .collect();
            let n = letters.len().min(content.len());
            let tail: String = content[..n].iter().rev().map(|w| w.as_str()).collect::<Vec<_>>().join(" ");
            let capitalised = content.iter().take(2).filter(|w| w.starts_with(|c: char| c.is_uppercase())).count() == 2;
            if initials(&tail) == letters.to_uppercase() || capitalised {
                return true;
            }
            from += i + pat.len();
        }
    }
    // ABC (Full Name)
    let mut from = 0;
    while let Some(i) = text[from..].find(acronym) {
        let a = from + i;
        let rest = text[a + acronym.len()..].trim_start_matches('s').trim_start();
        let word_start = !text[..a].chars().next_back().is_some_and(|c| c.is_alphanumeric());
        if word_start && rest.starts_with('(') && words(rest.split(')').next().unwrap_or("")).len() >= 2 {
            return true;
        }
        from = a + acronym.len();
    }
    false
}

/// Every acronym in the model's prose must be explained somewhere a reader can
/// find it: as a term (name or alias) of the ubiquitous language, or inline.
/// Terms only explain acronyms in their own bounded context; terms outside any
/// context explain them everywhere. Technology fields are not checked: they
/// name products, not concepts.
fn acronyms(model: &Model, out: &mut Vec<Issue>) {
    struct Use<'a> {
        context: Option<&'a str>,
        target: &'a str,
        place: String,
        text: &'a str,
    }
    let mut uses: Vec<Use> = vec![];
    for e in &model.elements {
        let context = element_context(model, &e.id);
        uses.push(Use {
            context,
            target: &e.id,
            place: e.name.clone(),
            text: &e.name,
        });
        if let Some(d) = &e.description {
            uses.push(Use {
                context,
                target: &e.id,
                place: format!("the description of {}", e.name),
                text: d,
            });
        }
    }
    for r in &model.relationships {
        if let Some(l) = &r.label {
            uses.push(Use {
                context: element_context(model, &r.from),
                target: &r.id,
                place: format!("relationship {}", r.id),
                text: l,
            });
        }
    }
    for f in &model.flows {
        uses.push(Use {
            context: None,
            target: &f.id,
            place: format!("flow {}", f.name),
            text: &f.name,
        });
        if let Some(d) = &f.description {
            uses.push(Use {
                context: None,
                target: &f.id,
                place: format!("the description of flow {}", f.name),
                text: d,
            });
        }
        for (i, s) in f.steps.iter().enumerate() {
            if let Some(l) = &s.label {
                uses.push(Use {
                    context: element_context(model, &s.from),
                    target: &f.id,
                    place: format!("flow {} step {}", f.name, i + 1),
                    text: l,
                });
            }
        }
    }
    for c in &model.contexts {
        if let Some(d) = &c.description {
            uses.push(Use {
                context: Some(&c.id),
                target: &c.id,
                place: format!("the description of {}", c.name),
                text: d,
            });
        }
    }
    for t in &model.terms {
        if let Some(d) = &t.definition {
            uses.push(Use {
                context: t.context.as_deref(),
                target: &t.id,
                place: format!("the definition of {}", t.name),
                text: d,
            });
        }
    }
    if let Some(d) = &model.description {
        uses.push(Use {
            context: None,
            target: "",
            place: "the model description".into(),
            text: d,
        });
    }

    // Terms visible from a context: its own and those outside any context.
    // Prose outside any context may use a term from any context.
    fn visible<'m>(model: &'m Model, ctx: Option<&'m str>) -> impl Iterator<Item = &'m crate::model::Term> {
        model
            .terms
            .iter()
            .filter(move |t| ctx.is_none() || t.context.is_none() || t.context.as_deref() == ctx)
    }
    let named = |ctx: Option<&str>, a: &str| visible(model, ctx).any(|t| t.name == a || t.aliases.iter().any(|x| x == a));
    let inline = |ctx: Option<&str>, a: &str| {
        uses.iter()
            .any(|u| (ctx.is_none() || u.context.is_none() || u.context == ctx) && defined_inline(u.text, a))
    };

    // (acronym, context) → places, in model order
    type Key<'k> = (String, Option<&'k str>);
    let mut found: Vec<(Key, Vec<&Use>)> = vec![];
    for u in &uses {
        let mut seen: HashSet<String> = HashSet::new();
        for a in find_acronyms(u.text) {
            if WELL_KNOWN_ACRONYMS.contains(&a.as_str()) || !seen.insert(a.clone()) {
                continue;
            }
            let key = (a, u.context);
            match found.iter_mut().find(|(k, _)| *k == key) {
                Some((_, v)) => v.push(u),
                None => found.push((key, vec![u])),
            }
        }
    }

    for ((a, ctx), places) in found {
        if named(ctx, &a) || inline(ctx, &a) {
            continue;
        }
        let ctx_name = ctx.and_then(|c| model.context(c)).map(|c| c.name.as_str());
        let target = places.iter().map(|u| u.target).find(|t| !t.is_empty());
        let mut where_: Vec<String> = places.iter().map(|u| u.place.clone()).collect();
        where_.dedup();
        let used = where_.join(", ");
        let scope = ctx_name.map(|n| format!(" in {n}")).unwrap_or_default();
        let flag = ctx.map(|c| format!(" -c {c}")).unwrap_or_default();
        let letters: String = a.chars().filter(|c| c.is_ascii_alphabetic()).collect();
        if let Some(t) = visible(model, ctx).find(|t| t.name.chars().any(char::is_lowercase) && initials(&t.name) == letters) {
            out.push(issue(
                Severity::Warning,
                "acronym-not-alias",
                Some(&t.id),
                format!(
                    "“{a}” looks like {}, but it is not one of its aliases{scope}: used in {used}",
                    t.name
                ),
            ));
        } else {
            out.push(issue(
                Severity::Warning,
                "undefined-acronym",
                target,
                format!("“{a}” is not explained{scope}: used in {used}. Add it to the language (speculos define \"<full name>\" -a {a}{flag}) or spell it out once"),
            ));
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

    #[test]
    fn finds_acronyms() {
        assert_eq!(
            find_acronyms("The OHS speaks JSON over HTTP-based APIs"),
            ["OHS", "JSON", "HTTP", "API"]
        );
        assert_eq!(
            find_acronyms("Speaks AG-UI to the browser; OWL/SKOS export"),
            ["AG-UI", "OWL", "SKOS"]
        );
        // not acronyms: single capitals, mixed case, file names, C4
        assert!(find_acronyms("A WebSocket in TypeScript, see SKILL.md and the C4 model").is_empty());
    }

    #[test]
    fn inline_definitions() {
        assert!(defined_inline("exports the Web Ontology Language (OWL)", "OWL"));
        assert!(defined_inline("talks to the open host service (OHS)", "OHS"));
        assert!(defined_inline(
            "SANDI (Student Administration and Data Integration) feeds it",
            "SANDI"
        ));
        assert!(!defined_inline("talks to the service (OHS)", "OHS"));
        assert!(!defined_inline("the OHS is upstream", "OHS"));
    }

    #[test]
    fn acronym_issues() {
        let ops = parse_ops(
            r#"[{"op":"context","name":"Sales"},
                {"op":"context","name":"Billing"},
                {"op":"add","kind":"system","name":"Shop","description":"Sells via the PSP over HTTPS","context":"sales"},
                {"op":"add","kind":"system","name":"Ledger","description":"Books every PSP payment and each OHS call","context":"billing"},
                {"op":"add","kind":"system","name":"Catalog","description":"Publishes the PIM (Product Information Management) feed","context":"sales"},
                {"op":"define","name":"Payment Service Provider","context":"sales","aliases":["PSP"],"definition":"d"},
                {"op":"define","name":"Open Host Service","context":"billing","definition":"d"}]"#,
        )
        .unwrap();
        let m = apply_all(&Model::new("t"), &ops).unwrap().0;
        let issues = lint(&m);
        let rule = |r: &str, target: &str| issues.iter().any(|i| i.rule == r && i.target.as_deref() == Some(target));
        // PSP is a term in Sales, but not in Billing
        assert!(
            !issues.iter().any(|i| i.message.contains("“PSP”") && i.message.contains("in Sales")),
            "{issues:?}"
        );
        assert!(rule("undefined-acronym", "ledger"), "{issues:?}");
        // OHS matches the initials of a term: suggest the alias
        assert!(rule("acronym-not-alias", "billing.open-host-service"), "{issues:?}");
        // HTTPS is well known, PIM is spelled out inline
        assert!(
            !issues.iter().any(|i| i.message.contains("HTTPS") || i.message.contains("PIM")),
            "{issues:?}"
        );
    }
}
