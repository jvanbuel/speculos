//! Resolving human references ("the order service", "orders", "OrderSvc") to
//! element ids. Used by every operation so agents and voice can talk in names.

use crate::model::Model;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ResolveError {
    #[error("nothing matches `{query}`{}", fmt_suggestions(.suggestions))]
    NotFound { query: String, suggestions: Vec<String> },
    #[error("`{query}` is ambiguous: could be {}", .candidates.join(", "))]
    Ambiguous { query: String, candidates: Vec<String> },
}

fn fmt_suggestions(s: &[String]) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!(" (did you mean {}?)", s.join(", "))
    }
}

const FILLER: &[&str] = &["the", "a", "an", "our", "their", "this", "that", "its", "my", "your"];

/// Lowercase, alphanumeric words with leading filler words removed.
pub fn normalize(s: &str) -> String {
    let words: Vec<String> = s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect();
    let start = words.iter().take_while(|w| FILLER.contains(&w.as_str())).count();
    if start == words.len() {
        return words.join(" ");
    }
    words[start..].join(" ")
}

fn compact(s: &str) -> String {
    normalize(s).replace(' ', "")
}

/// Score how well `query` matches an element (1.0 = exact).
fn score(query_norm: &str, id: &str, name: &str) -> f64 {
    let qc = query_norm.replace(' ', "");
    let n = normalize(name);
    let nc = n.replace(' ', "");
    let ic = compact(id);
    if qc.is_empty() {
        return 0.0;
    }
    if qc == nc || qc == ic {
        return 1.0;
    }
    // Plural / singular.
    if qc.trim_end_matches('s') == nc.trim_end_matches('s') {
        return 0.95;
    }
    let mut best = strsim::normalized_levenshtein(&qc, &nc).max(strsim::normalized_levenshtein(&qc, &ic));
    // "orders" vs "Order Service": query words all present as prefixes of name words.
    let qw: Vec<&str> = query_norm.split(' ').collect();
    let nw: Vec<&str> = n.split(' ').collect();
    if !qw.is_empty()
        && qw
            .iter()
            .all(|q| q.len() >= 3 && nw.iter().any(|w| w.starts_with(q.trim_end_matches('s'))))
    {
        let coverage = qw.len() as f64 / nw.len().max(1) as f64;
        best = best.max(0.7 + 0.2 * coverage);
    }
    best
}

pub const MATCH_THRESHOLD: f64 = 0.78;

/// Resolve a reference to an element id.
pub fn resolve(model: &Model, query: &str) -> Result<String, ResolveError> {
    let q = query.trim();
    if model.element(q).is_some() {
        return Ok(q.to_string());
    }
    let qn = normalize(q);
    let mut scored: Vec<(f64, &str)> = model.elements.iter().map(|e| (score(&qn, &e.id, &e.name), e.id.as_str())).collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then(a.1.cmp(b.1)));
    match scored.as_slice() {
        [] => Err(ResolveError::NotFound {
            query: q.into(),
            suggestions: vec![],
        }),
        [(s, id), rest @ ..] if *s >= MATCH_THRESHOLD => {
            let ties: Vec<String> = rest
                .iter()
                .filter(|(s2, _)| (s - s2).abs() < 1e-9)
                .map(|(_, i)| i.to_string())
                .collect();
            if ties.is_empty() {
                Ok(id.to_string())
            } else {
                let mut c = vec![id.to_string()];
                c.extend(ties);
                Err(ResolveError::Ambiguous {
                    query: q.into(),
                    candidates: c,
                })
            }
        }
        _ => Err(ResolveError::NotFound {
            query: q.into(),
            suggestions: scored
                .iter()
                .filter(|(s, _)| *s > 0.5)
                .take(3)
                .map(|(_, i)| i.to_string())
                .collect(),
        }),
    }
}

/// Best match among arbitrary candidates `(id, names)`; returns `(id, score)`
/// or the ids that tie for first place.
pub fn best_match<'a>(query: &str, candidates: impl Iterator<Item = (&'a str, Vec<&'a str>)>) -> Result<(String, f64), Vec<String>> {
    let qn = normalize(query);
    let mut scored: Vec<(f64, &str)> = candidates
        .map(|(id, names)| {
            let s = names.iter().map(|n| score(&qn, id, n)).fold(score(&qn, id, id), f64::max);
            (if id == query.trim() { 1.0 } else { s }, id)
        })
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap().then(a.1.cmp(b.1)));
    match scored.as_slice() {
        [(s, id), rest @ ..] if *s >= MATCH_THRESHOLD => {
            let ties: Vec<String> = rest
                .iter()
                .filter(|(s2, _)| (s - s2).abs() < 1e-9)
                .map(|(_, i)| i.to_string())
                .collect();
            if ties.is_empty() {
                Ok((id.to_string(), *s))
            } else {
                Err(std::iter::once(id.to_string()).chain(ties).collect())
            }
        }
        _ => Err(vec![]),
    }
}

fn strip_suffix_words<'a>(q: &'a str, words: &[&str]) -> &'a str {
    let t = q.trim();
    for w in words {
        if let Some(rest) = t.to_lowercase().strip_suffix(w) {
            let n = rest.len();
            if n > 0 {
                return t[..n].trim();
            }
        }
    }
    t
}

/// Resolve a bounded context ("billing", "the billing context").
pub fn resolve_context(model: &Model, query: &str) -> Result<String, ResolveError> {
    let q = strip_suffix_words(query, &[" bounded context", " context", " subdomain", " domain"]);
    match best_match(q, model.contexts.iter().map(|c| (c.id.as_str(), vec![c.name.as_str()]))) {
        Ok((id, _)) => Ok(id),
        Err(c) if !c.is_empty() => Err(ResolveError::Ambiguous {
            query: query.into(),
            candidates: c,
        }),
        Err(_) => Err(ResolveError::NotFound {
            query: query.into(),
            suggestions: vec![],
        }),
    }
}

/// Resolve a term of the ubiquitous language. Accepts `context.term`,
/// names and aliases; `hint` breaks ties in favour of a context.
pub fn resolve_term(model: &Model, query: &str, hint: Option<&str>) -> Result<String, ResolveError> {
    let q = query.trim();
    if model.term(q).is_some() {
        return Ok(q.to_string());
    }
    let (ctx, name) = match q.split_once('.') {
        Some((c, n)) if resolve_context(model, c).is_ok() => (Some(resolve_context(model, c).unwrap()), n),
        _ => (None, q),
    };
    let scope = |t: &&crate::model::Term| ctx.as_ref().map(|c| t.context.as_deref() == Some(c.as_str())).unwrap_or(true);
    let cands = || {
        model.terms.iter().filter(scope).map(|t| {
            (
                t.id.as_str(),
                std::iter::once(t.name.as_str())
                    .chain(t.aliases.iter().map(String::as_str))
                    .collect(),
            )
        })
    };
    match best_match(name, cands()) {
        Ok((id, _)) => Ok(id),
        Err(ties) if !ties.is_empty() => {
            if let Some(h) = hint {
                let in_hint: Vec<&String> = ties
                    .iter()
                    .filter(|id| model.term(id).and_then(|t| t.context.as_deref()) == Some(h))
                    .collect();
                if in_hint.len() == 1 {
                    return Ok(in_hint[0].clone());
                }
            }
            Err(ResolveError::Ambiguous {
                query: query.into(),
                candidates: ties,
            })
        }
        Err(_) => Err(ResolveError::NotFound {
            query: query.into(),
            suggestions: vec![],
        }),
    }
}

/// Like [`resolve`] but returns the match score, for interpreters that try
/// many candidate phrases and keep the best.
pub fn resolve_scored(model: &Model, query: &str) -> Option<(String, f64)> {
    let qn = normalize(query);
    if qn.is_empty() {
        return None;
    }
    if model.element(query.trim()).is_some() {
        return Some((query.trim().to_string(), 1.0));
    }
    let mut best: Option<(String, f64)> = None;
    let mut tie = false;
    for e in &model.elements {
        let s = score(&qn, &e.id, &e.name);
        match &best {
            Some((_, b)) if (s - b).abs() < 1e-9 => tie = true,
            Some((_, b)) if s < *b => {}
            _ => {
                best = Some((e.id.clone(), s));
                tie = false;
            }
        }
    }
    match best {
        Some((id, s)) if s >= MATCH_THRESHOLD && !tie => Some((id, s)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Element, Kind};

    fn model() -> Model {
        let mut m = Model::new("t");
        m.elements.push(Element::new("shop", Kind::System, "Shop"));
        for (id, name) in [("orders", "Order Service"), ("payments", "Payment Service"), ("web", "Web App")] {
            let mut e = Element::new(id, Kind::Container, name);
            e.parent = Some("shop".into());
            m.elements.push(e);
        }
        m
    }

    #[test]
    fn resolves_names() {
        let m = model();
        assert_eq!(resolve(&m, "orders").unwrap(), "orders");
        assert_eq!(resolve(&m, "the order service").unwrap(), "orders");
        assert_eq!(resolve(&m, "Order Services").unwrap(), "orders");
        assert_eq!(resolve(&m, "payment").unwrap(), "payments");
        assert_eq!(resolve(&m, "web app").unwrap(), "web");
        assert_eq!(resolve(&m, "the webapp").unwrap(), "web");
    }

    #[test]
    fn reports_ambiguity_and_absence() {
        let m = model();
        assert!(matches!(
            resolve(&m, "service"),
            Err(ResolveError::Ambiguous { .. }) | Err(ResolveError::NotFound { .. })
        ));
        assert!(matches!(resolve(&m, "kafka"), Err(ResolveError::NotFound { .. })));
    }
}
