//! The ubiquitous language as OWL.
//!
//! `export` writes the domain model as Turtle: one `owl:Ontology` per bounded
//! context, every term an `owl:Class` (a subclass of a DDD class such as
//! `spec:Aggregate`), labels and definitions in SKOS, associations between
//! terms as object properties with cardinality restrictions, translations
//! between contexts as `skos:closeMatch`, and the context map as reified
//! relationships. The output is deterministic and opens in Protégé.
//!
//! `import` reads Turtle (ours, or any OWL or SKOS vocabulary) and turns it
//! into ordinary speculos operations, so imported terms are validated, can be
//! undone and show up live like any other change.

use crate::domain::new_term_id;
use crate::model::{slugify, ContextPattern, Kind, Model, SubdomainType, Term, TermKind};
use crate::ops::Op;
use crate::resolve::resolve_context;
use oxrdf::Term as RdfTerm;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;

/// The speculos vocabulary (DDD and C4 classes), also in `ontology/speculos.ttl`.
pub const VOCABULARY: &str = include_str!("../ontology/speculos.ttl");

const SPEC: &str = "urn:speculos:vocabulary#";
const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const OWL: &str = "http://www.w3.org/2002/07/owl#";
const SKOS: &str = "http://www.w3.org/2004/02/skos/core#";
const DCTERMS: &str = "http://purl.org/dc/terms/";

// ---------------------------------------------------------------------------
// names
// ---------------------------------------------------------------------------

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn cap(w: &str) -> String {
    let mut c = w.chars();
    c.next()
        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

fn pascal(s: &str) -> String {
    let p: String = words(s).iter().map(|w| cap(w)).collect();
    match p.chars().next() {
        Some(c) if c.is_alphabetic() => p,
        Some(_) => format!("T{p}"),
        None => "Term".into(),
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_lowercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// "OrderLine" → "Order Line", "orderContains" → "order contains".
fn decamel(s: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' || c == '-' {
            out.push(' ');
            continue;
        }
        let boundary = i > 0
            && c.is_uppercase()
            && (chars[i - 1].is_lowercase()
                || chars[i - 1].is_ascii_digit()
                || chars.get(i + 1).is_some_and(|n| n.is_lowercase()) && chars[i - 1].is_uppercase());
        if boundary && !out.ends_with(' ') {
            out.push(' ');
        }
        out.push(c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn local_name(iri: &str) -> &str {
    iri.rsplit(['#', '/', ':']).next().unwrap_or(iri)
}

fn lit(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn ontology_iri(ns: &str) -> String {
    ns.trim_end_matches(['#', '/', ':']).to_string()
}

/// "1", "0..1", "1..*", "many", "one or more" → (min, max).
pub fn parse_cardinality(s: &str) -> Option<(u32, Option<u32>)> {
    let s = s.trim().to_lowercase();
    let num = |w: &str| -> Option<u32> {
        match w.trim() {
            "zero" | "no" => Some(0),
            "one" | "a" | "an" | "exactly one" => Some(1),
            "two" => Some(2),
            w => w.parse().ok(),
        }
    };
    match s.as_str() {
        "*" | "many" | "n" | "0..*" | "0..n" | "zero or more" | "any" => return Some((0, None)),
        "one or more" | "at least one" | "1..*" | "1..n" | "+" => return Some((1, None)),
        "optional" | "zero or one" | "at most one" | "0..1" => return Some((0, Some(1))),
        _ => {}
    }
    if let Some((a, b)) = s.split_once("..") {
        let min = num(a)?;
        let max = if matches!(b.trim(), "*" | "n" | "many") {
            None
        } else {
            Some(num(b)?)
        };
        return Some((min, max));
    }
    num(&s).map(|n| (n, Some(n)))
}

fn format_cardinality(min: u32, max: Option<u32>) -> String {
    match max {
        Some(m) if m == min => min.to_string(),
        Some(m) => format!("{min}..{m}"),
        None => format!("{min}..*"),
    }
}

// ---------------------------------------------------------------------------
// export
// ---------------------------------------------------------------------------

const RESERVED_PREFIXES: [&str; 8] = ["rdf", "rdfs", "owl", "xsd", "skos", "dcterms", "spec", "m"];

struct Names {
    /// context id → prefix
    prefixes: BTreeMap<String, String>,
    /// term id → prefixed name
    terms: HashMap<String, String>,
    /// (term id, relation index) → prefixed property name
    props: HashMap<(String, usize), String>,
}

fn names(model: &Model) -> Names {
    let mut prefixes = BTreeMap::new();
    let mut used: HashSet<String> = RESERVED_PREFIXES.iter().map(|s| s.to_string()).collect();
    for c in &model.contexts {
        let mut p: String =
            c.id.chars()
                .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
                .collect();
        if !p.chars().next().is_some_and(|ch| ch.is_ascii_alphabetic()) {
            p = format!("c{p}");
        }
        p = p.trim_end_matches(['-', '_']).to_string();
        let base = p.clone();
        let mut n = 2;
        while !used.insert(p.clone()) {
            p = format!("{base}{n}");
            n += 1;
        }
        prefixes.insert(c.id.clone(), p);
    }
    let prefix_of = |ctx: &Option<String>| -> String { ctx.as_ref().and_then(|c| prefixes.get(c)).cloned().unwrap_or_else(|| "m".into()) };
    let mut terms = HashMap::new();
    let mut taken: HashSet<String> = HashSet::new();
    for t in &model.terms {
        let p = prefix_of(&t.context);
        let base = pascal(&t.name);
        let mut name = format!("{p}:{base}");
        let mut n = 2;
        while !taken.insert(name.clone()) {
            name = format!("{p}:{base}{n}");
            n += 1;
        }
        terms.insert(t.id.clone(), name);
    }
    let mut props = HashMap::new();
    for t in &model.terms {
        let p = prefix_of(&t.context);
        let from_local = lower_first(&pascal(&t.name));
        for (i, r) in t.relations.iter().enumerate() {
            let to_local = model.term(&r.to).map(|o| pascal(&o.name)).unwrap_or_default();
            let mut name = format!("{p}:{from_local}{}", pascal(&r.verb));
            if taken.contains(&name) {
                name = format!("{p}:{from_local}{}{to_local}", pascal(&r.verb));
            }
            let base = name.clone();
            let mut n = 2;
            while !taken.insert(name.clone()) {
                name = format!("{base}{n}");
                n += 1;
            }
            props.insert((t.id.clone(), i), name);
        }
    }
    Names { prefixes, terms, props }
}

/// Write a statement block: `subject p1 o1 ; p2 o2 .`
fn block(out: &mut String, subject: &str, props: &[(String, String)]) {
    if props.is_empty() {
        return;
    }
    let _ = write!(out, "{subject}");
    for (i, (p, o)) in props.iter().enumerate() {
        let sep = if i == 0 { " " } else { " ;\n    " };
        let _ = write!(out, "{sep}{p} {o}");
    }
    out.push_str(" .\n\n");
}

fn kind_class(k: Kind) -> &'static str {
    match k {
        Kind::Person => "spec:Person",
        Kind::System => "spec:SoftwareSystem",
        Kind::Container => "spec:Container",
        Kind::Component => "spec:Component",
    }
}

/// The whole model as Turtle (vocabulary included, so the file stands alone).
pub fn export(model: &Model) -> String {
    let n = names(model);
    let base = model.namespace_base();
    let model_ont = format!("<{}>", ontology_iri(&base));
    let ctx_ont = |id: &str| format!("<{}>", ontology_iri(&model.context_namespace(id)));
    let term_ref = |id: &str| n.terms.get(id).cloned().unwrap_or_else(|| lit(id));

    let mut out = String::new();
    out.push_str(VOCABULARY);
    out.push_str("\n# =========================================================================\n");
    let _ = writeln!(out, "# {} — exported by speculos", model.name);
    out.push_str("# =========================================================================\n\n");
    let _ = writeln!(out, "@prefix m: <{base}> .");
    for c in &model.contexts {
        let _ = writeln!(out, "@prefix {}: <{}> .", n.prefixes[&c.id], model.context_namespace(&c.id));
    }
    out.push('\n');

    let mut props = vec![("a".into(), "owl:Ontology".into()), ("rdfs:label".into(), lit(&model.name))];
    if let Some(d) = &model.description {
        props.push(("dcterms:description".into(), lit(d)));
    }
    block(&mut out, &model_ont, &props);

    let term_block = |out: &mut String, t: &Term| {
        let me = &n.terms[&t.id];
        let mut p: Vec<(String, String)> = vec![
            ("a".into(), "owl:Class".into()),
            ("rdfs:subClassOf".into(), format!("spec:{}", t.kind.owl_class())),
        ];
        if let Some(parent) = &t.is_a {
            p.push(("rdfs:subClassOf".into(), term_ref(parent)));
        }
        for (i, r) in t.relations.iter().enumerate() {
            if let Some((min, max)) = r.cardinality.as_deref().and_then(parse_cardinality) {
                let prop = &n.props[&(t.id.clone(), i)];
                let on = format!("owl:onProperty {prop} ; owl:onClass {}", term_ref(&r.to));
                let restriction = |what: &str, v: u32| format!("[ a owl:Restriction ; {on} ; owl:{what} \"{v}\"^^xsd:nonNegativeInteger ]");
                if max == Some(min) {
                    p.push(("rdfs:subClassOf".into(), restriction("qualifiedCardinality", min)));
                } else {
                    if min > 0 {
                        p.push(("rdfs:subClassOf".into(), restriction("minQualifiedCardinality", min)));
                    }
                    if let Some(m) = max {
                        p.push(("rdfs:subClassOf".into(), restriction("maxQualifiedCardinality", m)));
                    }
                }
            }
        }
        p.push((
            "rdfs:isDefinedBy".into(),
            t.context.as_deref().map(ctx_ont).unwrap_or_else(|| model_ont.clone()),
        ));
        p.push(("spec:term".into(), lit(&t.id)));
        p.push(("rdfs:label".into(), lit(&t.name)));
        p.push(("skos:prefLabel".into(), lit(&t.name)));
        for a in &t.aliases {
            p.push(("skos:altLabel".into(), lit(a)));
        }
        for a in &t.avoid {
            p.push(("spec:avoidLabel".into(), lit(a)));
        }
        if let Some(d) = &t.definition {
            p.push(("skos:definition".into(), lit(d)));
        }
        if let Some(a) = &t.aggregate {
            p.push(("spec:partOfAggregate".into(), term_ref(a)));
        }
        for m in &t.maps_to {
            p.push(("skos:closeMatch".into(), term_ref(m)));
        }
        for e in &t.implemented_by {
            p.push(("spec:implementedBy".into(), format!("<{base}{e}>")));
        }
        block(out, me, &p);
        for (i, r) in t.relations.iter().enumerate() {
            let mut q: Vec<(String, String)> = vec![
                ("a".into(), "owl:ObjectProperty".into()),
                ("rdfs:label".into(), lit(&r.verb)),
                ("rdfs:domain".into(), me.clone()),
                ("rdfs:range".into(), term_ref(&r.to)),
            ];
            if let Some(c) = &r.cardinality {
                q.push(("spec:cardinality".into(), lit(c)));
            }
            q.push((
                "rdfs:isDefinedBy".into(),
                t.context.as_deref().map(ctx_ont).unwrap_or_else(|| model_ont.clone()),
            ));
            block(out, &n.props[&(t.id.clone(), i)], &q);
        }
    };

    for c in &model.contexts {
        let _ = writeln!(out, "# ---- bounded context: {} ----\n", c.name);
        let mut p: Vec<(String, String)> = vec![
            ("a".into(), "owl:Ontology , spec:BoundedContext".into()),
            ("rdfs:label".into(), lit(&c.name)),
            ("spec:term".into(), lit(&c.id)),
            ("spec:subdomainType".into(), format!("spec:{}", cap(c.subdomain.as_str()))),
        ];
        if let Some(d) = &c.description {
            p.push(("dcterms:description".into(), lit(d)));
        }
        if let Some(t) = &c.team {
            p.push(("spec:team".into(), lit(t)));
        }
        block(&mut out, &ctx_ont(&c.id), &p);
        for t in model.terms.iter().filter(|t| t.context.as_deref() == Some(c.id.as_str())) {
            term_block(&mut out, t);
        }
    }
    let loose: Vec<&Term> = model.terms.iter().filter(|t| t.context.is_none()).collect();
    if !loose.is_empty() {
        out.push_str("# ---- terms outside any bounded context ----\n\n");
        for t in loose {
            term_block(&mut out, t);
        }
    }

    if !model.context_map.is_empty() {
        out.push_str("# ---- context map ----\n\n");
        for r in &model.context_map {
            let mut p: Vec<(String, String)> = vec![
                ("a".into(), "spec:ContextRelationship".into()),
                ("spec:upstream".into(), ctx_ont(&r.upstream)),
                ("spec:downstream".into(), ctx_ont(&r.downstream)),
            ];
            if !r.patterns.is_empty() {
                p.push((
                    "spec:pattern".into(),
                    r.patterns
                        .iter()
                        .map(|p| format!("spec:{}", pascal(p.as_str())))
                        .collect::<Vec<_>>()
                        .join(" , "),
                ));
            }
            if let Some(d) = &r.description {
                p.push(("dcterms:description".into(), lit(d)));
            }
            block(&mut out, &format!("<{base}map-{}-{}>", r.upstream, r.downstream), &p);
        }
    }

    if !model.elements.is_empty() {
        out.push_str("# ---- architecture elements ----\n\n");
        for e in &model.elements {
            let mut p: Vec<(String, String)> = vec![("a".into(), kind_class(e.kind).into()), ("rdfs:label".into(), lit(&e.name))];
            if let Some(par) = &e.parent {
                p.push(("spec:partOf".into(), format!("<{base}{par}>")));
            }
            if e.kind == Kind::Container || e.kind == Kind::Component {
                p.push(("spec:archetype".into(), lit(e.archetype_or_default())));
            }
            if let Some(t) = &e.technology {
                p.push(("spec:technology".into(), lit(t)));
            }
            if let Some(c) = &e.context {
                p.push(("spec:boundedContext".into(), ctx_ont(c)));
            }
            if let Some(d) = &e.description {
                p.push(("dcterms:description".into(), lit(d)));
            }
            block(&mut out, &format!("<{base}{}>", e.id), &p);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// import
// ---------------------------------------------------------------------------

type Key = String;

fn key(t: &RdfTerm) -> Option<Key> {
    match t {
        RdfTerm::NamedNode(n) => Some(n.as_str().to_string()),
        RdfTerm::BlankNode(b) => Some(format!("_:{}", b.as_str())),
        _ => None,
    }
}

struct Graph {
    by_subject: HashMap<Key, Vec<(String, RdfTerm)>>,
    order: Vec<Key>,
}

impl Graph {
    fn parse(src: &str) -> Result<Graph, String> {
        let mut by_subject: HashMap<Key, Vec<(String, RdfTerm)>> = HashMap::new();
        let mut order = vec![];
        for t in oxttl::TurtleParser::new().for_slice(src.as_bytes()) {
            let t = t.map_err(|e| format!("Turtle: {e}"))?;
            let s = match &t.subject {
                oxrdf::NamedOrBlankNode::NamedNode(n) => n.as_str().to_string(),
                oxrdf::NamedOrBlankNode::BlankNode(b) => format!("_:{}", b.as_str()),
            };
            let entry = by_subject.entry(s.clone()).or_default();
            if entry.is_empty() {
                order.push(s);
            }
            entry.push((t.predicate.as_str().to_string(), t.object));
        }
        Ok(Graph { by_subject, order })
    }
    fn objects<'a>(&'a self, s: &str, p: &'a str) -> impl Iterator<Item = &'a RdfTerm> + 'a {
        self.by_subject
            .get(s)
            .into_iter()
            .flatten()
            .filter(move |(q, _)| q == p)
            .map(|(_, o)| o)
    }
    fn iris(&self, s: &str, p: &str) -> Vec<Key> {
        self.objects(s, p).filter_map(key).collect()
    }
    fn literals(&self, s: &str, p: &str) -> Vec<String> {
        self.objects(s, p)
            .filter_map(|o| match o {
                RdfTerm::Literal(l) => Some(l.value().to_string()),
                _ => None,
            })
            .collect()
    }
    fn literal(&self, s: &str, ps: &[&str]) -> Option<String> {
        ps.iter().find_map(|p| self.literals(s, p).into_iter().next())
    }
    fn has_type(&self, s: &str, class: &str) -> bool {
        self.objects(s, RDF_TYPE)
            .any(|o| matches!(o, RdfTerm::NamedNode(n) if n.as_str() == class))
    }
    fn subjects_of_type(&self, class: &str) -> Vec<Key> {
        self.order
            .iter()
            .filter(|s| !s.starts_with("_:") && self.has_type(s, class))
            .cloned()
            .collect()
    }
}

fn p(ns: &str, local: &str) -> String {
    format!("{ns}{local}")
}

/// Turn a Turtle document into speculos operations. `context` names the
/// bounded context for terms whose ontology doesn't say (created if needed).
pub fn import(model: &Model, src: &str, context: Option<&str>) -> Result<Vec<Op>, String> {
    let g = Graph::parse(src)?;
    let label_props = [p(SKOS, "prefLabel"), p(RDFS, "label")];
    let label_of = |s: &str| -> String {
        g.literal(s, &label_props.iter().map(String::as_str).collect::<Vec<_>>())
            .unwrap_or_else(|| decamel(local_name(s)))
    };
    let desc_props = [p(DCTERMS, "description"), p(RDFS, "comment")];
    let desc_of = |s: &str| g.literal(s, &desc_props.iter().map(String::as_str).collect::<Vec<_>>());
    let vocab = |s: &str| s.starts_with("urn:speculos:vocabulary") || s.starts_with(OWL) || s.starts_with(RDFS) || s.starts_with(SKOS);

    let mut ops = vec![];
    let mut ctx_ids: HashMap<Key, String> = HashMap::new();
    let mut known_ctx: HashSet<String> = model.contexts.iter().map(|c| c.id.clone()).collect();

    // bounded contexts
    for c in g.subjects_of_type(&p(SPEC, "BoundedContext")) {
        let name = label_of(&c);
        let id = g.literal(&c, &[&p(SPEC, "term")]).unwrap_or_else(|| slugify(&name));
        let subdomain = g
            .iris(&c, &p(SPEC, "subdomainType"))
            .first()
            .and_then(|t| local_name(t).parse::<SubdomainType>().ok());
        let ns_default = format!("{}{}#", model.namespace_base(), id);
        let iri_ns = format!("{c}#");
        ops.push(Op::Context {
            id: Some(id.clone()),
            name,
            subdomain,
            description: desc_of(&c),
            team: g.literal(&c, &[&p(SPEC, "team")]),
            namespace: if iri_ns != ns_default && !c.starts_with("urn:speculos:") {
                Some(iri_ns)
            } else {
                None
            },
        });
        known_ctx.insert(id.clone());
        ctx_ids.insert(c, id);
    }

    // fallback context: --context, else a lone foreign ontology
    let fallback: Option<String> = match context {
        Some(c) => Some(match resolve_context(model, c) {
            Ok(id) => id,
            Err(_) => {
                let id = slugify(c);
                if !known_ctx.contains(&id) {
                    ops.push(Op::Context {
                        id: Some(id.clone()),
                        name: c.trim().to_string(),
                        subdomain: None,
                        description: None,
                        team: None,
                        namespace: None,
                    });
                    known_ctx.insert(id.clone());
                }
                id
            }
        }),
        None if ctx_ids.is_empty() => {
            let onts: Vec<Key> = g.subjects_of_type(&p(OWL, "Ontology")).into_iter().filter(|o| !vocab(o)).collect();
            match onts.as_slice() {
                [o] => {
                    let name = g
                        .literal(o, &[&p(RDFS, "label"), &p(DCTERMS, "title")])
                        .unwrap_or_else(|| decamel(local_name(o)));
                    let id = slugify(&name);
                    if !known_ctx.contains(&id) {
                        ops.push(Op::Context {
                            id: Some(id.clone()),
                            name,
                            subdomain: None,
                            description: desc_of(o),
                            team: None,
                            namespace: Some(format!("{}#", ontology_iri(o))),
                        });
                    }
                    Some(id)
                }
                _ => None,
            }
        }
        None => None,
    };

    // terms: OWL classes and SKOS concepts
    let mut classes: Vec<Key> = g.subjects_of_type(&p(OWL, "Class"));
    for c in g
        .subjects_of_type(&p(SKOS, "Concept"))
        .into_iter()
        .chain(g.subjects_of_type(&p(RDFS, "Class")))
    {
        if !classes.contains(&c) {
            classes.push(c);
        }
    }
    classes.retain(|c| !vocab(c));
    let mut term_ids: HashMap<Key, String> = HashMap::new();
    let mut term_ctx: HashMap<Key, Option<String>> = HashMap::new();
    for c in &classes {
        let ctx = g
            .iris(c, &p(RDFS, "isDefinedBy"))
            .iter()
            .find_map(|o| ctx_ids.get(o).cloned())
            .or_else(|| fallback.clone());
        let name = label_of(c);
        let id = g
            .literal(c, &[&p(SPEC, "term")])
            .unwrap_or_else(|| new_term_id(ctx.as_deref(), &name));
        term_ids.insert(c.clone(), id);
        term_ctx.insert(c.clone(), ctx);
    }

    let mut second = vec![];
    for c in &classes {
        let id = term_ids[c].clone();
        let name = label_of(c);
        let supers = g.iris(c, &p(RDFS, "subClassOf"));
        let kind = supers.iter().find_map(|s| {
            s.strip_prefix(SPEC)
                .and_then(|l| TermKind::ALL.into_iter().find(|k| k.owl_class() == l))
        });
        let mut aliases = g.literals(c, &p(SKOS, "altLabel"));
        let mut avoid = g.literals(c, &p(SPEC, "avoidLabel"));
        if avoid.is_empty() {
            avoid = g.literals(c, &p(SKOS, "hiddenLabel"));
        }
        aliases.retain(|a| a != &name);
        let implemented_by: Vec<String> = g
            .iris(c, &p(SPEC, "implementedBy"))
            .iter()
            .map(|e| local_name(e).to_string())
            .filter(|e| model.element(e).is_some())
            .collect();
        ops.push(Op::Define {
            id: Some(id.clone()),
            name: name.clone(),
            context: term_ctx[c].clone(),
            kind,
            definition: g.literal(c, &[&p(SKOS, "definition"), &p(RDFS, "comment")]),
            aliases,
            avoid,
            aggregate: None,
            is_a: None,
            maps_to: vec![],
            implemented_by,
        });
        let is_a = supers
            .iter()
            .chain(g.iris(c, &p(SKOS, "broader")).iter())
            .find_map(|s| term_ids.get(s).cloned());
        let aggregate = g.iris(c, &p(SPEC, "partOfAggregate")).iter().find_map(|s| term_ids.get(s).cloned());
        let maps_to: Vec<String> = [p(SKOS, "closeMatch"), p(SKOS, "exactMatch")]
            .iter()
            .flat_map(|q| g.iris(c, q))
            .filter_map(|s| term_ids.get(&s).cloned())
            .collect();
        if is_a.is_some() || aggregate.is_some() || !maps_to.is_empty() {
            second.push(Op::Define {
                id: Some(id),
                name,
                context: None,
                kind: None,
                definition: None,
                aliases: vec![],
                avoid: vec![],
                aggregate,
                is_a,
                maps_to,
                implemented_by: vec![],
            });
        }
    }
    ops.extend(second);

    // associations
    for prop in g.subjects_of_type(&p(OWL, "ObjectProperty")) {
        if vocab(&prop) {
            continue;
        }
        let (Some(d), Some(r)) = (
            g.iris(&prop, &p(RDFS, "domain")).into_iter().next(),
            g.iris(&prop, &p(RDFS, "range")).into_iter().next(),
        ) else {
            continue;
        };
        let (Some(from), Some(to)) = (term_ids.get(&d), term_ids.get(&r)) else {
            continue;
        };
        let verb = g.literal(&prop, &[&p(SPEC, "verb"), &p(RDFS, "label")]).unwrap_or_else(|| {
            let l = local_name(&prop);
            let dl = lower_first(&pascal(&label_of(&d)));
            decamel(l.strip_prefix(&dl).filter(|s| !s.is_empty()).unwrap_or(l)).to_lowercase()
        });
        let cardinality = g
            .literal(&prop, &[&p(SPEC, "cardinality")])
            .or_else(|| restriction_cardinality(&g, &d, &prop));
        ops.push(Op::RelateTerms {
            from: from.clone(),
            verb,
            to: to.clone(),
            cardinality,
        });
    }

    // context map
    for rel in g.order.iter().filter(|s| g.has_type(s, &p(SPEC, "ContextRelationship"))) {
        let end = |q: &str| g.iris(rel, &p(SPEC, q)).first().and_then(|c| ctx_ids.get(c).cloned());
        if let (Some(u), Some(d)) = (end("upstream"), end("downstream")) {
            let patterns = g
                .iris(rel, &p(SPEC, "pattern"))
                .iter()
                .filter_map(|x| local_name(x).parse::<ContextPattern>().ok())
                .collect();
            ops.push(Op::MapContexts {
                upstream: u,
                downstream: d,
                patterns,
                description: desc_of(rel),
            });
        }
    }
    if ops.is_empty() {
        return Err("no bounded contexts, classes or concepts found".into());
    }
    Ok(ops)
}

fn restriction_cardinality(g: &Graph, class: &str, prop: &str) -> Option<String> {
    let mut min = None;
    let mut max = None;
    for r in g.iris(class, &p(RDFS, "subClassOf")) {
        if !g.iris(&r, &p(OWL, "onProperty")).iter().any(|x| x == prop) {
            continue;
        }
        let num = |q: &str| g.literals(&r, &p(OWL, q)).first().and_then(|v| v.parse::<u32>().ok());
        if let Some(n) = num("qualifiedCardinality").or_else(|| num("cardinality")) {
            min = Some(n);
            max = Some(n);
        }
        if let Some(n) = num("minQualifiedCardinality").or_else(|| num("minCardinality")) {
            min = Some(n);
        }
        if let Some(n) = num("maxQualifiedCardinality").or_else(|| num("maxCardinality")) {
            max = Some(n);
        }
    }
    if min.is_none() && max.is_none() {
        return None;
    }
    Some(format_cardinality(min.unwrap_or(0), max))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{apply_all, parse_ops};

    fn shop() -> Model {
        let ops = parse_ops(
            r#"[
          {"op":"add","kind":"system","name":"Shop"},
          {"op":"add","kind":"container","name":"Order Service","in":"shop","type":"service"},
          {"op":"context","name":"Sales","type":"core","description":"Taking \"orders\""},
          {"op":"context","name":"Billing","type":"generic"},
          {"op":"mapContexts","upstream":"sales","downstream":"billing","patterns":["open-host-service","published-language"]},
          {"op":"define","name":"Order","context":"sales","kind":"aggregate","definition":"A customer's request to buy","avoid":["basket"],"aliases":["Purchase"],"implementedBy":["order service"]},
          {"op":"define","name":"Order Line","context":"sales","kind":"entity","aggregate":"order"},
          {"op":"define","name":"Rush Order","context":"sales","isA":"order"},
          {"op":"relateTerms","from":"order","verb":"contains","to":"order line","cardinality":"1..*"},
          {"op":"relateTerms","from":"order line","verb":"refers to","to":"rush order","cardinality":"0..1"},
          {"op":"define","name":"Order","context":"billing","kind":"value-object","mapsTo":["sales.order"]}
        ]"#,
        )
        .unwrap();
        apply_all(&Model::new("Shop"), &ops)
            .map_err(|(i, e)| format!("{i}: {e}"))
            .unwrap()
            .0
    }

    #[test]
    fn names() {
        assert_eq!(pascal("order line"), "OrderLine");
        assert_eq!(decamel("OrderLine"), "Order Line");
        assert_eq!(decamel("orderContains"), "order Contains");
        assert_eq!(decamel("HTTPRequest"), "HTTP Request");
        assert_eq!(parse_cardinality("1..*"), Some((1, None)));
        assert_eq!(parse_cardinality("one or more"), Some((1, None)));
        assert_eq!(parse_cardinality("3"), Some((3, Some(3))));
    }

    #[test]
    fn export_is_valid_turtle_and_deterministic() {
        let m = shop();
        let ttl = export(&m);
        assert_eq!(ttl, export(&m));
        let g = Graph::parse(&ttl).expect("valid turtle");
        let order = "urn:speculos:shop:sales#Order";
        assert!(g.has_type(order, &p(OWL, "Class")));
        assert_eq!(g.iris(order, &p(RDFS, "subClassOf"))[0], p(SPEC, "Aggregate"));
        assert_eq!(g.literals(order, &p(SPEC, "avoidLabel")), vec!["basket"]);
        assert!(ttl.contains("sales:orderContains a owl:ObjectProperty"));
        assert!(ttl.contains("owl:minQualifiedCardinality \"1\"^^xsd:nonNegativeInteger"));
        assert!(ttl.contains("skos:closeMatch sales:Order"));
    }

    #[test]
    fn roundtrip() {
        let m = shop();
        let ops = import(&Model::new("Shop"), &export(&m), None).unwrap();
        let (back, _) = apply_all(&Model::new("Shop"), &ops)
            .map_err(|(i, e)| format!("{i}: {e} in {:?}", ops[i]))
            .unwrap();
        assert_eq!(back.contexts, m.contexts);
        assert_eq!(back.context_map, m.context_map);
        let mut a = m.terms.clone();
        for t in &mut a {
            t.implemented_by.clear(); // elements are not imported into an empty model
        }
        assert_eq!(back.terms, a);
    }

    #[test]
    fn imports_foreign_skos() {
        let src = r#"
            @prefix skos: <http://www.w3.org/2004/02/skos/core#> .
            @prefix owl: <http://www.w3.org/2002/07/owl#> .
            @prefix ex: <https://example.org/fleet#> .
            <https://example.org/fleet> a owl:Ontology ; <http://www.w3.org/2000/01/rdf-schema#label> "Fleet" .
            ex:Vehicle a skos:Concept ; skos:prefLabel "Vehicle" ; skos:definition "Anything we rent out" .
            ex:Van a skos:Concept ; skos:broader ex:Vehicle ; skos:altLabel "Transporter" .
        "#;
        let ops = import(&Model::new("x"), src, None).unwrap();
        let (m, _) = apply_all(&Model::new("x"), &ops).unwrap();
        assert_eq!(m.contexts[0].id, "fleet");
        let van = m.term("fleet.van").unwrap();
        assert_eq!(van.is_a.as_deref(), Some("fleet.vehicle"));
        assert_eq!(van.aliases, vec!["Transporter"]);
    }
}
