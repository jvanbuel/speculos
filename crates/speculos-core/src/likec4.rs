//! A model stored as a folder of [LikeC4](https://likec4.dev) files.
//!
//! Speculos writes a subset of the LikeC4 DSL and reads that subset back,
//! plus the usual hand-written variations (kind before id, nested
//! relationships with an implicit source, names resolved from the enclosing
//! element). Anything it cannot store is an error naming the file and line,
//! never skipped.
//!
//! Layout, unless an element already lives in another file:
//!
//! - `likec4.config.json`: model name (`title`), description and namespace (`metadata`)
//! - `specification.c4`: element kinds, relationship kinds and tags
//! - `model/<id>.c4`: one top-level element with everything inside it and the
//!   relationships that start there
//! - `domain/<id>.c4`: one bounded context with its terms and the context-map
//!   relationships it is upstream of; `domain/terms.c4` for terms outside a context
//! - `flows/<id>.c4`: one flow as a dynamic view
//! - `views/speculos.c4`: a static view for the landscape and for each element
//!   with children, so LikeC4's own tools (preview, PNG and draw.io export)
//!   show the levels speculos draws. Rewritten on every save; put your own
//!   views in another file.
//!
//! Speculos rewrites the `model` blocks and dynamic views of every file it
//! reads; comments inside them are lost. Other blocks (static views,
//! deployment, specification outside `specification.c4`) are kept as written.
//!
//! Mapping: element and relationship fields LikeC4 has (title, description,
//! technology, icon, tags) map directly; the rest goes into `metadata`.
//! Bounded contexts and terms are elements of kind `context` and `term`.
//! An id LikeC4 cannot use (a keyword, a leading digit, a clash with a
//! bounded context) is written escaped, with the real id in `metadata { id }`.

use crate::format::{relationship_id, FormatError};
use crate::model::{
    slugify, BoundedContext, ContextPattern, ContextRelation, Element, Flow, FlowStep, Interaction, Kind, Model, Relationship, Status,
    SubdomainType, Term, TermKind, TermRelation,
};
use serde::{de::DeserializeOwned, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

/// The LikeC4 project file. Holds the model name, description and namespace.
pub const CONFIG: &str = "likec4.config.json";
const SPEC_FILE: &str = "specification.c4";
/// Static views speculos generates, one per level it draws. Rewritten on every save.
const VIEWS_FILE: &str = "views/speculos.c4";
const HEADER: &str =
    "// Written by speculos. It rewrites the model blocks and dynamic views in this file; comments inside them are lost.\n";

/// Words the LikeC4 1.61 grammar does not accept as an identifier.
const RESERVED: &[&str] = &[
    "and",
    "autoLayout",
    "border",
    "BottomTop",
    "color",
    "deploymentNode",
    "description",
    "descriptionFile",
    "dynamic",
    "dynamicPredicateGroup",
    "exclude",
    "extend",
    "extends",
    "from",
    "global",
    "head",
    "icon",
    "iconColor",
    "iconPosition",
    "icons",
    "iconSize",
    "import",
    "include",
    "includeAncestors",
    "instanceOf",
    "is",
    "it",
    "kind",
    "LeftRight",
    "likec4lib",
    "line",
    "link",
    "metadata",
    "multiple",
    "navigateTo",
    "not",
    "notation",
    "notes",
    "of",
    "opacity",
    "or",
    "order",
    "padding",
    "predicate",
    "predicateGroup",
    "rank",
    "rgb",
    "rgba",
    "RightLeft",
    "shape",
    "size",
    "sizing",
    "specification",
    "style",
    "styleGroup",
    "summary",
    "tag",
    "tail",
    "technology",
    "textSize",
    "this",
    "title",
    "TopBottom",
    "variant",
    "view",
    "views",
    "where",
    "with",
];

/// Names of LikeC4's built-in `tech:` icons (version 1.61).
const TECH_ICONS: &str = include_str!("likec4_tech_icons.txt");

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Id(String),
    Str(String),
    /// The rest of the line after `icon`.
    Raw(String),
    Sym(&'static str),
    /// Any other character; only valid inside blocks speculos keeps as written.
    Other(char),
}

#[derive(Debug, Clone)]
struct Token {
    tok: Tok,
    line: usize,
    start: usize,
    end: usize,
}

const SYMS: [&str; 14] = ["<->", "]->", "->", "-[", "{", "}", "[", "]", "=", ",", ";", ":", ".", "#"];

fn lex(file: &str, src: &str) -> Result<Vec<Token>, FormatError> {
    let b = src.as_bytes();
    let err = |line: usize, m: &str| FormatError::Invalid(format!("{file}:{line}: {m}"));
    let (mut i, mut line, mut out) = (0, 1, vec![]);
    'outer: while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let rest = &src[i..];
        if rest.starts_with("//") {
            i += rest.find('\n').unwrap_or(rest.len());
            continue;
        }
        if rest.starts_with("/*") {
            let n = rest.find("*/").ok_or_else(|| err(line, "unclosed comment"))?;
            line += rest[..n].matches('\n').count();
            i += n + 2;
            continue;
        }
        let start = i;
        if c == b'"' || c == b'\'' {
            let quote = if rest.starts_with("'''") || rest.starts_with("\"\"\"") {
                &rest[..3]
            } else {
                &rest[..1]
            };
            let first = line;
            i += quote.len();
            let mut s = String::new();
            loop {
                if src[i..].starts_with(quote) {
                    i += quote.len();
                    break;
                }
                let ch = src[i..].chars().next().ok_or_else(|| err(first, "unclosed string"))?;
                i += ch.len_utf8();
                if ch == '\\' {
                    let n = src[i..].chars().next().ok_or_else(|| err(first, "unclosed string"))?;
                    i += n.len_utf8();
                    line += usize::from(n == '\n');
                    s.push(match n {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        other => other,
                    });
                    continue;
                }
                line += usize::from(ch == '\n');
                s.push(ch);
            }
            out.push(Token {
                tok: Tok::Str(s),
                line: first,
                start,
                end: i,
            });
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            while i < b.len()
                && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || (b[i] == b'-' && !matches!(b.get(i + 1), Some(b'>' | b'['))))
            {
                i += 1;
            }
            let word = &src[start..i];
            out.push(Token {
                tok: Tok::Id(word.to_string()),
                line,
                start,
                end: i,
            });
            if word == "icon" {
                let eol = src[i..].find('\n').map_or(b.len(), |n| i + n);
                let mut raw = &src[i..eol];
                if let Some(n) = raw.find(" //") {
                    raw = &raw[..n];
                }
                let raw = raw.trim().trim_end_matches(';').trim();
                if !raw.is_empty() && !raw.starts_with('{') {
                    out.push(Token {
                        tok: Tok::Raw(raw.to_string()),
                        line,
                        start: i,
                        end: eol,
                    });
                    i = eol;
                }
            }
            continue;
        }
        for s in SYMS {
            if rest.starts_with(s) {
                i += s.len();
                out.push(Token {
                    tok: Tok::Sym(s),
                    line,
                    start,
                    end: i,
                });
                continue 'outer;
            }
        }
        let ch = rest.chars().next().unwrap_or('?');
        i += ch.len_utf8();
        out.push(Token {
            tok: Tok::Other(ch),
            line,
            start,
            end: i,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Parser: one file into raw elements, relationships and flows
// ---------------------------------------------------------------------------

type Meta = Vec<(String, MetaValue, usize)>;

#[derive(Debug, Clone, PartialEq)]
enum MetaValue {
    One(String),
    Many(Vec<String>),
}

impl MetaValue {
    fn list(&self) -> Vec<String> {
        match self {
            MetaValue::One(s) => vec![s.clone()],
            MetaValue::Many(v) => v.clone(),
        }
    }
}

#[derive(Debug, Default)]
struct RawElement {
    c4id: String,
    kind: String,
    parent: Option<usize>,
    title: Option<String>,
    /// Read as the description when there is none (speculos has no summary).
    summary: Option<String>,
    description: Option<String>,
    technology: Option<String>,
    icon: Option<String>,
    tags: Vec<String>,
    meta: Meta,
    file: String,
    line: usize,
}

#[derive(Debug)]
struct RawRelation {
    /// The element whose body holds this relationship (names resolve from here).
    scope: Option<usize>,
    /// `None`: the enclosing element.
    from: Option<Vec<String>>,
    to: Vec<String>,
    kind: Option<String>,
    title: Option<String>,
    technology: Option<String>,
    tags: Vec<String>,
    meta: Meta,
    file: String,
    line: usize,
}

/// `from -> to "label"` at a line.
type RawStep = (Vec<String>, Vec<String>, Option<String>, usize);

#[derive(Debug)]
struct RawFlow {
    id: String,
    title: Option<String>,
    description: Option<String>,
    steps: Vec<RawStep>,
    file: String,
}

/// What one file holds, besides the elements and relationships.
#[derive(Debug, Default)]
struct FileInfo {
    /// Top-level blocks speculos keeps as written.
    kept: Vec<String>,
    /// Statements of `views` blocks other than dynamic views, kept as written.
    kept_views: Vec<String>,
    /// `kind name` pairs declared in a kept `specification` block.
    declared: BTreeSet<String>,
    /// True when the file had a model block or a dynamic view.
    generated: bool,
}

#[derive(Debug, Default)]
struct Parsed {
    elements: Vec<RawElement>,
    relations: Vec<RawRelation>,
    flows: Vec<RawFlow>,
    files: BTreeMap<String, FileInfo>,
}

struct Parser<'a> {
    toks: Vec<Token>,
    i: usize,
    file: &'a str,
    src: &'a str,
    out: &'a mut Parsed,
}

const TOP_LEVEL: [&str; 7] = ["model", "views", "specification", "deployment", "global", "likec4lib", "import"];

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.i).map(|t| &t.tok)
    }

    fn peek_at(&self, n: usize) -> Option<&Tok> {
        self.toks.get(self.i + n).map(|t| &t.tok)
    }

    fn line(&self) -> usize {
        self.toks.get(self.i).or(self.toks.last()).map_or(1, |t| t.line)
    }

    fn err(&self, m: impl std::fmt::Display) -> FormatError {
        FormatError::Invalid(format!("{}:{}: {m}", self.file, self.line()))
    }

    fn bump(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.i).map(|t| t.tok.clone());
        self.i += 1;
        t
    }

    fn is_sym(&self, s: &str) -> bool {
        matches!(self.peek(), Some(Tok::Sym(x)) if *x == s)
    }

    fn is_id(&self, s: &str) -> bool {
        matches!(self.peek(), Some(Tok::Id(x)) if x == s)
    }

    fn eat(&mut self, s: &str) -> bool {
        let yes = self.is_sym(s);
        if yes {
            self.i += 1;
        }
        yes
    }

    fn expect(&mut self, s: &str) -> Result<(), FormatError> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(self.err(format!("expected `{s}`, found {}", self.describe())))
        }
    }

    fn describe(&self) -> String {
        match self.peek() {
            None => "the end of the file".into(),
            Some(Tok::Id(s)) => format!("`{s}`"),
            Some(Tok::Str(_)) => "a string".into(),
            Some(Tok::Raw(s)) => format!("`{s}`"),
            Some(Tok::Sym(s)) => format!("`{s}`"),
            Some(Tok::Other(c)) => format!("`{c}`"),
        }
    }

    fn ident(&mut self) -> Result<String, FormatError> {
        match self.peek() {
            Some(Tok::Id(s)) => {
                let s = s.clone();
                self.i += 1;
                Ok(s)
            }
            _ => Err(self.err(format!("expected a name, found {}", self.describe()))),
        }
    }

    fn string(&mut self) -> Result<String, FormatError> {
        match self.peek() {
            Some(Tok::Str(s)) => {
                let s = s.clone();
                self.i += 1;
                Ok(s)
            }
            _ => Err(self.err(format!("expected a string, found {}", self.describe()))),
        }
    }

    fn opt_string(&mut self) -> Option<String> {
        if let Some(Tok::Str(s)) = self.peek() {
            let s = s.clone();
            self.i += 1;
            Some(s)
        } else {
            None
        }
    }

    /// A property value: `name "x"` or `name: "x"`.
    fn prop_string(&mut self) -> Result<String, FormatError> {
        self.eat(":");
        self.string()
    }

    /// `a.b.c`
    fn path(&mut self) -> Result<Vec<String>, FormatError> {
        let mut p = vec![self.ident()?];
        while self.is_sym(".") && matches!(self.peek_at(1), Some(Tok::Id(_))) {
            self.i += 1;
            p.push(self.ident()?);
        }
        Ok(p)
    }

    /// Skip one statement or balanced `{...}` group; return its source text.
    fn skip_statement(&mut self) -> Result<String, FormatError> {
        let start = self.toks[self.i].start;
        let first_line = self.line();
        let mut depth = 0usize;
        let mut end = start;
        while let Some(t) = self.toks.get(self.i) {
            if depth == 0 && self.i > 0 && t.line > first_line && end > start {
                if let Tok::Id(w) = &t.tok {
                    if TOP_LEVEL.contains(&w.as_str()) {
                        break;
                    }
                }
            }
            if depth == 0 && t.tok == Tok::Sym("}") {
                break;
            }
            end = t.end;
            self.i += 1;
            match t.tok {
                Tok::Sym("{") => depth += 1,
                Tok::Sym("}") => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
        }
        if depth > 0 {
            return Err(self.err("unclosed `{`"));
        }
        Ok(self.src[start..end].to_string())
    }

    fn file(&mut self) -> Result<(), FormatError> {
        let mut info = FileInfo::default();
        while let Some(t) = self.peek() {
            match t {
                Tok::Id(w) if w == "model" => {
                    self.i += 1;
                    self.expect("{")?;
                    info.generated = true;
                    while !self.eat("}") {
                        if self.peek().is_none() {
                            return Err(self.err("unclosed `model` block"));
                        }
                        self.model_item(None)?;
                    }
                }
                Tok::Id(w) if w == "views" => {
                    let start = self.i;
                    self.i += 1;
                    if !self.is_sym("{") {
                        // `views "title" {`, or something unusual: keep it as written.
                        self.i = start;
                        info.kept.push(self.skip_statement()?);
                        continue;
                    }
                    self.i += 1;
                    while !self.eat("}") {
                        if self.peek().is_none() {
                            return Err(self.err("unclosed `views` block"));
                        }
                        if self.is_id("dynamic") && matches!(self.peek_at(1), Some(Tok::Id(v)) if v == "view") {
                            // A dynamic view speculos cannot store as a flow
                            // (autoLayout, styles, parallel steps) is kept as written.
                            let start = self.i;
                            if self.flow().is_ok() {
                                info.generated = true;
                            } else {
                                self.i = start;
                                info.kept_views.push(self.skip_statement()?);
                            }
                        } else {
                            info.kept_views.push(self.skip_statement()?);
                        }
                    }
                }
                Tok::Id(w) if w == "specification" => {
                    let start = self.i;
                    let text = self.skip_statement()?;
                    let mut depth = 0;
                    for k in start..self.i {
                        match &self.toks[k].tok {
                            Tok::Sym("{") => depth += 1,
                            Tok::Sym("}") => depth -= 1,
                            Tok::Id(kw) if depth == 1 => {
                                if let Some(Tok::Id(name)) = self.toks.get(k + 1).map(|t| &t.tok) {
                                    if ["tag", "element", "relationship", "deploymentNode", "color"].contains(&kw.as_str()) {
                                        info.declared.insert(format!("{kw} {name}"));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    if self.file != SPEC_FILE {
                        info.kept.push(text);
                    }
                }
                Tok::Sym("}") => return Err(self.err("unexpected `}`")),
                _ => info.kept.push(self.skip_statement()?),
            }
        }
        self.out.files.insert(self.file.to_string(), info);
        Ok(())
    }

    /// An element, a relationship, or `extend` inside a model block or element body.
    fn model_item(&mut self, scope: Option<usize>) -> Result<(), FormatError> {
        if self.eat(";") {
            return Ok(());
        }
        if self.is_id("extend") {
            return Err(self.err("speculos does not read `extend` yet: write the additions in the element itself"));
        }
        if self.is_sym("->") || self.is_sym("-[") || self.is_sym("<->") {
            if scope.is_none() {
                return Err(self.err("a relationship at the top level needs a source"));
            }
            return self.relation(scope, None);
        }
        let line = self.line();
        let path = self.path()?;
        if self.is_sym("->") || self.is_sym("-[") || self.is_sym("<->") {
            return self.relation(scope, Some(path));
        }
        let (c4id, kind) = if self.eat("=") {
            if path.len() > 1 {
                return Err(self.err("an element name cannot contain `.`"));
            }
            (path[0].clone(), self.ident()?)
        } else if path.len() == 1 && matches!(self.peek(), Some(Tok::Id(_))) {
            let id = self.ident()?;
            (id, path[0].clone())
        } else {
            return Err(self.err(format!("expected an element or a relationship, found {}", self.describe())));
        };
        let el = RawElement {
            c4id,
            kind,
            parent: scope,
            title: self.opt_string(),
            summary: self.opt_string(),
            technology: self.opt_string(),
            file: self.file.to_string(),
            line,
            ..Default::default()
        };
        // Pushed before the body, so nested elements can point at it.
        let idx = self.out.elements.len();
        self.out.elements.push(el);
        if !self.eat("{") {
            return Ok(());
        }
        loop {
            match self.peek() {
                None => return Err(self.err("unclosed `{`")),
                Some(Tok::Sym("}")) => {
                    self.i += 1;
                    return Ok(());
                }
                Some(Tok::Sym(";")) => self.i += 1,
                Some(Tok::Sym("#")) => {
                    let tags = self.tags()?;
                    self.out.elements[idx].tags.extend(tags);
                }
                Some(Tok::Id(w)) if self.is_property(w) => {
                    let w = w.clone();
                    self.i += 1;
                    match w.as_str() {
                        "title" => self.out.elements[idx].title = Some(self.prop_string()?),
                        "description" => self.out.elements[idx].description = Some(self.prop_string()?),
                        "summary" => self.out.elements[idx].summary = Some(self.prop_string()?),
                        "technology" => self.out.elements[idx].technology = Some(self.prop_string()?),
                        "icon" => match self.bump() {
                            Some(Tok::Raw(v)) => self.out.elements[idx].icon = Some(v),
                            _ => return Err(self.err("expected an icon after `icon`")),
                        },
                        "metadata" => {
                            let m = self.metadata()?;
                            self.out.elements[idx].meta.extend(m);
                        }
                        other => return Err(self.err(format!("speculos cannot store `{other}` on an element"))),
                    }
                }
                Some(_) => self.model_item(Some(idx))?,
            }
        }
    }

    /// True for a word that starts a property, not a nested element.
    fn is_property(&self, w: &str) -> bool {
        let next_is_value = !matches!(self.peek_at(1), Some(Tok::Sym("=" | "." | "->" | "-[" | "<->")));
        next_is_value
            && matches!(
                w,
                "title" | "description" | "technology" | "icon" | "metadata" | "summary" | "link" | "style" | "notation" | "notes"
            )
    }

    fn tags(&mut self) -> Result<Vec<String>, FormatError> {
        let mut out = vec![];
        while self.eat("#") {
            out.push(self.ident()?);
            self.eat(",");
        }
        Ok(out)
    }

    fn metadata(&mut self) -> Result<Meta, FormatError> {
        self.expect("{")?;
        let mut out = vec![];
        while !self.eat("}") {
            if self.eat(";") || self.eat(",") {
                continue;
            }
            let line = self.line();
            let key = self.ident()?;
            self.eat(":");
            let value = if self.eat("[") {
                let mut v = vec![];
                while !self.eat("]") {
                    v.push(self.string()?);
                    self.eat(",");
                }
                MetaValue::Many(v)
            } else {
                MetaValue::One(self.string()?)
            };
            out.push((key, value, line));
        }
        Ok(out)
    }

    fn relation(&mut self, scope: Option<usize>, from: Option<Vec<String>>) -> Result<(), FormatError> {
        let line = self.line();
        let kind = if self.eat("->") {
            None
        } else if self.eat("-[") {
            let k = self.ident()?;
            self.expect("]->")?;
            Some(k)
        } else {
            return Err(self.err("speculos does not read two-way relationships (`<->`): write one in each direction"));
        };
        let to = self.path()?;
        let mut r = RawRelation {
            scope,
            from,
            to,
            kind,
            title: self.opt_string(),
            technology: None,
            tags: vec![],
            meta: vec![],
            file: self.file.to_string(),
            line,
        };
        if self.opt_string().is_some() {
            return Err(self.err("speculos cannot store a description on a relationship"));
        }
        r.technology = self.opt_string();
        if self.eat("{") {
            while !self.eat("}") {
                match self.peek() {
                    None => return Err(self.err("unclosed `{`")),
                    Some(Tok::Sym(";")) => self.i += 1,
                    Some(Tok::Sym("#")) => r.tags.extend(self.tags()?),
                    Some(Tok::Id(w)) => {
                        let w = w.clone();
                        self.i += 1;
                        match w.as_str() {
                            "title" => r.title = Some(self.prop_string()?),
                            "technology" => r.technology = Some(self.prop_string()?),
                            "metadata" => r.meta.extend(self.metadata()?),
                            other => return Err(self.err(format!("speculos cannot store `{other}` on a relationship"))),
                        }
                    }
                    Some(_) => return Err(self.err(format!("unexpected {} in a relationship", self.describe()))),
                }
            }
        }
        self.out.relations.push(r);
        Ok(())
    }

    fn flow(&mut self) -> Result<(), FormatError> {
        self.i += 2; // dynamic view
        let id = self.ident()?;
        self.expect("{")?;
        let mut f = RawFlow {
            id,
            title: None,
            description: None,
            steps: vec![],
            file: self.file.to_string(),
        };
        while !self.eat("}") {
            match self.peek() {
                None => return Err(self.err("unclosed `{`")),
                Some(Tok::Sym(";")) => self.i += 1,
                Some(Tok::Id(w)) if w == "title" && !matches!(self.peek_at(1), Some(Tok::Sym("->" | "."))) => {
                    self.i += 1;
                    f.title = Some(self.prop_string()?);
                }
                Some(Tok::Id(w)) if w == "description" && !matches!(self.peek_at(1), Some(Tok::Sym("->" | "."))) => {
                    self.i += 1;
                    f.description = Some(self.prop_string()?);
                }
                Some(Tok::Id(_)) => {
                    let line = self.line();
                    let from = self.path()?;
                    if !self.eat("->") {
                        return Err(self.err(format!(
                            "speculos reads only `title`, `description` and `a -> b \"label\"` steps in a dynamic view, found {}",
                            self.describe()
                        )));
                    }
                    let to = self.path()?;
                    let label = self.opt_string();
                    if self.is_sym("{") {
                        return Err(self.err("speculos cannot store properties on a flow step"));
                    }
                    f.steps.push((from, to, label, line));
                }
                Some(_) => return Err(self.err(format!("unexpected {} in a dynamic view", self.describe()))),
            }
        }
        self.out.flows.push(f);
        Ok(())
    }
}

fn parse_files(files: &[(String, String)]) -> Result<Parsed, FormatError> {
    let mut out = Parsed::default();
    for (path, src) in files.iter().filter(|(p, _)| is_source(p)) {
        let toks = lex(path, src)?;
        Parser {
            toks,
            i: 0,
            file: path,
            src,
            out: &mut out,
        }
        .file()?;
    }
    Ok(out)
}

/// True for a LikeC4 source file name.
pub fn is_source(path: &str) -> bool {
    path.ends_with(".c4") || path.ends_with(".likec4")
}

// ---------------------------------------------------------------------------
// Read: raw parse into a speculos model
// ---------------------------------------------------------------------------

fn enum_from<T: DeserializeOwned>(s: &str) -> Option<T> {
    serde_json::from_value(serde_json::Value::String(s.to_string())).ok()
}

fn enum_str<T: Serialize>(t: &T) -> String {
    serde_json::to_value(t)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

fn invalid(file: &str, line: usize, m: impl std::fmt::Display) -> FormatError {
    FormatError::Invalid(format!("{file}:{line}: {m}"))
}

/// Read a model folder: `(path relative to the folder, text)` for every
/// `.c4` file and `likec4.config.json`.
///
/// # Errors
///
/// Fails, naming the file and line, on syntax speculos does not read, an
/// unknown element, a duplicate id, or a field speculos cannot store.
pub fn read(files: &[(String, String)]) -> Result<Model, FormatError> {
    let mut sorted: Vec<(String, String)> = files.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let p = parse_files(&sorted)?;

    let mut model = Model::new("");
    if let Some((_, json)) = sorted.iter().find(|(path, _)| path == CONFIG) {
        let v: serde_json::Value = serde_json::from_str(json).map_err(|e| FormatError::Invalid(format!("{CONFIG}: {e}")))?;
        let s = |v: Option<&serde_json::Value>| v.and_then(|x| x.as_str()).map(str::to_string);
        model.name = s(v.get("title")).unwrap_or_default();
        model.description = s(v.pointer("/metadata/description"));
        model.namespace = s(v.pointer("/metadata/namespace"));
    }

    // Full LikeC4 names, and lookup by them.
    let mut fqn = Vec::with_capacity(p.elements.len());
    let mut by_fqn: HashMap<String, usize> = HashMap::new();
    for (i, e) in p.elements.iter().enumerate() {
        let f = match e.parent {
            Some(par) => format!("{}.{}", fqn[par], e.c4id),
            None => e.c4id.clone(),
        };
        if by_fqn.insert(f.clone(), i).is_some() {
            return Err(invalid(&e.file, e.line, format!("duplicate element `{f}`")));
        }
        fqn.push(f);
    }
    let resolve = |path: &[String], scope: Option<usize>, file: &str, line: usize, climb: bool| -> Result<usize, FormatError> {
        if path.len() == 1 && (path[0] == "this" || path[0] == "it") {
            return scope.ok_or_else(|| invalid(file, line, format!("`{}` outside an element", path[0])));
        }
        // Like LikeC4: the first name is looked up from the enclosing element
        // outwards, the rest descends from there.
        let name = path.join(".");
        let rest: String = path[1..].iter().map(|p| format!(".{p}")).collect();
        let mut s = scope;
        loop {
            let first = match s {
                Some(i) => format!("{}.{}", fqn[i], path[0]),
                None => path[0].clone(),
            };
            if by_fqn.contains_key(&first) {
                return by_fqn
                    .get(&format!("{first}{rest}"))
                    .copied()
                    .ok_or_else(|| invalid(file, line, format!("unknown element `{name}`")));
            }
            match s {
                Some(i) if climb => s = p.elements[i].parent,
                Some(_) => s = None,
                None => return Err(invalid(file, line, format!("unknown element `{name}`"))),
            }
        }
    };

    // Speculos ids.
    let meta = |m: &Meta, key: &str| m.iter().find(|(k, _, _)| k == key).map(|(_, v, _)| v.clone());
    let meta_str = |m: &Meta, key: &str| meta(m, key).map(|v| v.list().join(", "));
    let mut ids: Vec<String> = vec![];
    for e in &p.elements {
        let id = match (meta_str(&e.meta, "id"), e.parent) {
            (Some(id), _) => id,
            (None, Some(par)) if e.kind == "term" && p.elements[par].kind == "context" => format!("{}.{}", ids[par], e.c4id),
            (None, _) => e.c4id.clone(),
        };
        ids.push(id);
    }

    let allowed = |e: &RawElement, keys: &[&str]| -> Result<(), FormatError> {
        for (k, _, line) in &e.meta {
            if !keys.contains(&k.as_str()) {
                return Err(invalid(
                    &e.file,
                    *line,
                    format!("speculos cannot store metadata `{k}` on a {}", e.kind),
                ));
            }
        }
        Ok(())
    };
    let (mut seen_el, mut seen_ctx, mut seen_term) = (HashSet::new(), HashSet::new(), HashSet::new());
    for (i, e) in p.elements.iter().enumerate() {
        let id = ids[i].clone();
        let description = match (&e.description, &e.summary) {
            (Some(_), Some(_)) => return Err(invalid(&e.file, e.line, "speculos cannot store both a summary and a description")),
            (d, s) => d.clone().or(s.clone()),
        };
        if matches!(e.kind.as_str(), "context" | "term") && (!e.tags.is_empty() || e.technology.is_some() || e.icon.is_some()) {
            return Err(invalid(
                &e.file,
                e.line,
                format!("speculos cannot store tags, a technology or an icon on a {}", e.kind),
            ));
        }
        let parent_kind = e.parent.map(|par| p.elements[par].kind.as_str());
        let dup = |seen: &mut HashSet<String>, what: &str| {
            if seen.insert(id.clone()) {
                Ok(())
            } else {
                Err(invalid(&e.file, e.line, format!("duplicate {what} id `{id}`")))
            }
        };
        match e.kind.as_str() {
            "person" | "system" | "container" | "component" => {
                allowed(e, &["id", "archetype", "team", "status", "external", "context", "logo", "tags"])?;
                dup(&mut seen_el, "element")?;
                if matches!(parent_kind, Some("context" | "term")) {
                    return Err(invalid(
                        &e.file,
                        e.line,
                        format!("a {} cannot be inside a {}", e.kind, parent_kind.unwrap_or("")),
                    ));
                }
                let kind: Kind = e.kind.parse().map_err(|m: String| invalid(&e.file, e.line, m))?;
                let status = match meta_str(&e.meta, "status") {
                    Some(s) => s.parse().map_err(|m: String| invalid(&e.file, e.line, m))?,
                    None => Status::Existing,
                };
                let icon = meta_str(&e.meta, "logo").or_else(|| e.icon.as_ref().map(|i| i.strip_prefix("tech:").unwrap_or(i).to_string()));
                let mut tags = e.tags.clone();
                tags.extend(meta(&e.meta, "tags").map(|v| v.list()).unwrap_or_default());
                model.elements.push(Element {
                    id,
                    kind,
                    name: e.title.clone().unwrap_or_else(|| e.c4id.clone()),
                    archetype: meta_str(&e.meta, "archetype"),
                    description,
                    technology: e.technology.clone(),
                    icon,
                    team: meta_str(&e.meta, "team"),
                    status,
                    external: meta_str(&e.meta, "external").is_some_and(|v| v == "true"),
                    tags,
                    parent: e.parent.map(|par| ids[par].clone()),
                    context: meta_str(&e.meta, "context"),
                });
            }
            "context" => {
                allowed(e, &["id", "subdomain", "team", "namespace"])?;
                dup(&mut seen_ctx, "bounded context")?;
                if e.parent.is_some() {
                    return Err(invalid(&e.file, e.line, "a bounded context must be at the top level"));
                }
                let subdomain = match meta_str(&e.meta, "subdomain") {
                    Some(s) => enum_from(&s).ok_or_else(|| invalid(&e.file, e.line, format!("unknown subdomain `{s}`")))?,
                    None => SubdomainType::default(),
                };
                model.contexts.push(BoundedContext {
                    id,
                    name: e.title.clone().unwrap_or_else(|| e.c4id.clone()),
                    subdomain,
                    description,
                    team: meta_str(&e.meta, "team"),
                    namespace: meta_str(&e.meta, "namespace"),
                });
            }
            "term" => {
                allowed(e, &["id", "termKind", "aliases", "avoid"])?;
                dup(&mut seen_term, "term")?;
                if parent_kind.is_some_and(|k| k != "context") {
                    return Err(invalid(&e.file, e.line, "a term can only be inside a bounded context"));
                }
                let kind = match meta_str(&e.meta, "termKind") {
                    Some(s) => s.parse().map_err(|m: String| invalid(&e.file, e.line, m))?,
                    None => TermKind::default(),
                };
                model.terms.push(Term {
                    id,
                    name: e.title.clone().unwrap_or_else(|| e.c4id.clone()),
                    context: e.parent.map(|par| ids[par].clone()),
                    kind,
                    definition: description,
                    aliases: meta(&e.meta, "aliases").map(|v| v.list()).unwrap_or_default(),
                    avoid: meta(&e.meta, "avoid").map(|v| v.list()).unwrap_or_default(),
                    aggregate: None,
                    is_a: None,
                    relations: vec![],
                    maps_to: vec![],
                    implemented_by: vec![],
                });
            }
            other => return Err(invalid(&e.file, e.line, format!("unknown element kind `{other}`"))),
        }
    }

    // Relationships, by the kinds of their ends.
    let explicit: HashSet<String> = p.relations.iter().filter_map(|r| meta_str(&r.meta, "id")).collect();
    let mut taken = explicit.clone();
    let term_at = |model: &mut Model, id: &str| model.terms.iter().position(|t| t.id == id);
    for r in &p.relations {
        let from = match &r.from {
            Some(path) => resolve(path, r.scope, &r.file, r.line, true)?,
            None => r.scope.ok_or_else(|| invalid(&r.file, r.line, "a relationship needs a source"))?,
        };
        // Like LikeC4: inside an element, names resolve from the enclosing
        // element outwards; at the top level, among the source's siblings and
        // then at the top level.
        let to_scope = if r.scope.is_none() { p.elements[from].parent } else { r.scope };
        let to = resolve(&r.to, to_scope, &r.file, r.line, r.scope.is_some())?;
        let (fk, tk) = (p.elements[from].kind.as_str(), p.elements[to].kind.as_str());
        let (fid, tid) = (ids[from].clone(), ids[to].clone());
        let keys = |keys: &[&str]| -> Result<(), FormatError> {
            for (k, _, line) in &r.meta {
                if !keys.contains(&k.as_str()) {
                    return Err(invalid(
                        &r.file,
                        *line,
                        format!("speculos cannot store metadata `{k}` on this relationship"),
                    ));
                }
            }
            Ok(())
        };
        let plain = |what: &str| -> Result<(), FormatError> {
            if r.technology.is_some() || !r.tags.is_empty() {
                return Err(invalid(
                    &r.file,
                    r.line,
                    format!("speculos cannot store a technology or tags on {what}"),
                ));
            }
            Ok(())
        };
        let is_el = |k: &str| matches!(k, "person" | "system" | "container" | "component");
        match (fk, tk, r.kind.as_deref()) {
            (a, b, kind) if is_el(a) && is_el(b) => {
                keys(&["id", "status", "tags"])?;
                let interaction = match kind {
                    None => Interaction::Sync,
                    Some(k) => k.parse().map_err(|m: String| invalid(&r.file, r.line, m))?,
                };
                let status = match meta_str(&r.meta, "status") {
                    Some(s) => s.parse().map_err(|m: String| invalid(&r.file, r.line, m))?,
                    None => Status::Existing,
                };
                let id = match meta_str(&r.meta, "id") {
                    Some(id) => id,
                    None => {
                        let id = relationship_id(&fid, &tid, &taken);
                        taken.insert(id.clone());
                        id
                    }
                };
                let mut tags = r.tags.clone();
                tags.extend(meta(&r.meta, "tags").map(|v| v.list()).unwrap_or_default());
                model.relationships.push(Relationship {
                    id,
                    from: fid,
                    to: tid,
                    label: r.title.clone(),
                    technology: r.technology.clone(),
                    interaction,
                    status,
                    tags,
                });
            }
            ("context", "context", Some("contextMap")) => {
                keys(&["patterns"])?;
                plain("a context-map relationship")?;
                let patterns = meta(&r.meta, "patterns")
                    .map(|v| v.list())
                    .unwrap_or_default()
                    .iter()
                    .map(|s| s.parse::<ContextPattern>().map_err(|m| invalid(&r.file, r.line, m)))
                    .collect::<Result<_, _>>()?;
                model.context_map.push(ContextRelation {
                    upstream: fid,
                    downstream: tid,
                    patterns,
                    description: r.title.clone(),
                });
            }
            ("term", target, kind) => {
                plain("a term relationship")?;
                let t = term_at(&mut model, &fid).ok_or_else(|| invalid(&r.file, r.line, "unknown term"))?;
                let term = &mut model.terms[t];
                match (target, kind) {
                    ("term", None) => {
                        keys(&["cardinality"])?;
                        let verb = r
                            .title
                            .clone()
                            .ok_or_else(|| invalid(&r.file, r.line, "a relationship between terms needs a verb"))?;
                        term.relations.push(TermRelation {
                            verb,
                            to: tid,
                            cardinality: meta_str(&r.meta, "cardinality"),
                        });
                    }
                    ("term", Some("partOf")) => term.aggregate = Some(tid),
                    ("term", Some("isA")) => term.is_a = Some(tid),
                    ("term", Some("mapsTo")) => term.maps_to.push(tid),
                    (t, Some("implementedBy")) if is_el(t) => term.implemented_by.push(tid),
                    _ => return Err(invalid(&r.file, r.line, "speculos cannot store this relationship from a term")),
                }
            }
            (a, b, k) => {
                return Err(invalid(
                    &r.file,
                    r.line,
                    format!(
                        "speculos cannot store a {}relationship from a {a} to a {b}",
                        k.map(|k| format!("`{k}` ")).unwrap_or_default()
                    ),
                ))
            }
        }
    }

    for f in &p.flows {
        let mut steps = vec![];
        for (from, to, label, line) in &f.steps {
            let a = resolve(from, None, &f.file, *line, true)?;
            let b = resolve(to, None, &f.file, *line, true)?;
            steps.push(FlowStep {
                from: ids[a].clone(),
                to: ids[b].clone(),
                label: label.clone(),
            });
        }
        model.flows.push(Flow {
            id: flow_id_from_view(&f.id),
            name: f.title.clone().unwrap_or_else(|| f.id.clone()),
            description: f.description.clone(),
            steps,
        });
    }

    crate::ops::check_structure(&model).map_err(FormatError::Invalid)?;
    Ok(model)
}

// ---------------------------------------------------------------------------
// Write
// ---------------------------------------------------------------------------

fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_ascii_alphabetic() || f == '_')
        && c.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
        && !s.ends_with('-')
        && !s.contains("->")
        && !s.contains("-[")
        && !RESERVED.contains(&s)
}

/// A LikeC4 identifier for `id` not in `taken`.
fn c4_name(id: &str, taken: &mut HashSet<String>) -> String {
    let mut base = if is_ident(id) && !taken.contains(id) {
        id.to_string()
    } else {
        let mut s: String = id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if !s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            s.insert(0, '_');
        }
        while s.ends_with('-') {
            s.pop();
        }
        if RESERVED.contains(&s.as_str()) {
            s.push('_');
        }
        s
    };
    if taken.contains(&base) {
        let stem = base.clone();
        base = (2..).map(|n| format!("{stem}_{n}")).find(|c| !taken.contains(c)).unwrap_or(stem);
    }
    taken.insert(base.clone());
    base
}

fn q(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn is_tag(s: &str) -> bool {
    is_ident(s)
}

fn tech_icons() -> &'static HashSet<&'static str> {
    static SET: std::sync::OnceLock<HashSet<&'static str>> = std::sync::OnceLock::new();
    SET.get_or_init(|| TECH_ICONS.lines().collect())
}

/// Lines of a `metadata { ... }` block, or nothing when empty.
fn meta_block(out: &mut String, ind: &str, entries: &[(&str, MetaValue)]) {
    if entries.is_empty() {
        return;
    }
    let _ = writeln!(out, "{ind}metadata {{");
    for (k, v) in entries {
        let value = match v {
            MetaValue::One(s) => q(s),
            MetaValue::Many(v) => format!("[{}]", v.iter().map(|s| q(s)).collect::<Vec<_>>().join(", ")),
        };
        let _ = writeln!(out, "{ind}  {k} {value}");
    }
    let _ = writeln!(out, "{ind}}}");
}

/// Split tags into ones LikeC4 accepts and ones kept in metadata.
fn split_tags(tags: &[String]) -> (Vec<&String>, Vec<String>) {
    let (ok, other): (Vec<&String>, Vec<&String>) = tags.iter().partition(|t| is_tag(t));
    (ok, other.into_iter().cloned().collect())
}

struct Names {
    element: HashMap<String, String>,
    context: HashMap<String, String>,
    term: HashMap<String, String>,
}

/// Assign every element, context and term its LikeC4 name.
fn names(model: &Model) -> Names {
    let mut n = Names {
        element: HashMap::new(),
        context: HashMap::new(),
        term: HashMap::new(),
    };
    // Top-level names first. A nested name never repeats one: LikeC4 looks a
    // relationship's target up among the source's siblings before the top
    // level, so a repeat would send it to the wrong element.
    let mut top = HashSet::new();
    let loose = |t: &&Term| t.context.as_ref().is_none_or(|c| !model.contexts.iter().any(|x| &x.id == c));
    for e in model.elements.iter().filter(|e| e.parent.is_none()) {
        n.element.insert(e.id.clone(), c4_name(&e.id, &mut top));
    }
    for c in &model.contexts {
        n.context.insert(c.id.clone(), c4_name(&c.id, &mut top));
    }
    for t in model.terms.iter().filter(loose) {
        n.term.insert(t.id.clone(), c4_name(&t.id, &mut top));
    }
    fn walk(model: &Model, parent: &str, top: &HashSet<String>, out: &mut HashMap<String, String>) {
        let mut taken = top.clone();
        let prefix = out[parent].clone();
        for e in model.elements.iter().filter(|e| e.parent.as_deref() == Some(parent)) {
            let local = c4_name(&e.id, &mut taken);
            out.insert(e.id.clone(), format!("{prefix}.{local}"));
            walk(model, &e.id, top, out);
        }
    }
    for e in model.elements.iter().filter(|e| e.parent.is_none()) {
        walk(model, &e.id, &top, &mut n.element);
    }
    let mut per_ctx: HashMap<String, HashSet<String>> = HashMap::new();
    for t in model.terms.iter().filter(|t| !loose(t)) {
        let c = t.context.as_deref().unwrap_or_default();
        let local_id = t.id.strip_prefix(&format!("{c}.")).unwrap_or(&t.id);
        let local = c4_name(local_id, per_ctx.entry(c.to_string()).or_insert_with(|| top.clone()));
        n.term.insert(t.id.clone(), format!("{}.{local}", n.context[c]));
    }
    n
}

/// The id speculos reads back for a LikeC4 name, to decide whether to store `metadata { id }`.
fn local(fqn: &str) -> &str {
    fqn.rsplit('.').next().unwrap_or(fqn)
}

fn root_of<'a>(model: &'a Model, id: &'a str) -> &'a str {
    let mut cur = id;
    while let Some(p) = model.element(cur).and_then(|e| e.parent.as_deref()) {
        cur = p;
    }
    cur
}

fn element_block(out: &mut String, model: &Model, e: &Element, names: &Names, ind: &str) {
    let name = &names.element[&e.id];
    let mut body = String::new();
    let inner = format!("{ind}  ");
    let (tags, extra_tags) = split_tags(&e.tags);
    if !tags.is_empty() {
        let _ = writeln!(
            body,
            "{inner}{}",
            tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ")
        );
    }
    if let Some(d) = &e.description {
        let _ = writeln!(body, "{inner}description {}", q(d));
    }
    if let Some(t) = &e.technology {
        let _ = writeln!(body, "{inner}technology {}", q(t));
    }
    let mut logo = None;
    if let Some(icon) = &e.icon {
        let slug = icon.strip_prefix("tech:").unwrap_or(icon);
        let library = ["aws:", "azure:", "gcp:", "tech:", "bootstrap:", "md:"]
            .iter()
            .any(|p| icon.starts_with(p));
        if tech_icons().contains(slug) {
            let _ = writeln!(body, "{inner}icon tech:{slug}");
        } else if (library || icon.starts_with("https://")) && !icon.contains(char::is_whitespace) {
            let _ = writeln!(body, "{inner}icon {icon}");
        } else {
            logo = Some(icon.clone());
        }
    }
    let mut meta: Vec<(&str, MetaValue)> = vec![];
    if local(name) != e.id {
        meta.push(("id", MetaValue::One(e.id.clone())));
    }
    if let Some(a) = &e.archetype {
        meta.push(("archetype", MetaValue::One(a.clone())));
    }
    if let Some(t) = &e.team {
        meta.push(("team", MetaValue::One(t.clone())));
    }
    if !e.status.is_default() {
        meta.push(("status", MetaValue::One(e.status.as_str().into())));
    }
    if e.external {
        meta.push(("external", MetaValue::One("true".into())));
    }
    if let Some(c) = &e.context {
        meta.push(("context", MetaValue::One(c.clone())));
    }
    if let Some(l) = logo {
        meta.push(("logo", MetaValue::One(l)));
    }
    if !extra_tags.is_empty() {
        meta.push(("tags", MetaValue::Many(extra_tags)));
    }
    meta_block(&mut body, &inner, &meta);
    for child in model.elements.iter().filter(|c| c.parent.as_deref() == Some(e.id.as_str())) {
        element_block(&mut body, model, child, names, &inner);
    }
    let local_name = local(name);
    if body.is_empty() {
        let _ = writeln!(out, "{ind}{local_name} = {} {}", e.kind.as_str(), q(&e.name));
    } else {
        let _ = write!(out, "{ind}{local_name} = {} {} {{\n{body}{ind}}}\n", e.kind.as_str(), q(&e.name));
    }
}

fn relation_line(out: &mut String, r: &Relationship, names: &Names) {
    let arrow = match r.interaction {
        Interaction::Sync => "->".to_string(),
        other => format!("-[{}]->", other.as_str()),
    };
    let mut head = format!("  {} {arrow} {}", names.element[&r.from], names.element[&r.to]);
    if let Some(l) = &r.label {
        let _ = write!(head, " {}", q(l));
    }
    let mut body = String::new();
    let (tags, extra_tags) = split_tags(&r.tags);
    if !tags.is_empty() {
        let _ = writeln!(body, "    {}", tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" "));
    }
    if let Some(t) = &r.technology {
        let _ = writeln!(body, "    technology {}", q(t));
    }
    let mut meta: Vec<(&str, MetaValue)> = vec![];
    if r.id != format!("{}->{}", r.from, r.to) {
        meta.push(("id", MetaValue::One(r.id.clone())));
    }
    if !r.status.is_default() {
        meta.push(("status", MetaValue::One(r.status.as_str().into())));
    }
    if !extra_tags.is_empty() {
        meta.push(("tags", MetaValue::Many(extra_tags)));
    }
    meta_block(&mut body, "    ", &meta);
    if body.is_empty() {
        let _ = writeln!(out, "{head}");
    } else {
        let _ = write!(out, "{head} {{\n{body}  }}\n");
    }
}

fn term_block(out: &mut String, t: &Term, names: &Names, ind: &str) {
    let name = &names.term[&t.id];
    let inner = format!("{ind}  ");
    let mut body = String::new();
    if let Some(d) = &t.definition {
        let _ = writeln!(body, "{inner}description {}", q(d));
    }
    let mut meta: Vec<(&str, MetaValue)> = vec![];
    let expected = match &t.context {
        Some(c) if names.context.contains_key(c) => format!("{c}.{}", local(name)),
        _ => local(name).to_string(),
    };
    if expected != t.id {
        meta.push(("id", MetaValue::One(t.id.clone())));
    }
    if !t.kind.is_default() {
        meta.push(("termKind", MetaValue::One(enum_str(&t.kind))));
    }
    if !t.aliases.is_empty() {
        meta.push(("aliases", MetaValue::Many(t.aliases.clone())));
    }
    if !t.avoid.is_empty() {
        meta.push(("avoid", MetaValue::Many(t.avoid.clone())));
    }
    meta_block(&mut body, &inner, &meta);
    let l = local(name);
    if body.is_empty() {
        let _ = writeln!(out, "{ind}{l} = term {}", q(&t.name));
    } else {
        let _ = write!(out, "{ind}{l} = term {} {{\n{body}{ind}}}\n", q(&t.name));
    }
}

/// A term's relationships, at the top level with full names: inside the term
/// a name would be looked up in its context first and could hit the wrong term.
fn term_relations(out: &mut String, t: &Term, names: &Names) -> Result<(), FormatError> {
    let from = &names.term[&t.id];
    let missing =
        |what: &str, id: &str| FormatError::Invalid(format!("term {} refers to unknown {what} `{id}` (see `speculos lint`)", t.id));
    let term = |id: &str| names.term.get(id).ok_or_else(|| missing("term", id));
    if let Some(a) = &t.aggregate {
        let _ = writeln!(out, "  {from} -[partOf]-> {}", term(a)?);
    }
    if let Some(a) = &t.is_a {
        let _ = writeln!(out, "  {from} -[isA]-> {}", term(a)?);
    }
    for r in &t.relations {
        let to = term(&r.to)?;
        match &r.cardinality {
            Some(c) => {
                let _ = write!(
                    out,
                    "  {from} -> {to} {} {{\n    metadata {{\n      cardinality {}\n    }}\n  }}\n",
                    q(&r.verb),
                    q(c)
                );
            }
            None => {
                let _ = writeln!(out, "  {from} -> {to} {}", q(&r.verb));
            }
        }
    }
    for m in &t.maps_to {
        let _ = writeln!(out, "  {from} -[mapsTo]-> {}", term(m)?);
    }
    for e in &t.implemented_by {
        let to = names.element.get(e).ok_or_else(|| missing("element", e))?;
        let _ = writeln!(out, "  {from} -[implementedBy]-> {to}");
    }
    Ok(())
}

fn context_block(out: &mut String, model: &Model, c: &BoundedContext, names: &Names) -> Result<(), FormatError> {
    let name = &names.context[&c.id];
    let mut body = String::new();
    if let Some(d) = &c.description {
        let _ = writeln!(body, "    description {}", q(d));
    }
    let mut meta: Vec<(&str, MetaValue)> = vec![];
    if name != &c.id {
        meta.push(("id", MetaValue::One(c.id.clone())));
    }
    if !c.subdomain.is_default() {
        meta.push(("subdomain", MetaValue::One(enum_str(&c.subdomain))));
    }
    if let Some(t) = &c.team {
        meta.push(("team", MetaValue::One(t.clone())));
    }
    if let Some(n) = &c.namespace {
        meta.push(("namespace", MetaValue::One(n.clone())));
    }
    meta_block(&mut body, "    ", &meta);
    for t in model.terms.iter().filter(|t| t.context.as_deref() == Some(c.id.as_str())) {
        term_block(&mut body, t, names, "    ");
    }
    if body.is_empty() {
        let _ = writeln!(out, "  {name} = context {}", q(&c.name));
    } else {
        let _ = write!(out, "  {name} = context {} {{\n{body}  }}\n", q(&c.name));
    }
    for t in model.terms.iter().filter(|t| t.context.as_deref() == Some(c.id.as_str())) {
        term_relations(out, t, names)?;
    }
    for r in model.context_map.iter().filter(|r| r.upstream == c.id) {
        let Some(to) = names.context.get(&r.downstream) else { continue };
        let mut line = format!("  {name} -[contextMap]-> {to}");
        if let Some(d) = &r.description {
            let _ = write!(line, " {}", q(d));
        }
        if r.patterns.is_empty() {
            let _ = writeln!(out, "{line}");
        } else {
            let pats = r.patterns.iter().map(|p| q(p.as_str())).collect::<Vec<_>>().join(", ");
            let _ = write!(out, "{line} {{\n    metadata {{\n      patterns [{pats}]\n    }}\n  }}\n");
        }
    }
    Ok(())
}

/// A view id for a flow id, escaped so [`read`] can undo it: a keyword gets a
/// trailing `_`, a leading digit a leading `_`.
fn flow_view_id(id: &str) -> Option<String> {
    if is_ident(id) {
        return Some(id.to_string());
    }
    let escaped = if RESERVED.contains(&id) {
        format!("{id}_")
    } else {
        format!("_{id}")
    };
    is_ident(&escaped).then_some(escaped)
}

fn flow_id_from_view(view: &str) -> String {
    match (view.strip_suffix('_'), view.strip_prefix('_')) {
        (Some(k), _) if RESERVED.contains(&k) => k.to_string(),
        (_, Some(d)) if d.starts_with(|c: char| c.is_ascii_digit()) => d.to_string(),
        _ => view.to_string(),
    }
}

fn flow_block(out: &mut String, f: &Flow, names: &Names) -> Result<(), FormatError> {
    let id = flow_view_id(&f.id).ok_or_else(|| {
        FormatError::Invalid(format!(
            "flow id `{}` cannot be a LikeC4 view id: use letters, digits, `-` and `_`",
            f.id
        ))
    })?;
    let _ = writeln!(out, "  dynamic view {id} {{");
    let _ = writeln!(out, "    title {}", q(&f.name));
    if let Some(d) = &f.description {
        let _ = writeln!(out, "    description {}", q(d));
    }
    for s in &f.steps {
        let end = |id: &str| {
            names
                .element
                .get(id)
                .ok_or_else(|| FormatError::Invalid(format!("flow {} refers to unknown element `{id}`", f.id)))
        };
        let (a, b) = (end(&s.from)?, end(&s.to)?);
        match &s.label {
            Some(l) => {
                let _ = writeln!(out, "    {a} -> {b} {}", q(l));
            }
            None => {
                let _ = writeln!(out, "    {a} -> {b}");
            }
        }
    }
    let _ = writeln!(out, "  }}");
    Ok(())
}

fn file_stem(id: &str) -> String {
    let s: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "_".into()
    } else {
        s
    }
}

/// The id a static view is declared with, from its statement text.
fn view_id(statement: &str) -> Option<&str> {
    let mut w = statement.split(|c: char| c.is_whitespace() || c == '{');
    let mut first = w.find(|x| !x.is_empty())?;
    if first == "dynamic" || first == "deployment" {
        first = w.find(|x| !x.is_empty())?;
    }
    (first == "view").then(|| w.find(|x| !x.is_empty())).flatten()
}

/// The generated views file: the landscape and one view per element with
/// children. A view id already used by a flow or a hand-written view is
/// suffixed with `_view`, or the view is left out if that is taken too.
fn views_text(model: &Model, names: &Names, p: &Parsed) -> String {
    let mut taken: HashSet<String> = model.flows.iter().filter_map(|f| flow_view_id(&f.id)).collect();
    for (path, info) in &p.files {
        if path != VIEWS_FILE {
            taken.extend(info.kept_views.iter().filter_map(|v| view_id(v)).map(str::to_string));
        }
    }
    let mut claim = |id: String| {
        [id.clone(), format!("{id}_view")]
            .into_iter()
            .find(|c| !taken.contains(c))
            .inspect(|c| {
                taken.insert(c.clone());
            })
    };
    let exclude = "    exclude element.kind = context, element.kind = term\n";
    let mut out =
        String::from("// Written by speculos. It rewrites this file on every save; put your own views in another file.\nviews {\n");
    if let Some(id) = claim("index".into()) {
        let _ = write!(
            out,
            "  view {id} {{\n    title \"System landscape\"\n    include *\n{exclude}  }}\n"
        );
    }
    for e in &model.elements {
        if !model.elements.iter().any(|c| c.parent.as_deref() == Some(e.id.as_str())) {
            continue;
        }
        let fqn = &names.element[&e.id];
        if let Some(id) = claim(fqn.replace('.', "_")) {
            let _ = write!(
                out,
                "  view {id} of {fqn} {{\n    title {}\n    include *\n{exclude}  }}\n",
                q(&e.name)
            );
        }
    }
    out.push_str("}\n");
    out
}

fn spec_text(model: &Model, declared: &BTreeSet<String>) -> String {
    let mut out = format!("{HEADER}specification {{\n");
    let kinds = [
        ("person", "    style {\n      shape person\n    }\n"),
        ("system", ""),
        ("container", ""),
        ("component", ""),
        ("context", "    notation \"Bounded context\"\n"),
        ("term", "    notation \"Domain term\"\n"),
    ];
    for (k, body) in kinds {
        if declared.contains(&format!("element {k}")) {
            continue;
        }
        if body.is_empty() {
            let _ = writeln!(out, "  element {k}");
        } else {
            let _ = write!(out, "  element {k} {{\n{body}  }}\n");
        }
    }
    let rels = [
        ("async", "    line dashed\n"),
        ("data", "    line dotted\n"),
        ("contextMap", ""),
        ("isA", ""),
        ("partOf", ""),
        ("mapsTo", ""),
        ("implementedBy", ""),
    ];
    for (k, body) in rels {
        if declared.contains(&format!("relationship {k}")) {
            continue;
        }
        if body.is_empty() {
            let _ = writeln!(out, "  relationship {k}");
        } else {
            let _ = write!(out, "  relationship {k} {{\n{body}  }}\n");
        }
    }
    let tags: BTreeSet<&String> = model
        .elements
        .iter()
        .flat_map(|e| &e.tags)
        .chain(model.relationships.iter().flat_map(|r| &r.tags))
        .filter(|t| is_tag(t) && !declared.contains(&format!("tag {t}")))
        .collect();
    for t in tags {
        let _ = writeln!(out, "  tag {t}");
    }
    out.push_str("}\n");
    out
}

/// What to do with one file of the folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileChange {
    Write(String),
    Delete,
}

/// The text of every file speculos owns for `model`; empty text means the file goes.
fn render(model: &Model, existing: &[(String, String)], p: &Parsed) -> Result<BTreeMap<String, String>, FormatError> {
    let names = names(model);

    // Where things live now.
    let top_id = |e: &RawElement| {
        e.meta
            .iter()
            .find(|(k, _, _)| k == "id")
            .map(|(_, v, _)| v.list().join(", "))
            .unwrap_or_else(|| e.c4id.clone())
    };
    let mut home: HashMap<(&str, String), String> = HashMap::new();
    for e in p.elements.iter().filter(|e| e.parent.is_none()) {
        let class = match e.kind.as_str() {
            "context" => "context",
            "term" => "term",
            _ => "element",
        };
        home.insert((class, top_id(e)), e.file.clone());
    }
    for f in &p.flows {
        home.insert(("flow", f.id.clone()), f.file.clone());
    }
    let place = |class: &'static str, id: &str, default: String| home.get(&(class, id.to_string())).cloned().unwrap_or(default);

    let mut models: BTreeMap<String, String> = BTreeMap::new();
    let mut views: BTreeMap<String, String> = BTreeMap::new();
    for e in model.elements.iter().filter(|e| e.parent.is_none()) {
        let file = place("element", &e.id, format!("model/{}.c4", file_stem(&e.id)));
        let out = models.entry(file).or_default();
        element_block(out, model, e, &names, "  ");
        for r in model.relationships.iter().filter(|r| root_of(model, &r.from) == e.id) {
            relation_line(out, r, &names);
        }
    }
    for c in &model.contexts {
        let file = place("context", &c.id, format!("domain/{}.c4", file_stem(&c.id)));
        context_block(models.entry(file).or_default(), model, c, &names)?;
    }
    for t in model
        .terms
        .iter()
        .filter(|t| t.context.as_ref().is_none_or(|c| !names.context.contains_key(c)))
    {
        let file = place("term", &t.id, "domain/terms.c4".into());
        let out = models.entry(file).or_default();
        term_block(out, t, &names, "  ");
        term_relations(out, t, &names)?;
    }
    for f in &model.flows {
        let file = place("flow", &f.id, format!("flows/{}.c4", file_stem(&f.id)));
        flow_block(views.entry(file).or_default(), f, &names)?;
    }

    let declared: BTreeSet<String> = p
        .files
        .iter()
        .filter(|(f, _)| f.as_str() != SPEC_FILE)
        .flat_map(|(_, i)| i.declared.iter().cloned())
        .collect();
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    texts.insert(SPEC_FILE.into(), spec_text(model, &declared));
    texts.insert(VIEWS_FILE.into(), views_text(model, &names, p));
    let paths: BTreeSet<String> = models.keys().chain(views.keys()).cloned().chain(p.files.keys().cloned()).collect();
    for path in paths {
        if path == SPEC_FILE || path == VIEWS_FILE {
            continue;
        }
        let info = p.files.get(&path);
        let generated = models.contains_key(&path) || views.contains_key(&path);
        if !generated && !info.is_some_and(|i| i.generated) {
            continue; // a hand-written file speculos has nothing to do with
        }
        let mut parts: Vec<String> = info.map(|i| i.kept.clone()).unwrap_or_default();
        if let Some(m) = models.get(&path) {
            parts.push(format!("model {{\n{m}}}\n"));
        }
        let kept_views = info.map(|i| i.kept_views.clone()).unwrap_or_default();
        if views.contains_key(&path) || !kept_views.is_empty() {
            let mut v = String::new();
            for k in &kept_views {
                let _ = writeln!(v, "  {k}");
            }
            if let Some(d) = views.get(&path) {
                v.push_str(d);
            }
            parts.push(format!("views {{\n{v}}}\n"));
        }
        if parts.is_empty() {
            texts.insert(path, String::new());
        } else {
            let body: Vec<String> = parts.iter().map(|s| s.trim_end().to_string()).collect();
            texts.insert(path, format!("{HEADER}{}\n", body.join("\n\n")));
        }
    }

    // The project file: keep what is there, set name, title and metadata.
    let mut config: serde_json::Value = existing
        .iter()
        .find(|(path, _)| path == CONFIG)
        .and_then(|(_, t)| serde_json::from_str(t).ok())
        .unwrap_or_else(|| serde_json::json!({}));
    if !config.is_object() {
        config = serde_json::json!({});
    }
    let obj = config.as_object_mut().expect("object");
    if obj.get("name").and_then(|v| v.as_str()).is_none_or(str::is_empty) {
        let slug = slugify(&model.name);
        obj.insert(
            "name".into(),
            (if model.name.trim().is_empty() {
                "speculos".to_string()
            } else {
                slug
            })
            .into(),
        );
    }
    if model.name.is_empty() {
        obj.remove("title");
    } else {
        obj.insert("title".into(), model.name.clone().into());
    }
    let md = obj.entry("metadata").or_insert_with(|| serde_json::json!({}));
    if let Some(md) = md.as_object_mut() {
        for (k, v) in [("description", &model.description), ("namespace", &model.namespace)] {
            match v {
                Some(v) => md.insert(k.into(), v.clone().into()),
                None => md.remove(k),
            };
        }
    }
    if obj
        .get("metadata")
        .and_then(|m| m.as_object())
        .is_some_and(serde_json::Map::is_empty)
    {
        obj.remove("metadata");
    }
    texts.insert(CONFIG.into(), format!("{}\n", serde_json::to_string_pretty(&config).expect("json")));
    Ok(texts)
}

/// The files to write and delete so the folder holds `model`.
///
/// `existing` is the folder as it is now (`(relative path, text)`, the same
/// shape [`read`] takes). Elements, contexts and flows stay in the file they
/// were read from; new ones go to the default layout. Files that would come
/// out unchanged are left out.
///
/// # Errors
///
/// Fails when an existing file cannot be parsed: rewriting it could lose
/// what speculos did not understand.
pub fn write(model: &Model, existing: &[(String, String)]) -> Result<Vec<(String, FileChange)>, FormatError> {
    let p = parse_files(existing)?;
    let texts = render(model, existing, &p)?;
    // What the folder as it is would render to. A file whose rendering does
    // not change is left alone, so hand formatting survives edits elsewhere.
    let base = read(existing).ok().and_then(|m| render(&m, existing, &p).ok());

    let old: HashMap<&str, &str> = existing.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    let mut out = vec![];
    for (path, text) in texts {
        // The generated views file is never hand-formatted: keep it current.
        let same_as_before = path != VIEWS_FILE && base.as_ref().and_then(|b| b.get(&path)).is_some_and(|b| *b == text);
        let change = if text.is_empty() {
            FileChange::Delete
        } else {
            FileChange::Write(text)
        };
        let on_disk = old.get(path.as_str());
        match (&change, on_disk) {
            (FileChange::Delete, None) => {}
            (FileChange::Write(t), Some(o)) if t == o => {}
            (_, Some(_)) if same_as_before => {}
            _ => out.push((path, change)),
        }
    }
    Ok(out)
}

/// True when two models hold the same things, in any order. The folder
/// groups elements by file, so a model read back can list them differently.
pub fn same_model(a: &Model, b: &Model) -> bool {
    canonical(a) == canonical(b)
}

fn canonical(m: &Model) -> String {
    let mut m = m.clone();
    for e in &mut m.elements {
        // `tech:react` and `react` name the same logo; the folder stores the short form.
        if let Some(i) = e.icon.as_mut().and_then(|i| i.strip_prefix("tech:").map(str::to_string)) {
            e.icon = Some(i);
        }
    }
    m.elements.sort_by(|a, b| a.id.cmp(&b.id));
    m.relationships.sort_by(|a, b| a.id.cmp(&b.id));
    m.terms.sort_by(|a, b| a.id.cmp(&b.id));
    m.contexts.sort_by(|a, b| a.id.cmp(&b.id));
    m.flows.sort_by(|a, b| a.id.cmp(&b.id));
    m.context_map
        .sort_by(|a, b| (&a.upstream, &a.downstream).cmp(&(&b.upstream, &b.downstream)));
    serde_json::to_string(&m).unwrap_or_default()
}

/// Apply [`write`]'s changes to an in-memory folder (for tests and checks).
pub fn apply(files: &mut Vec<(String, String)>, changes: Vec<(String, FileChange)>) {
    for (path, change) in changes {
        files.retain(|(p, _)| *p != path);
        if let FileChange::Write(t) = change {
            files.push((path, t));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Model {
        crate::format::parse_yaml(include_str!("../../../examples/likec4-sample.yaml")).unwrap()
    }

    fn folder(m: &Model) -> Vec<(String, String)> {
        let mut files = vec![];
        apply(&mut files, write(m, &[]).unwrap());
        files
    }

    fn canon(m: &Model) -> String {
        canonical(m)
    }

    #[test]
    fn round_trip_keeps_every_field() {
        let m = sample();
        let files = folder(&m);
        let back = read(&files).unwrap();
        assert_eq!(canon(&m), canon(&back));
    }

    #[test]
    fn writing_twice_changes_nothing() {
        let m = sample();
        let files = folder(&m);
        let back = read(&files).unwrap();
        assert!(write(&back, &files).unwrap().is_empty());
    }

    #[test]
    fn static_view_per_level() {
        let mut m = sample();
        let files = folder(&m);
        let views = &files.iter().find(|(p, _)| p == VIEWS_FILE).unwrap().1;
        assert!(views.contains("view index {"), "{views}");
        assert!(views.contains("view shop of shop {"), "{views}");
        // A hand-written view keeps its id; the generated one moves aside.
        let mut files2 = files.clone();
        files2.push(("mine.c4".into(), "views {\n  view index {\n    include *\n  }\n}\n".into()));
        let changes = write(&read(&files2).unwrap(), &files2).unwrap();
        apply(&mut files2, changes);
        let views = &files2.iter().find(|(p, _)| p == VIEWS_FILE).unwrap().1;
        assert!(views.contains("view index_view {"), "{views}");
        // An element without children has no view.
        m.elements.retain(|e| e.parent.as_deref() != Some("shop"));
        m.relationships.clear();
        m.flows.clear();
        m.terms.clear();
        let mut files3 = files.clone();
        apply(&mut files3, write(&m, &files).unwrap());
        let views = &files3.iter().find(|(p, _)| p == VIEWS_FILE).unwrap().1;
        assert!(!views.contains("of shop"), "{views}");
    }

    #[test]
    fn hand_written_variations() {
        let files = vec![
            ("a.c4".to_string(), "specification { element system\n element container }\nmodel {\n  system shop 'Shop' {\n    web = container 'Web' {\n      -> db 'Reads'\n    }\n    db = container\n  }\n}\n".to_string()),
            ("b.c4".to_string(), "model {\n  ext = system \"Ext\"\n  shop.web -[async]-> ext // comment\n}\nviews {\n  view index {\n    include *\n  }\n}\n".to_string()),
        ];
        let m = read(&files).unwrap();
        assert_eq!(m.element("db").unwrap().parent.as_deref(), Some("shop"));
        assert_eq!(m.relationships[0].from, "web");
        assert_eq!(m.relationships[1].interaction, Interaction::Async);
        // The static view survives a rewrite, and elements stay in their files.
        let mut files2 = files.clone();
        apply(&mut files2, write(&m, &files).unwrap());
        let b = &files2.iter().find(|(p, _)| p == "b.c4").unwrap().1;
        assert!(b.contains("view index"), "{b}");
        assert!(b.contains("ext = system"), "{b}");
        assert_eq!(canon(&read(&files2).unwrap()), canon(&m));
    }

    #[test]
    fn editing_one_file_leaves_hand_formatting_elsewhere() {
        let m = sample();
        let mut files = folder(&m);
        let hand = "// my notes\nmodel {\n  customer = person 'Customer' {\n    description 'Buys things'   // who\n  }\n}\n";
        for (p, t) in &mut files {
            if p == "model/customer.c4" {
                *t = hand.to_string();
            }
        }
        let mut m2 = read(&files).unwrap();
        m2.elements.iter_mut().find(|e| e.id == "web").unwrap().technology = Some("Svelte".into());
        let changes = write(&m2, &files).unwrap();
        let paths: Vec<&str> = changes.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(paths, ["model/shop.c4"]);
    }

    #[test]
    fn repo_model_round_trips() {
        let m = crate::format::parse_yaml(include_str!("../../../speculos.yaml")).unwrap();
        let files = folder(&m);
        assert!(same_model(&m, &read(&files).unwrap()));
        assert!(write(&read(&files).unwrap(), &files).unwrap().is_empty());
    }

    #[test]
    fn dynamic_views_with_more_than_steps_are_kept() {
        let src = "model {\n  a = system\n  b = system\n}\nviews {\n  dynamic view fancy {\n    a -> b\n    autoLayout LeftRight\n  }\n}\n";
        let files = vec![("x.c4".to_string(), src.to_string())];
        let m = read(&files).unwrap();
        assert!(m.flows.is_empty());
        let mut out = files.clone();
        apply(&mut out, write(&m, &files).unwrap());
        assert!(out.iter().any(|(_, t)| t.contains("autoLayout LeftRight")));
    }

    #[test]
    fn errors_name_file_and_line() {
        let files = vec![("x.c4".to_string(), "model {\n  a = system {\n    -> nowhere\n  }\n}\n".to_string())];
        let e = read(&files).unwrap_err().to_string();
        assert!(e.contains("x.c4:3") && e.contains("nowhere"), "{e}");
        let files = vec![(
            "x.c4".to_string(),
            "model {\n  a = system {\n    link https://x.y\n  }\n}\n".to_string(),
        )];
        assert!(read(&files).unwrap_err().to_string().contains("x.c4:3"));
    }

    #[test]
    fn escapes_ids_likec4_cannot_use() {
        let mut taken = HashSet::new();
        assert_eq!(c4_name("order", &mut taken), "order_");
        assert_eq!(c4_name("2fa", &mut taken), "_2fa");
        assert_eq!(c4_name("café", &mut taken), "caf_");
        assert_eq!(c4_name("web", &mut taken), "web");
        assert_eq!(c4_name("web", &mut taken), "web_2");
    }
}

/// Writes the sample folder to `$LIKEC4_OUT`, to check it with the LikeC4 CLI.
#[cfg(test)]
#[test]
#[ignore = "writes files; run by hand"]
fn dump_sample() {
    let out = std::path::PathBuf::from(std::env::var("LIKEC4_OUT").expect("LIKEC4_OUT"));
    let m = crate::format::parse_yaml(include_str!("../../../examples/likec4-sample.yaml")).unwrap();
    if let Ok(dest) = std::env::var("LIKEC4_MODEL") {
        std::fs::write(dest, serde_json::to_string_pretty(&m).unwrap()).unwrap();
    }
    for (path, change) in write(&m, &[]).unwrap() {
        if let FileChange::Write(t) = change {
            let f = out.join(path);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, t).unwrap();
        }
    }
}
