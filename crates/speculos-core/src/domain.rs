//! Operations on the domain model: bounded contexts, the context map and the
//! ubiquitous language. Called from [`crate::ops::apply_op`].

use crate::model::{slugify, BoundedContext, ContextRelation, Model, Term, TermRelation};
use crate::ops::{Change, Op, OpError};
use crate::resolve::{resolve, resolve_context, resolve_term};

fn clean(s: &Option<String>) -> Option<String> {
    s.as_ref().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn push_unique(list: &mut Vec<String>, items: impl IntoIterator<Item = String>) {
    for i in items {
        let i = i.trim().to_string();
        if !i.is_empty() && !list.iter().any(|x| x.eq_ignore_ascii_case(&i)) {
            list.push(i);
        }
    }
}

/// Id for a new term: `<context>.<slug>` or `<slug>`.
pub fn new_term_id(context: Option<&str>, name: &str) -> String {
    match context {
        Some(c) => format!("{c}.{}", slugify(name)),
        None => slugify(name),
    }
}

/// Find a term to update for a `define`: by explicit id, else by exact name
/// (or alias) in the target context.
fn existing_term(model: &Model, id: &Option<String>, name: &str, ctx: Option<&str>) -> Option<String> {
    if let Some(id) = id {
        return model.term(id).map(|t| t.id.clone());
    }
    let n = name.trim().to_lowercase();
    model
        .terms
        .iter()
        .find(|t| t.context.as_deref() == ctx && (t.name.to_lowercase() == n || t.aliases.iter().any(|a| a.to_lowercase() == n)))
        .map(|t| t.id.clone())
}

pub fn apply(model: &mut Model, op: &Op) -> Result<Change, OpError> {
    match op {
        Op::Context {
            id,
            name,
            subdomain,
            description,
            team,
            namespace,
        } => {
            let name = name.trim();
            if name.is_empty() {
                return Err(OpError::Invalid("a bounded context needs a name".into()));
            }
            let found = match id {
                Some(i) => model.context(i).map(|c| c.id.clone()),
                None => model
                    .contexts
                    .iter()
                    .find(|c| c.name.eq_ignore_ascii_case(name) || c.id == slugify(name))
                    .map(|c| c.id.clone()),
            };
            let created = found.is_none();
            let cid = match found {
                Some(c) => c,
                None => {
                    let cid = id.clone().unwrap_or_else(|| slugify(name));
                    if cid.is_empty() || cid.contains('.') {
                        return Err(OpError::Invalid(format!("invalid context id `{cid}`")));
                    }
                    model.contexts.push(BoundedContext {
                        id: cid.clone(),
                        name: name.to_string(),
                        subdomain: Default::default(),
                        description: None,
                        team: None,
                        namespace: None,
                    });
                    cid
                }
            };
            let c = model.contexts.iter_mut().find(|c| c.id == cid).unwrap();
            c.name = name.to_string();
            if let Some(s) = subdomain {
                c.subdomain = *s;
            }
            if description.is_some() {
                c.description = clean(description);
            }
            if team.is_some() {
                c.team = clean(team);
            }
            if namespace.is_some() {
                c.namespace = clean(namespace);
            }
            Ok(Change::ContextSet { id: cid, created })
        }
        Op::RemoveContext { target } => {
            let cid = resolve_context(model, target)?;
            let gone: Vec<String> = model
                .terms
                .iter()
                .filter(|t| t.context.as_deref() == Some(&cid))
                .map(|t| t.id.clone())
                .collect();
            for t in &gone {
                remove_term(model, t);
            }
            model.contexts.retain(|c| c.id != cid);
            model.context_map.retain(|r| r.upstream != cid && r.downstream != cid);
            for e in &mut model.elements {
                if e.context.as_deref() == Some(&cid) {
                    e.context = None;
                }
            }
            Ok(Change::ContextRemoved { id: cid })
        }
        Op::MapContexts {
            upstream,
            downstream,
            patterns,
            description,
        } => {
            let u = resolve_context(model, upstream)?;
            let d = resolve_context(model, downstream)?;
            if u == d {
                return Err(OpError::Invalid("a context cannot be mapped to itself".into()));
            }
            let mut patterns = patterns.clone();
            patterns.dedup();
            let symmetric = !patterns.is_empty() && patterns.iter().all(|p| p.symmetric());
            let existing = model
                .context_map
                .iter_mut()
                .find(|r| (r.upstream == u && r.downstream == d) || (symmetric && r.upstream == d && r.downstream == u));
            match existing {
                Some(r) => {
                    if !patterns.is_empty() {
                        r.patterns = patterns;
                    }
                    if description.is_some() {
                        r.description = clean(description);
                    }
                }
                None => model.context_map.push(ContextRelation {
                    upstream: u.clone(),
                    downstream: d.clone(),
                    patterns,
                    description: clean(description),
                }),
            }
            Ok(Change::ContextsMapped {
                upstream: u,
                downstream: d,
            })
        }
        Op::UnmapContexts { upstream, downstream } => {
            let u = resolve_context(model, upstream)?;
            let d = resolve_context(model, downstream)?;
            let before = model.context_map.len();
            model
                .context_map
                .retain(|r| !((r.upstream == u && r.downstream == d) || (r.upstream == d && r.downstream == u)));
            if model.context_map.len() == before {
                return Err(OpError::Invalid(format!("{u} and {d} are not related on the context map")));
            }
            Ok(Change::ContextsUnmapped {
                upstream: u,
                downstream: d,
            })
        }
        Op::Define {
            id,
            name,
            context,
            kind,
            definition,
            aliases,
            avoid,
            aggregate,
            is_a,
            maps_to,
            implemented_by,
        } => {
            let name = name.trim();
            if name.is_empty() {
                return Err(OpError::Invalid("a term needs a name".into()));
            }
            let ctx = match clean(context) {
                Some(c) => Some(resolve_context(model, &c)?),
                None => id.as_ref().and_then(|i| model.term(i)).and_then(|t| t.context.clone()),
            };
            let found = existing_term(model, id, name, ctx.as_deref());
            let created = found.is_none();
            let tid = match found {
                Some(t) => t,
                None => {
                    let tid = id.clone().unwrap_or_else(|| new_term_id(ctx.as_deref(), name));
                    if model.term(&tid).is_some() {
                        return Err(OpError::Invalid(format!("term `{tid}` already exists")));
                    }
                    let mut t = Term::new(tid.clone(), name);
                    t.context = ctx.clone();
                    model.terms.push(t);
                    tid
                }
            };
            // Resolve references before borrowing the term mutably.
            let agg = match clean(aggregate) {
                Some(a) => Some(resolve_term(model, &a, ctx.as_deref())?),
                None => None,
            };
            let parent = match clean(is_a) {
                Some(a) => Some(resolve_term(model, &a, ctx.as_deref())?),
                None => None,
            };
            let mut maps = vec![];
            for m in maps_to {
                let m = resolve_term(model, m, None)?;
                if m == tid {
                    return Err(OpError::Invalid("a term cannot map to itself".into()));
                }
                maps.push(m);
            }
            let mut impls = vec![];
            for e in implemented_by {
                impls.push(resolve(model, e)?);
            }
            if agg.as_deref() == Some(tid.as_str()) || parent.as_deref() == Some(tid.as_str()) {
                return Err(OpError::Invalid(format!("{tid} cannot refer to itself")));
            }
            let t = model.term_mut(&tid).unwrap();
            if !created && !t.name.eq_ignore_ascii_case(name) && !t.aliases.iter().any(|a| a.eq_ignore_ascii_case(name)) {
                t.name = name.to_string();
            }
            if let Some(k) = kind {
                t.kind = *k;
            }
            if definition.is_some() {
                t.definition = clean(definition);
            }
            let own = t.name.clone();
            push_unique(&mut t.aliases, aliases.iter().filter(|a| !a.eq_ignore_ascii_case(&own)).cloned());
            push_unique(&mut t.avoid, avoid.iter().cloned());
            t.aliases.retain(|a| !t.avoid.iter().any(|v| v.eq_ignore_ascii_case(a)));
            if aggregate.is_some() {
                t.aggregate = agg;
            }
            if is_a.is_some() {
                t.is_a = parent;
            }
            push_unique(&mut t.maps_to, maps.clone());
            push_unique(&mut t.implemented_by, impls);
            // translations are symmetric
            for m in maps {
                let other = model.term_mut(&m).unwrap();
                push_unique(&mut other.maps_to, [tid.clone()]);
            }
            Ok(Change::TermDefined { id: tid, created })
        }
        Op::Undefine { target } => {
            let tid = resolve_term(model, target, None)?;
            remove_term(model, &tid);
            Ok(Change::TermRemoved { id: tid })
        }
        Op::RelateTerms {
            from,
            verb,
            to,
            cardinality,
        } => {
            let f = resolve_term(model, from, None)?;
            let hint = model.term(&f).and_then(|t| t.context.clone());
            let t = resolve_term(model, to, hint.as_deref())?;
            let verb = verb.trim().to_string();
            if verb.is_empty() {
                return Err(OpError::Invalid("a term relation needs a verb".into()));
            }
            let term = model.term_mut(&f).unwrap();
            match term.relations.iter_mut().find(|r| r.to == t && r.verb.eq_ignore_ascii_case(&verb)) {
                Some(r) => {
                    if cardinality.is_some() {
                        r.cardinality = clean(cardinality);
                    }
                }
                None => term.relations.push(TermRelation {
                    verb,
                    to: t.clone(),
                    cardinality: clean(cardinality),
                }),
            }
            Ok(Change::TermsRelated { from: f, to: t })
        }
        Op::UnrelateTerms { from, to, verb } => {
            let f = resolve_term(model, from, None)?;
            let hint = model.term(&f).and_then(|t| t.context.clone());
            let t = resolve_term(model, to, hint.as_deref())?;
            let term = model.term_mut(&f).unwrap();
            let before = term.relations.len();
            term.relations
                .retain(|r| !(r.to == t && verb.as_ref().map(|v| r.verb.eq_ignore_ascii_case(v.trim())).unwrap_or(true)));
            if term.relations.len() == before {
                return Err(OpError::Invalid(format!("{f} is not related to {t}")));
            }
            Ok(Change::TermsUnrelated { from: f, to: t })
        }
        _ => unreachable!("not a domain operation"),
    }
}

/// Remove a term and every reference to it.
fn remove_term(model: &mut Model, id: &str) {
    model.terms.retain(|t| t.id != id);
    for t in &mut model.terms {
        if t.aggregate.as_deref() == Some(id) {
            t.aggregate = None;
        }
        if t.is_a.as_deref() == Some(id) {
            t.is_a = None;
        }
        t.relations.retain(|r| r.to != id);
        t.maps_to.retain(|m| m != id);
    }
}

/// Drop references from terms to elements that no longer exist.
pub fn prune_element_refs(model: &mut Model) {
    let ids: std::collections::HashSet<String> = model.elements.iter().map(|e| e.id.clone()).collect();
    for t in &mut model.terms {
        t.implemented_by.retain(|e| ids.contains(e));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ContextPattern, TermKind};
    use crate::ops::apply_all;

    fn ops(src: &str) -> Vec<Op> {
        crate::ops::parse_ops(src).unwrap()
    }

    fn shop() -> Model {
        let m = Model::new("Shop");
        apply_all(
            &m,
            &ops(r#"[
              {"op":"context","name":"Sales","type":"core"},
              {"op":"context","name":"Billing"},
              {"op":"mapContexts","upstream":"sales","downstream":"billing context","patterns":["open-host-service","conformist"]},
              {"op":"define","name":"Order","context":"sales","kind":"aggregate","definition":"A customer's request to buy","avoid":["basket"]},
              {"op":"define","name":"Order Line","context":"sales","kind":"entity","aggregate":"order"},
              {"op":"relateTerms","from":"order","verb":"contains","to":"order line","cardinality":"1..*"},
              {"op":"define","name":"Invoice","context":"billing","kind":"aggregate","aliases":["Bill"]},
              {"op":"define","name":"Order","context":"billing","kind":"value-object","mapsTo":["sales.order"]}
            ]"#),
        )
        .map_err(|(i, e)| format!("op {i}: {e}"))
        .unwrap()
        .0
    }

    #[test]
    fn builds_a_language() {
        let m = shop();
        assert_eq!(m.contexts.len(), 2);
        assert_eq!(
            m.context_map[0].patterns,
            vec![ContextPattern::OpenHostService, ContextPattern::Conformist]
        );
        let line = m.term("sales.order-line").unwrap();
        assert_eq!(line.aggregate.as_deref(), Some("sales.order"));
        assert_eq!(m.term("sales.order").unwrap().relations[0].to, "sales.order-line");
        // translations are symmetric
        assert_eq!(m.term("sales.order").unwrap().maps_to, vec!["billing.order"]);
        assert_eq!(m.term("billing.order").unwrap().kind, TermKind::ValueObject);
    }

    #[test]
    fn define_updates_and_merges() {
        let m = shop();
        let (m, ch) = apply_all(
            &m,
            &ops(r#"[{"op":"define","name":"bill","context":"billing","aliases":["Statement"]}]"#),
        )
        .unwrap();
        assert_eq!(
            ch[0],
            Change::TermDefined {
                id: "billing.invoice".into(),
                created: false
            }
        );
        assert_eq!(m.term("billing.invoice").unwrap().aliases, vec!["Bill", "Statement"]);
        assert_eq!(m.term("billing.invoice").unwrap().name, "Invoice");
    }

    #[test]
    fn ambiguous_terms_need_a_context() {
        let m = shop();
        assert!(apply_all(&m, &ops(r#"[{"op":"undefine","target":"order"}]"#)).is_err());
        let (m, _) = apply_all(&m, &ops(r#"[{"op":"undefine","target":"sales.order"}]"#)).unwrap();
        assert!(m.term("sales.order-line").unwrap().aggregate.is_none());
        assert!(m.term("billing.order").unwrap().maps_to.is_empty());
    }

    #[test]
    fn removing_a_context_cascades() {
        let (m, _) = apply_all(&shop(), &ops(r#"[{"op":"removeContext","target":"Sales"}]"#)).unwrap();
        assert!(m.context_map.is_empty());
        assert!(m.terms.iter().all(|t| t.context.as_deref() == Some("billing")));
    }
}
