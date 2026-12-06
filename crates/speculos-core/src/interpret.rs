//! Rule-based interpreter: turns transcribed speech into operations.
//!
//! This is deliberately deterministic: the same utterance against the same
//! model always yields the same suggestion. It understands explicit commands
//! ("add a postgres database called orders db in the shop") and common
//! architecture phrasing ("the web app calls the order service over https").
//! Element names are resolved fuzzily against the model, so filler words
//! around them do not matter. Free-form discussion that matches no rule is
//! left to an LLM interpreter or to an agent reading the transcript.

use crate::model::{ContextPattern, Interaction, Kind, Model, Status, SubdomainType, TermKind};
use crate::ops::{ElementPatch, Op};
use crate::resolve::{normalize, resolve_context, resolve_scored, resolve_term};
use crate::view::ViewKind;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Command {
    Ops { ops: Vec<Op> },
    Navigate { view: String },
    Undo,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Interpretation {
    pub command: Command,
    /// The part of the utterance this came from.
    pub text: String,
}

/// Interpretation context: the view the speakers are looking at, used to
/// fill in a missing parent ("add a cache" while looking inside the shop).
#[derive(Debug, Clone, Default)]
pub struct Context {
    pub view: Option<ViewKind>,
}

const WAKE: &[&str] = &["hey speculos", "ok speculos", "okay speculos", "speculos"];
const LEAD_FILLERS: &[&str] = &[
    "so", "ok", "okay", "right", "well", "and", "then", "please", "now", "um", "uh", "alright", "let's", "lets", "let", "us", "can",
    "could", "you", "we", "i", "should", "need", "to", "want", "would", "like", "will", "maybe", "just", "also",
];
const ARTICLES: &[&str] = &["a", "an", "the", "new", "another", "some", "our", "one"];
const MODALS: &[&str] = &[
    "should",
    "will",
    "would",
    "must",
    "can",
    "could",
    "also",
    "then",
    "now",
    "always",
    "directly",
    "just",
    "actually",
    "needs",
    "need",
    "to",
    "has",
    "have",
    "probably",
    "only",
    "still",
    "basically",
    "really",
    "it",
];

struct KindWord {
    phrase: &'static str,
    kind: Kind,
    archetype: Option<&'static str>,
    external: bool,
    /// Whether the word usually belongs in the element's name ("Payment Service").
    in_name: bool,
}

const fn kw(phrase: &'static str, kind: Kind, archetype: Option<&'static str>, in_name: bool) -> KindWord {
    KindWord {
        phrase,
        kind,
        archetype,
        external: false,
        in_name,
    }
}

const KIND_WORDS: &[KindWord] = &[
    KindWord {
        phrase: "external system",
        kind: Kind::System,
        archetype: None,
        external: true,
        in_name: false,
    },
    KindWord {
        phrase: "third party system",
        kind: Kind::System,
        archetype: None,
        external: true,
        in_name: false,
    },
    KindWord {
        phrase: "third party service",
        kind: Kind::System,
        archetype: None,
        external: true,
        in_name: false,
    },
    KindWord {
        phrase: "external service",
        kind: Kind::System,
        archetype: None,
        external: true,
        in_name: false,
    },
    kw("software system", Kind::System, None, false),
    kw("system", Kind::System, None, false),
    kw("person", Kind::Person, None, false),
    kw("user", Kind::Person, None, true),
    kw("actor", Kind::Person, None, false),
    kw("role", Kind::Person, Some("role"), false),
    kw("single page app", Kind::Container, Some("webapp"), false),
    kw("web application", Kind::Container, Some("webapp"), false),
    kw("web app", Kind::Container, Some("webapp"), true),
    kw("webapp", Kind::Container, Some("webapp"), false),
    kw("website", Kind::Container, Some("webapp"), true),
    kw("frontend", Kind::Container, Some("webapp"), true),
    kw("front end", Kind::Container, Some("webapp"), true),
    kw("mobile app", Kind::Container, Some("mobile"), true),
    kw("desktop app", Kind::Container, Some("desktop"), true),
    kw("command line tool", Kind::Container, Some("cli"), false),
    kw("cli", Kind::Container, Some("cli"), true),
    kw("database", Kind::Container, Some("database"), true),
    kw("db", Kind::Container, Some("database"), true),
    kw("data store", Kind::Container, Some("database"), true),
    kw("cache", Kind::Container, Some("cache"), true),
    kw("message queue", Kind::Container, Some("queue"), true),
    kw("queue", Kind::Container, Some("queue"), true),
    kw("event bus", Kind::Container, Some("topic"), true),
    kw("topic", Kind::Container, Some("topic"), true),
    kw("object store", Kind::Container, Some("storage"), true),
    kw("bucket", Kind::Container, Some("storage"), true),
    kw("storage", Kind::Container, Some("storage"), true),
    kw("serverless function", Kind::Container, Some("function"), true),
    kw("lambda", Kind::Container, Some("function"), true),
    kw("function", Kind::Container, Some("function"), true),
    kw("api gateway", Kind::Container, Some("gateway"), true),
    kw("gateway", Kind::Container, Some("gateway"), true),
    kw("batch job", Kind::Container, Some("batch"), true),
    kw("job", Kind::Container, Some("batch"), true),
    kw("microservice", Kind::Container, Some("service"), false),
    kw("service", Kind::Container, Some("service"), true),
    kw("backend", Kind::Container, Some("service"), true),
    kw("api", Kind::Container, Some("service"), true),
    kw("container", Kind::Container, None, false),
    kw("component", Kind::Component, None, false),
    kw("module", Kind::Component, Some("module"), true),
    kw("controller", Kind::Component, Some("controller"), true),
    kw("repository", Kind::Component, Some("repository"), true),
    kw("worker", Kind::Component, Some("worker"), true),
    kw("adapter", Kind::Component, Some("adapter"), true),
];

struct Verb {
    phrase: &'static str,
    label: &'static str,
    interaction: Interaction,
}

const fn vb(phrase: &'static str, label: &'static str, interaction: Interaction) -> Verb {
    Verb {
        phrase,
        label,
        interaction,
    }
}

use Interaction::{Async, Data, Sync};
const VERBS: &[Verb] = &[
    vb("sends events to", "Sends events to", Async),
    vb("sends messages to", "Sends messages to", Async),
    vb("publishes events to", "Publishes events to", Async),
    vb("publishes messages to", "Publishes messages to", Async),
    vb("publishes to", "Publishes to", Async),
    vb("emits events to", "Emits events to", Async),
    vb("subscribes to", "Subscribes to", Async),
    vb("consumes events from", "Consumes events from", Async),
    vb("consumes from", "Consumes from", Async),
    vb("listens to", "Listens to", Async),
    vb("notifies", "Notifies", Async),
    vb("sends requests to", "Sends requests to", Sync),
    vb("sends data to", "Sends data to", Data),
    vb("talks to", "Talks to", Sync),
    vb("calls", "Calls", Sync),
    vb("call", "Calls", Sync),
    vb("invokes", "Invokes", Sync),
    vb("reads and writes to", "Reads from and writes to", Sync),
    vb("reads and writes", "Reads from and writes to", Sync),
    vb("reads from", "Reads from", Sync),
    vb("writes to", "Writes to", Sync),
    vb("stores data in", "Stores data in", Sync),
    vb("stores its data in", "Stores data in", Sync),
    vb("stores in", "Stores data in", Sync),
    vb("persists to", "Persists to", Sync),
    vb("persists data in", "Persists data in", Sync),
    vb("saves to", "Saves to", Sync),
    vb("queries", "Queries", Sync),
    vb("fetches data from", "Fetches data from", Sync),
    vb("fetches from", "Fetches data from", Sync),
    vb("gets data from", "Gets data from", Sync),
    vb("pushes to", "Pushes to", Sync),
    vb("depends on", "Depends on", Sync),
    vb("connects to", "Connects to", Sync),
    vb("authenticates with", "Authenticates with", Sync),
    vb("authenticates against", "Authenticates with", Sync),
    vb("integrates with", "Integrates with", Sync),
    vb("syncs with", "Synchronizes with", Data),
    vb("synchronizes with", "Synchronizes with", Data),
    vb("replicates to", "Replicates to", Data),
    vb("exports to", "Exports to", Data),
    vb("imports from", "Imports from", Data),
    vb("uploads to", "Uploads to", Sync),
    vb("browses", "Uses", Sync),
    vb("visits", "Uses", Sync),
    vb("uses", "Uses", Sync),
];

const TECH: &[(&str, &str)] = &[
    ("go", "Go"),
    ("golang", "Go"),
    ("rust", "Rust"),
    ("python", "Python"),
    ("java", "Java"),
    ("kotlin", "Kotlin"),
    ("typescript", "TypeScript"),
    ("javascript", "JavaScript"),
    ("node", "Node.js"),
    ("nodejs", "Node.js"),
    ("react", "React"),
    ("vue", "Vue"),
    ("angular", "Angular"),
    ("svelte", "Svelte"),
    ("swift", "Swift"),
    ("postgres", "PostgreSQL"),
    ("postgresql", "PostgreSQL"),
    ("mysql", "MySQL"),
    ("sqlite", "SQLite"),
    ("mongo", "MongoDB"),
    ("mongodb", "MongoDB"),
    ("redis", "Redis"),
    ("kafka", "Kafka"),
    ("rabbitmq", "RabbitMQ"),
    ("rabbit", "RabbitMQ"),
    ("s3", "S3"),
    ("dynamodb", "DynamoDB"),
    ("elasticsearch", "Elasticsearch"),
    ("http", "HTTP"),
    ("https", "HTTPS"),
    ("grpc", "gRPC"),
    ("rest", "REST"),
    ("graphql", "GraphQL"),
    ("websocket", "WebSocket"),
    ("websockets", "WebSocket"),
    ("sql", "SQL"),
    ("json", "JSON"),
    ("amqp", "AMQP"),
    ("c#", "C#"),
    ("dotnet", ".NET"),
    ("net", ".NET"),
    ("spring", "Spring"),
    ("django", "Django"),
    ("rails", "Rails"),
    ("axum", "axum"),
    ("aws", "AWS"),
    ("lambda", "AWS Lambda"),
    ("kubernetes", "Kubernetes"),
    ("k8s", "Kubernetes"),
];

/// Words speech recognisers commonly get wrong in architecture talk.
const HOMOPHONES: &[(&str, &str)] = &[
    ("cue", "queue"),
    ("cues", "queues"),
    ("q", "queue"),
    ("kafka's", "kafka"),
    ("sequel", "sql"),
    ("postgress", "postgres"),
];

fn tokenize(s: &str) -> Vec<String> {
    s.to_lowercase()
        .replace("web-app", "web app")
        .split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '#' || c == '+'))
        .filter(|w| !w.is_empty())
        .map(|w| {
            HOMOPHONES
                .iter()
                .find(|(k, _)| *k == w)
                .map(|(_, v)| v.to_string())
                .unwrap_or_else(|| w.to_string())
        })
        .collect()
}

/// Words that can follow an element name in a sentence.
const BOUNDARY: &[&str] = &[
    "using",
    "via",
    "over",
    "through",
    "with",
    "to",
    "for",
    "because",
    "so",
    "and",
    "in",
    "on",
    "when",
    "which",
    "that",
    "from",
    "then",
    "but",
    "as",
    "by",
    "whenever",
    "every",
    "if",
    "asynchronously",
    "synchronously",
    "directly",
];

fn title_case(words: &[String]) -> String {
    words
        .iter()
        .map(|w| {
            if let Some((_, t)) = TECH.iter().find(|(k, _)| k == w) {
                return t.to_string();
            }
            if w.len() <= 3 && ["api", "db", "ui", "cli", "sso", "crm", "erp", "iam", "cdn", "dns", "bff"].contains(&w.as_str()) {
                return w.to_uppercase();
            }
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn tech_name(words: &[String]) -> String {
    title_case(words)
}

/// "identify" -> "identifies", "place" -> "places", "push" -> "pushes".
fn third_person(verb: &str) -> String {
    let vowel = |c: char| "aeiou".contains(c);
    if let Some(stem) = verb.strip_suffix('y') {
        if stem.chars().last().map(|c| !vowel(c)).unwrap_or(false) {
            return format!("{stem}ies");
        }
    }
    if ["s", "sh", "ch", "x", "z", "o"].iter().any(|e| verb.ends_with(e)) {
        return format!("{verb}es");
    }
    format!("{verb}s")
}

fn sentence_case(words: &[String]) -> String {
    let s = words.join(" ");
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => s,
    }
}

/// Third person and base form of a verb's first word: "uses"/"use", "queries"/"query".
fn verb_at(words: &[String], pos: usize, phrase: &str) -> bool {
    if at(words, pos, phrase) {
        return true;
    }
    let (first, rest) = phrase.split_once(' ').unwrap_or((phrase, ""));
    let base = if let Some(b) = first.strip_suffix("ies") {
        format!("{b}y")
    } else if let Some(b) = first.strip_suffix("es").filter(|b| b.ends_with("sh") || b.ends_with("ch")) {
        b.to_string()
    } else if let Some(b) = first.strip_suffix('s') {
        b.to_string()
    } else {
        return false;
    };
    let alt = if rest.is_empty() { base } else { format!("{base} {rest}") };
    at(words, pos, &alt)
}

/// Does `phrase` (space separated) occur in `words` at `pos`?
fn at(words: &[String], pos: usize, phrase: &str) -> bool {
    let p: Vec<&str> = phrase.split(' ').collect();
    pos + p.len() <= words.len() && p.iter().enumerate().all(|(i, w)| words[pos + i] == *w)
}

fn plen(phrase: &str) -> usize {
    phrase.split(' ').count()
}

fn strip_lead(words: &[String]) -> &[String] {
    let n = words.iter().take_while(|w| LEAD_FILLERS.contains(&w.as_str())).count();
    &words[n..]
}

fn strip_articles(words: &[String]) -> &[String] {
    let n = words.iter().take_while(|w| ARTICLES.contains(&w.as_str())).count();
    &words[n..]
}

const TYPE_NOUNS: &[&str] = &[
    "queue",
    "topic",
    "database",
    "db",
    "service",
    "cache",
    "bucket",
    "app",
    "system",
    "component",
    "container",
    "api",
    "module",
    "store",
    "table",
    "gateway",
    "function",
    "job",
    "worker",
];

/// Resolve a span, also trying it without a trailing type noun
/// ("the model events queue" names the queue "Model Events").
fn resolve_span(model: &Model, words: &[String]) -> Option<(String, f64)> {
    let direct = resolve_scored(model, &words.join(" "));
    if direct.is_some() || words.len() < 2 {
        return direct;
    }
    let last = words.last().unwrap();
    if TYPE_NOUNS.contains(&last.as_str()) {
        return resolve_scored(model, &words[..words.len() - 1].join(" ")).map(|(id, s)| (id, s * 0.99));
    }
    None
}

/// Longest suffix of `words` (at most 6 words) that names an element.
fn resolve_suffix(model: &Model, words: &[String]) -> Option<String> {
    let mut best: Option<(String, f64, usize)> = None;
    for k in 1..=words.len().min(6) {
        if let Some((id, s)) = resolve_span(model, &words[words.len() - k..]) {
            if best.as_ref().map(|(_, bs, _)| s >= *bs).unwrap_or(true) {
                best = Some((id, s, k));
            }
        }
    }
    best.map(|b| b.0)
}

/// Longest prefix of `words` (at most 6 words) that names an element; returns
/// the id and the number of words used. The name must end the sentence or be
/// followed by a boundary word, so "model events queue" never matches
/// "Model file" through its first word.
fn resolve_prefix(model: &Model, words: &[String]) -> Option<(String, usize)> {
    let mut best: Option<(String, f64, usize)> = None;
    for k in 1..=words.len().min(6) {
        if k < words.len() && !BOUNDARY.contains(&words[k].as_str()) {
            continue;
        }
        if let Some((id, s)) = resolve_span(model, &words[..k]) {
            if best.as_ref().map(|(_, bs, _)| s >= *bs).unwrap_or(true) {
                best = Some((id, s, k));
            }
        }
    }
    best.map(|b| (b.0, b.2))
}

fn resolve_whole(model: &Model, words: &[String]) -> Option<String> {
    resolve_span(model, strip_articles(words)).map(|r| r.0)
}

/// Split an utterance into separate commands.
fn split_commands(text: &str) -> Vec<String> {
    let mut parts = vec![];
    for sentence in text.split(['.', ';', '!', '?', '\n']) {
        let lower = sentence.to_string();
        let mut rest = lower.as_str();
        loop {
            let l = rest.to_lowercase();
            if let Some(i) = [" and then ", " after that ", " then also "]
                .iter()
                .filter_map(|s| l.find(s).map(|i| (i, s.len())))
                .min()
            {
                parts.push(rest[..i.0].to_string());
                rest = &rest[i.0 + i.1..];
            } else {
                parts.push(rest.to_string());
                break;
            }
        }
    }
    parts.into_iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
}

/// Interpret an utterance. Returns zero or more commands.
///
/// Commands are interpreted in order against a scratch copy of the model, so
/// "add a person called admin, then the admin uses the web app" works.
pub fn interpret(model: &Model, utterance: &str, ctx: &Context) -> Vec<Interpretation> {
    let mut out = vec![];
    let mut scratch = model.clone();
    let model = &mut scratch;
    for part in split_commands(utterance) {
        let mut words = tokenize(&part);
        // Strip a wake word anywhere at the start.
        for w in WAKE {
            if at(&words, 0, w) {
                words.drain(..plen(w));
                break;
            }
        }
        let words = strip_lead(&words).to_vec();
        if words.is_empty() {
            continue;
        }
        let cmd = undo(&words)
            .or_else(|| language(model, &words, ctx))
            .or_else(|| navigate(model, &words))
            .or_else(|| rename(model, &words))
            .or_else(|| remove(model, &words))
            .or_else(|| disconnect(model, &words))
            .or_else(|| connect(model, &words))
            .or_else(|| add(model, &words, ctx))
            .or_else(|| set_status(model, &words))
            .or_else(|| set_technology(model, &words))
            .or_else(|| set_team(model, &words))
            .or_else(|| set_description(model, &words))
            .or_else(|| set_type(model, &words))
            .or_else(|| relate(model, &words));
        if let Some(command) = cmd {
            if let Command::Ops { ops } = &command {
                if let Ok((m, _)) = crate::ops::apply_all(model, ops) {
                    *model = m;
                }
            }
            out.push(Interpretation { command, text: part });
        }
    }
    out
}

fn ops(v: Vec<Op>) -> Option<Command> {
    Some(Command::Ops { ops: v })
}

fn undo(w: &[String]) -> Option<Command> {
    let s = w.join(" ");
    matches!(
        s.as_str(),
        "undo" | "undo that" | "scratch that" | "revert that" | "undo the last change"
    )
    .then_some(Command::Undo)
}

fn navigate(model: &Model, w: &[String]) -> Option<Command> {
    let s = w.join(" ");
    if ["zoom out", "go back", "go up", "back", "up one level", "go up one level"].contains(&s.as_str()) {
        return Some(Command::Navigate { view: "..".into() });
    }
    const NAV: &[&str] = &[
        "zoom into",
        "zoom in on",
        "zoom in to",
        "drill down into",
        "drill into",
        "go into",
        "go to",
        "navigate to",
        "open",
        "show me",
        "show",
        "focus on",
        "look at",
        "look inside",
    ];
    let v = NAV.iter().find(|v| at(w, 0, v))?;
    let mut rest: Vec<String> = strip_articles(&w[plen(v)..]).to_vec();
    if rest.is_empty() {
        return None;
    }
    let joined = rest.join(" ");
    if [
        "landscape",
        "overview",
        "big picture",
        "system landscape",
        "everything",
        "whole thing",
        "whole system",
    ]
    .contains(&joined.as_str())
    {
        return Some(Command::Navigate { view: "landscape".into() });
    }
    let mut context = false;
    for lead in ["context of", "system context of", "context for"] {
        if at(&rest, 0, lead) {
            rest.drain(..plen(lead));
            context = true;
        }
    }
    for lead in [
        "inside of",
        "inside",
        "internals of",
        "containers of",
        "components of",
        "containers in",
        "components in",
    ] {
        if at(&rest, 0, lead) {
            rest.drain(..plen(lead));
        }
    }
    while let Some(last) = rest.last() {
        if ["view", "diagram", "containers", "components", "internals", "context", "please"].contains(&last.as_str()) {
            if last == "context" {
                context = true;
            }
            rest.pop();
        } else {
            break;
        }
    }
    let id = resolve_whole(model, &rest)?;
    let view = if context {
        let e = model.element(&id)?;
        if e.kind != Kind::System {
            return None;
        }
        ViewKind::Context(id)
    } else {
        ViewKind::zoom_into(model, &id)?
    };
    Some(Command::Navigate { view: view.key() })
}

fn rename(model: &Model, w: &[String]) -> Option<Command> {
    if !at(w, 0, "rename") {
        return None;
    }
    let to = w.iter().rposition(|x| x == "to" || x == "as")?;
    let target = resolve_whole(model, &w[1..to])?;
    let name = title_case(strip_articles(&w[to + 1..]));
    if name.is_empty() {
        return None;
    }
    ops(vec![Op::Update {
        target,
        set: ElementPatch {
            name: Some(name),
            ..Default::default()
        },
    }])
}

fn remove(model: &Model, w: &[String]) -> Option<Command> {
    let v = ["remove", "delete", "drop", "get rid of"].into_iter().find(|v| at(w, 0, v))?;
    let mut rest = w[plen(v)..].to_vec();
    for tail in [
        "from the model",
        "from the diagram",
        "from the system",
        "please",
        "entirely",
        "completely",
    ] {
        let n = plen(tail);
        if rest.len() > n && at(&rest, rest.len() - n, tail) {
            rest.truncate(rest.len() - n);
        }
    }
    // "remove the relationship between a and b" is a disconnect.
    if rest.iter().any(|x| x == "between") {
        return None;
    }
    let target = resolve_whole(model, &rest)?;
    ops(vec![Op::Remove { target }])
}

fn split_pair(model: &Model, rest: &[String], seps: &[&str]) -> Option<(String, String)> {
    for (i, x) in rest.iter().enumerate() {
        if seps.contains(&x.as_str()) && i > 0 && i + 1 < rest.len() {
            if let (Some(a), Some(b)) = (resolve_whole(model, &rest[..i]), resolve_whole(model, &rest[i + 1..])) {
                return Some((a, b));
            }
        }
    }
    None
}

fn disconnect(model: &Model, w: &[String]) -> Option<Command> {
    let v = [
        "disconnect",
        "unlink",
        "remove the relationship between",
        "remove the connection between",
        "remove the link between",
        "delete the relationship between",
    ]
    .into_iter()
    .find(|v| at(w, 0, v))?;
    let (a, b) = split_pair(model, &w[plen(v)..], &["from", "and", "to"])?;
    if !model.relationships.iter().any(|r| r.from == a && r.to == b) && model.relationships.iter().any(|r| r.from == b && r.to == a) {
        return ops(vec![Op::Unrelate {
            id: None,
            from: Some(b),
            to: Some(a),
        }]);
    }
    ops(vec![Op::Unrelate {
        id: None,
        from: Some(a),
        to: Some(b),
    }])
}

/// Technology after "using/via/over/with/in/on".
fn trailing_tech(rest: &[String]) -> (usize, Option<String>) {
    for (i, x) in rest.iter().enumerate() {
        if ["using", "via", "over", "through", "with"].contains(&x.as_str()) && i + 1 < rest.len() {
            let t = strip_articles(&rest[i + 1..]);
            let end = t
                .iter()
                .position(|x| ["to", "for", "because", "so", "and"].contains(&x.as_str()))
                .unwrap_or(t.len());
            if end > 0 {
                return (i, Some(tech_name(&t[..end])));
            }
        }
    }
    (rest.len(), None)
}

fn connect(model: &Model, w: &[String]) -> Option<Command> {
    let v = ["connect", "link", "hook up"].into_iter().find(|v| at(w, 0, v))?;
    let rest = &w[plen(v)..];
    let (cut, tech) = trailing_tech(rest);
    let (from, to) = split_pair(model, &rest[..cut], &["to", "with", "and"])?;
    ops(vec![Op::Relate {
        id: None,
        from,
        to,
        label: Some("Uses".into()),
        technology: tech,
        interaction: None,
        status: None,
    }])
}

fn relate(model: &Model, w: &[String]) -> Option<Command> {
    // Earliest, then longest, verb phrase whose both sides name elements.
    for i in 1..w.len() {
        let mut best: Option<&Verb> = None;
        for v in VERBS {
            if verb_at(w, i, v.phrase) && best.map(|b| plen(v.phrase) > plen(b.phrase)).unwrap_or(true) {
                best = Some(v);
            }
        }
        if let Some(b) = best {
            // Only accept if both sides resolve.
            let mut left: &[String] = &w[..i];
            while let Some(last) = left.last() {
                if MODALS.contains(&last.as_str()) {
                    left = &left[..left.len() - 1];
                } else {
                    break;
                }
            }
            if left.is_empty() {
                continue;
            }
            let Some(from) = resolve_suffix(model, left) else { continue };
            let right = strip_articles(&w[i + plen(b.phrase)..]);
            let Some((to, used)) = resolve_prefix(model, right) else { continue };
            if from == to {
                continue;
            }
            let after = &right[used..];
            let (cut, tech) = trailing_tech(after);
            // "... to place orders" gives a purpose label.
            let purpose = after[..cut]
                .iter()
                .position(|x| x == "to" || x == "for")
                .map(|p| &after[p + 1..cut])
                .filter(|p| !p.is_empty() && p.len() <= 8)
                .map(|p| {
                    let mut p = p.to_vec();
                    p[0] = third_person(&p[0]);
                    sentence_case(&p)
                });
            let label = purpose.unwrap_or_else(|| b.label.to_string());
            return ops(vec![Op::Relate {
                id: None,
                from,
                to,
                label: Some(label),
                technology: tech,
                interaction: (b.interaction != Interaction::Sync).then_some(b.interaction),
                status: None,
            }]);
        }
    }
    None
}

fn add(model: &Model, w: &[String], ctx: &Context) -> Option<Command> {
    let vpos = w
        .iter()
        .take(4)
        .position(|x| ["add", "create", "introduce", "model"].contains(&x.as_str()))?;
    let mut rest: Vec<String> = strip_articles(&w[vpos + 1..]).to_vec();
    let mut status = None;
    if rest.first().map(|x| x == "proposed" || x == "planned").unwrap_or(false) {
        status = Some(Status::Proposed);
        rest.remove(0);
        rest = strip_articles(&rest).to_vec();
    }
    // Pull out the technology and placement clauses first.
    const PLACE: &[&str] = &[
        "inside of",
        "inside",
        "within",
        "in",
        "into",
        "to",
        "under",
        "as part of",
        "part of",
        "for",
    ];
    const TECHW: &[&str] = &[
        "written in",
        "built with",
        "built on",
        "implemented in",
        "based on",
        "using",
        "with",
        "running on",
        "on",
    ];
    let mut tech: Option<String> = None;
    let mut parent: Option<String> = None;
    let mut cut = rest.len();
    let mut i = 0;
    while i < rest.len() {
        if let Some(t) = TECHW.iter().find(|t| at(&rest, i, t)) {
            let s = i + plen(t);
            let e = (s..rest.len())
                .find(|&j| PLACE.iter().any(|p| at(&rest, j, p)) || rest[j] == "and" || rest[j] == "called" || rest[j] == "named")
                .unwrap_or(rest.len());
            if e > s {
                tech = Some(tech_name(strip_articles(&rest[s..e])));
                cut = cut.min(i);
                i = e;
                continue;
            }
        }
        if let Some(p) = PLACE.iter().find(|p| at(&rest, i, p)) {
            let s = i + plen(p);
            let e = (s..rest.len())
                .find(|&j| TECHW.iter().any(|t| at(&rest, j, t)) || rest[j] == "and")
                .unwrap_or(rest.len());
            if let Some(id) = (e > s).then(|| resolve_whole(model, &rest[s..e])).flatten() {
                parent = Some(id);
                cut = cut.min(i);
                i = e;
                continue;
            }
        }
        i += 1;
    }
    let head = &rest[..cut];
    // Name after "called"/"named" wins.
    let called = head.iter().position(|x| x == "called" || x == "named");
    let (kind_part, explicit_name) = match called {
        Some(c) => (&head[..c], Some(title_case(&head[c + 1..]))),
        None => (head, None),
    };
    // Find the kind phrase (longest match, earliest).
    let mut kind: Option<(usize, &KindWord)> = None;
    for (pos, _) in kind_part.iter().enumerate() {
        for k in KIND_WORDS {
            if at(kind_part, pos, k.phrase) && kind.map(|(p, b)| p == pos && plen(k.phrase) > plen(b.phrase)).unwrap_or(true) {
                kind = Some((pos, k));
            }
        }
        if kind.is_some() {
            break;
        }
    }
    let (kpos, kwd) = kind?;
    let before = &kind_part[..kpos];
    let after = &kind_part[kpos + plen(kwd.phrase)..];
    let mut adjective_tech = None;
    let mut before_v: Vec<String> = before.to_vec();
    // "a postgres database called x": technology adjective.
    if explicit_name.is_some() || before_v.len() == 1 {
        if let Some((_, t)) = before_v.first().and_then(|b| TECH.iter().find(|(k, _)| k == b)) {
            adjective_tech = Some(t.to_string());
            if explicit_name.is_some() || !kwd.in_name {
                before_v.clear();
            }
        }
    }
    let name = match explicit_name.filter(|n| !n.is_empty()) {
        Some(n) => n,
        None if !before_v.is_empty() => {
            let mut words = before_v.clone();
            if kwd.in_name {
                words.extend(kwd.phrase.split(' ').map(String::from));
            }
            words.extend(after.iter().cloned());
            title_case(&words)
        }
        None if !after.is_empty() => title_case(after),
        None => return None,
    };
    let mut k = kwd.kind;
    let mut archetype = kwd.archetype.map(String::from);
    // Fill in the parent from the view being looked at.
    if parent.is_none() {
        parent = match (&ctx.view, k) {
            (Some(ViewKind::Containers(s)), Kind::Container) => Some(s.clone()),
            (Some(ViewKind::Components(c)), Kind::Component) => Some(c.clone()),
            (Some(ViewKind::Components(c)), Kind::Container) => model.element(c).and_then(|e| e.parent.clone()),
            _ => None,
        };
    }
    // A "service" inside a container is a component.
    if let Some(p) = parent.as_deref().and_then(|p| model.element(p)) {
        if p.kind == Kind::Container && k == Kind::Container {
            k = Kind::Component;
            archetype = match archetype.as_deref() {
                Some("database" | "cache" | "storage") => Some("repository".into()),
                Some("batch") => Some("worker".into()),
                Some("webapp" | "mobile" | "desktop") => Some("ui".into()),
                _ => None,
            };
        }
        if p.kind == Kind::System && k == Kind::Component {
            k = Kind::Container;
            archetype = None;
        }
    }
    if matches!(k, Kind::Person | Kind::System) {
        parent = None;
    }
    ops(vec![Op::Add {
        id: None,
        kind: k,
        name,
        parent,
        archetype,
        description: None,
        technology: tech.or(adjective_tech),
        team: None,
        status,
        external: kwd.external,
        tags: vec![],
        context: None,
    }])
}

fn split_is<'a>(w: &'a [String], phrases: &[&str]) -> Option<(&'a [String], &'a [String])> {
    for i in 1..w.len() {
        for p in phrases {
            if at(w, i, p) {
                return Some((&w[..i], &w[i + plen(p)..]));
            }
        }
    }
    None
}

fn set_status(model: &Model, w: &[String]) -> Option<Command> {
    let parse = |s: &[String]| -> Option<Status> {
        let s: Vec<&String> = s
            .iter()
            .filter(|x| !["now", "being", "going", "to", "be", "as", "a"].contains(&x.as_str()))
            .collect();
        s.first().and_then(|x| x.parse::<Status>().ok())
    };
    if at(w, 0, "mark") {
        let as_ = w.iter().rposition(|x| x == "as")?;
        let target = resolve_whole(model, &w[1..as_])?;
        let status = parse(&w[as_ + 1..])?;
        return ops(vec![Op::Update {
            target,
            set: ElementPatch {
                status: Some(status),
                ..Default::default()
            },
        }]);
    }
    if let Some(v) = ["deprecate", "decommission"].iter().find(|v| at(w, 0, v)) {
        let target = resolve_whole(model, &w[plen(v)..])?;
        let status = if *v == "deprecate" { Status::Deprecated } else { Status::Removed };
        return ops(vec![Op::Update {
            target,
            set: ElementPatch {
                status: Some(status),
                ..Default::default()
            },
        }]);
    }
    let (l, r) = split_is(w, &["is", "will be", "has been", "gets"])?;
    let status = parse(r)?;
    let target = resolve_whole(model, l)?;
    ops(vec![Op::Update {
        target,
        set: ElementPatch {
            status: Some(status),
            ..Default::default()
        },
    }])
}

fn set_technology(model: &Model, w: &[String]) -> Option<Command> {
    if at(w, 0, "set the technology of") || at(w, 0, "set technology of") {
        let s = if at(w, 0, "set the") { 4 } else { 3 };
        let to = w.iter().rposition(|x| x == "to")?;
        let target = resolve_whole(model, &w[s..to])?;
        return ops(vec![Op::Update {
            target,
            set: ElementPatch {
                technology: Some(tech_name(&w[to + 1..])),
                ..Default::default()
            },
        }]);
    }
    let (l, r) = split_is(
        w,
        &[
            "is written in",
            "is built with",
            "is built on",
            "is implemented in",
            "is developed in",
            "runs on",
            "is a",
        ],
    )?;
    let r = strip_articles(r);
    if r.is_empty() {
        return None;
    }
    // "x is a react app" -> technology React; "x is a database" is a type change (below).
    let is_a = w.windows(2).any(|p| p[0] == "is" && p[1] == "a");
    let tech_words: Vec<String> = if is_a {
        let known: Vec<String> = r.iter().take_while(|x| TECH.iter().any(|(k, _)| k == *x)).cloned().collect();
        if known.is_empty() {
            return None;
        }
        known
    } else {
        r.to_vec()
    };
    let target = resolve_whole(model, l)?;
    ops(vec![Op::Update {
        target,
        set: ElementPatch {
            technology: Some(tech_name(&tech_words)),
            ..Default::default()
        },
    }])
}

fn set_team(model: &Model, w: &[String]) -> Option<Command> {
    let (l, r) = split_is(w, &["is owned by", "belongs to", "is maintained by", "is run by"])?;
    let mut r = strip_articles(r).to_vec();
    if r.last().map(|x| x == "team" || x == "squad").unwrap_or(false) {
        r.pop();
    }
    if r.is_empty() {
        return None;
    }
    let target = resolve_whole(model, l)?;
    ops(vec![Op::Update {
        target,
        set: ElementPatch {
            team: Some(title_case(&r)),
            ..Default::default()
        },
    }])
}

fn set_description(model: &Model, w: &[String]) -> Option<Command> {
    if at(w, 0, "describe") {
        let as_ = w.iter().position(|x| x == "as")?;
        let target = resolve_whole(model, &w[1..as_])?;
        let d = sentence_case(&w[as_ + 1..]);
        return ops(vec![Op::Update {
            target,
            set: ElementPatch {
                description: Some(format!("{d}.")),
                ..Default::default()
            },
        }]);
    }
    let (l, r) = split_is(w, &["is responsible for", "takes care of", "handles", "is in charge of", "manages"])?;
    if r.is_empty() {
        return None;
    }
    let target = resolve_whole(model, l)?;
    let verb = if at(w, l.len(), "handles") {
        "Handles"
    } else if at(w, l.len(), "manages") {
        "Manages"
    } else {
        "Responsible for"
    };
    let d = format!("{verb} {}.", r.join(" "));
    ops(vec![Op::Update {
        target,
        set: ElementPatch {
            description: Some(d),
            ..Default::default()
        },
    }])
}

fn set_type(model: &Model, w: &[String]) -> Option<Command> {
    let (l, r) = if at(w, 0, "make") {
        let a = w.iter().position(|x| x == "a" || x == "an")?;
        (&w[1..a], &w[a + 1..])
    } else {
        split_is(w, &["is a", "is an", "should be a", "should be an", "becomes a"])?
    };
    let target = resolve_whole(model, l)?;
    let el = model.element(&target)?;
    let rn = normalize(&r.join(" "));
    let k = KIND_WORDS
        .iter()
        .find(|k| k.phrase == rn && k.kind == el.kind && k.archetype.is_some())?;
    ops(vec![Op::Update {
        target,
        set: ElementPatch {
            archetype: k.archetype.map(String::from),
            ..Default::default()
        },
    }])
}

// ---------------------------------------------------------------------------
// The ubiquitous language: bounded contexts, the context map and terms.
//
//   "add a core bounded context called billing"     "billing is a generic subdomain"
//   "billing is downstream of sales"                "billing conforms to sales"
//   "billing uses an anticorruption layer for the payment provider"
//   "the order service belongs to the sales context"
//   "define order as a customer's request to buy"   "an invoice means ..."
//   "an order is an aggregate"                       "an order line is part of the order aggregate"
//   "a rush order is a kind of order"                "an order has one or more order lines"
//   "an order is also called a purchase"             "don't say basket, say order"
//   "order in sales is called sales order in billing" "show the context map"
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Def {
    id: Option<String>,
    name: String,
    context: Option<String>,
    kind: Option<TermKind>,
    definition: Option<String>,
    aliases: Vec<String>,
    avoid: Vec<String>,
    aggregate: Option<String>,
    is_a: Option<String>,
    maps_to: Vec<String>,
}

impl Def {
    fn op(self) -> Op {
        Op::Define {
            id: self.id,
            name: self.name,
            context: self.context,
            kind: self.kind,
            definition: self.definition,
            aliases: self.aliases,
            avoid: self.avoid,
            aggregate: self.aggregate,
            is_a: self.is_a,
            maps_to: self.maps_to,
            implemented_by: vec![],
        }
    }
}

const TERM_KINDS: &[(&str, TermKind)] = &[
    ("aggregate root", TermKind::Aggregate),
    ("aggregate", TermKind::Aggregate),
    ("entity", TermKind::Entity),
    ("value object", TermKind::ValueObject),
    ("domain event", TermKind::DomainEvent),
    ("event", TermKind::DomainEvent),
    ("command", TermKind::Command),
    ("business rule", TermKind::Policy),
    ("policy", TermKind::Policy),
    ("read model", TermKind::ReadModel),
    ("view model", TermKind::ReadModel),
    ("projection", TermKind::ReadModel),
    ("role", TermKind::Role),
    ("actor", TermKind::Role),
    ("domain service", TermKind::Service),
    ("domain concept", TermKind::Concept),
    ("concept", TermKind::Concept),
    ("term", TermKind::Concept),
];

fn term_kind_at(w: &[String], pos: usize) -> Option<(TermKind, usize)> {
    TERM_KINDS.iter().find(|(p, _)| at(w, pos, p)).map(|(p, k)| (*k, plen(p)))
}

fn singular(w: &str) -> String {
    if let Some(s) = w.strip_suffix("ies") {
        return format!("{s}y");
    }
    if w.ends_with("ss") || w.ends_with("us") || w.ends_with("is") || w.len() < 4 {
        return w.to_string();
    }
    if let Some(s) = w
        .strip_suffix("ches")
        .or_else(|| w.strip_suffix("shes"))
        .or_else(|| w.strip_suffix("xes"))
    {
        return format!("{s}{}", &w[s.len()..w.len() - 2]);
    }
    w.strip_suffix('s').unwrap_or(w).to_string()
}

fn clean_words(w: &[String]) -> Vec<String> {
    let mut v: Vec<String> = strip_articles(w)
        .iter()
        .filter(|x| !["every", "each", "any"].contains(&x.as_str()))
        .cloned()
        .collect();
    while v
        .first()
        .is_some_and(|x| ARTICLES.contains(&x.as_str()) || x == "every" || x == "each")
    {
        v.remove(0);
    }
    for x in v.iter_mut() {
        if let Some(s) = x.strip_suffix("'s") {
            *x = s.to_string();
        }
    }
    v
}

/// A bounded context named by `w` ("the billing context", "billing").
fn context_of(model: &Model, w: &[String]) -> Option<String> {
    let mut v = clean_words(w);
    for tail in ["bounded context", "context", "subdomain", "domain", "team"] {
        let n = plen(tail);
        if v.len() > n && at(&v, v.len() - n, tail) {
            v.truncate(v.len() - n);
            break;
        }
    }
    if v.is_empty() {
        return None;
    }
    resolve_context(model, &v.join(" ")).ok()
}

/// A term named by `w`, also trying the singular ("order lines").
fn term_of(model: &Model, w: &[String], hint: Option<&str>) -> Option<String> {
    let mut v = clean_words(w);
    if v.last().is_some_and(|l| l == "term" || l == "concept") && v.len() > 1 {
        v.pop();
    }
    if v.is_empty() {
        return None;
    }
    if let Ok(id) = resolve_term(model, &v.join(" "), hint) {
        return Some(id);
    }
    let last = v.len() - 1;
    v[last] = singular(&v[last]);
    resolve_term(model, &v.join(" "), hint).ok()
}

/// The context new terms go to: the language being looked at, or the only one.
fn default_context(model: &Model, ctx: &Context) -> Option<String> {
    match &ctx.view {
        Some(ViewKind::Domain(c)) if model.context(c).is_some() => Some(c.clone()),
        _ if model.contexts.len() == 1 => Some(model.contexts[0].id.clone()),
        _ => None,
    }
}

/// Split "… in the billing context" / "… in billing" off the end.
fn split_context_suffix(model: &Model, w: &[String]) -> (Vec<String>, Option<String>) {
    for i in (1..w.len()).rev() {
        if w[i] == "in" || w[i] == "within" {
            if let Some(c) = context_of(model, &w[i + 1..]) {
                return (w[..i].to_vec(), Some(c));
            }
        }
    }
    (w.to_vec(), None)
}

/// Split "in billing, …" off the start.
fn split_context_prefix(model: &Model, w: &[String]) -> (Vec<String>, Option<String>) {
    if w.first().is_some_and(|x| x == "in" || x == "within") {
        for k in (2..w.len().min(6)).rev() {
            if let Some(c) = context_of(model, &w[1..k]) {
                return (w[k..].to_vec(), Some(c));
            }
        }
    }
    (w.to_vec(), None)
}

/// An existing term (id, name) or a new one (name, context).
fn term_target(model: &Model, w: &[String], context: Option<String>, ctx: &Context) -> Option<Def> {
    let (w, explicit) = split_context_suffix(model, w);
    let hint = explicit.clone().or_else(|| context.clone()).or_else(|| default_context(model, ctx));
    let words = clean_words(&w);
    if words.is_empty() || words.len() > 6 {
        return None;
    }
    if let Some(id) = term_of(model, &words, hint.as_deref()) {
        let t = model.term(&id)?;
        if explicit.is_none() || t.context == explicit {
            return Some(Def {
                id: Some(id),
                name: t.name.clone(),
                ..Default::default()
            });
        }
    }
    Some(Def {
        name: title_case(&words),
        context: hint,
        ..Default::default()
    })
}

/// The id a `Def` will have once applied.
fn def_id(d: &Def) -> String {
    d.id.clone()
        .unwrap_or_else(|| crate::domain::new_term_id(d.context.as_deref(), &d.name))
}

fn language(model: &Model, w: &[String], ctx: &Context) -> Option<Command> {
    language_nav(model, w)
        .or_else(|| new_context(model, w))
        .or_else(|| subdomain(model, w))
        .or_else(|| context_map(model, w))
        .or_else(|| element_in_context(model, w))
        .or_else(|| define(model, w, ctx))
        .or_else(|| alias(model, w, ctx))
        .or_else(|| avoid(model, w, ctx))
        .or_else(|| translation(model, w))
        .or_else(|| generalisation(model, w, ctx))
        .or_else(|| aggregate_member(model, w, ctx))
        .or_else(|| term_kind(model, w, ctx))
        .or_else(|| add_term(model, w, ctx))
        .or_else(|| associate(model, w, ctx))
}

fn language_nav(model: &Model, w: &[String]) -> Option<Command> {
    const NAV: &[&str] = &[
        "zoom into",
        "zoom in on",
        "zoom in to",
        "go to",
        "go into",
        "navigate to",
        "switch to",
        "open",
        "show me",
        "show",
        "look at",
        "drill into",
    ];
    let v = NAV.iter().find(|v| at(w, 0, v))?;
    let rest = clean_words(&w[plen(v)..]);
    let s = rest.join(" ");
    if [
        "context map",
        "contexts",
        "bounded contexts",
        "strategic design",
        "domain map",
        "map of the contexts",
        "map of contexts",
    ]
    .contains(&s.as_str())
    {
        return Some(Command::Navigate {
            view: ViewKind::ContextMap.key(),
        });
    }
    for lead in [
        "ubiquitous language of",
        "language of",
        "glossary of",
        "vocabulary of",
        "terms of",
        "domain model of",
        "glossary for",
        "language for",
        "terms in",
    ] {
        if at(&rest, 0, lead) {
            let c = context_of(model, &rest[plen(lead)..])?;
            return Some(Command::Navigate {
                view: ViewKind::Domain(c).key(),
            });
        }
    }
    for tail in [
        "ubiquitous language",
        "language",
        "glossary",
        "vocabulary",
        "terms",
        "domain model",
        "bounded context",
    ] {
        let n = plen(tail);
        if rest.len() > n && at(&rest, rest.len() - n, tail) {
            let c = context_of(model, &rest[..rest.len() - n])?;
            return Some(Command::Navigate {
                view: ViewKind::Domain(c).key(),
            });
        }
    }
    if rest.len() > 1 && rest.last().is_some_and(|l| l == "context") {
        let head = &rest[..rest.len() - 1];
        if resolve_scored(model, &head.join(" ")).is_none() {
            let c = context_of(model, head)?;
            return Some(Command::Navigate {
                view: ViewKind::Domain(c).key(),
            });
        }
    }
    None
}

fn subdomain_at(w: &[String], pos: usize) -> Option<SubdomainType> {
    match w.get(pos).map(String::as_str) {
        Some("core") => Some(SubdomainType::Core),
        Some("supporting") | Some("support") => Some(SubdomainType::Supporting),
        Some("generic") => Some(SubdomainType::Generic),
        _ => None,
    }
}

fn context_op(model: &Model, name_words: &[String], subdomain: Option<SubdomainType>) -> Op {
    match context_of(model, name_words) {
        Some(id) => Op::Context {
            name: model.context(&id).unwrap().name.clone(),
            id: Some(id),
            subdomain,
            description: None,
            team: None,
            namespace: None,
        },
        None => Op::Context {
            id: None,
            name: title_case(&clean_words(name_words)),
            subdomain,
            description: None,
            team: None,
            namespace: None,
        },
    }
}

fn new_context(model: &Model, w: &[String]) -> Option<Command> {
    if let Some((x, rest)) = split_is(
        w,
        &[
            "is a new bounded context",
            "is a bounded context",
            "is its own bounded context",
            "is a separate bounded context",
        ],
    ) {
        if rest.is_empty() {
            return ops(vec![context_op(model, x, None)]);
        }
    }
    let lead = ["add", "create", "introduce", "new", "there is", "there's", "we have"]
        .iter()
        .find(|l| at(w, 0, l))?;
    let mut rest = strip_articles(&w[plen(lead)..]).to_vec();
    let sub = subdomain_at(&rest, 0);
    if sub.is_some() {
        rest.remove(0);
    }
    let noun = ["bounded context", "context", "subdomain", "sub domain", "domain"]
        .iter()
        .find(|n| at(&rest, 0, n))?;
    rest.drain(..plen(noun));
    // "add a domain event called …" is a term, not a context
    if noun.ends_with("domain") && !["called", "named", "for"].iter().any(|c| at(&rest, 0, c)) {
        return None;
    }
    for c in ["called", "named", "for"] {
        if at(&rest, 0, c) {
            rest.remove(0);
        }
    }
    if rest.is_empty() || rest.len() > 5 {
        return None;
    }
    ops(vec![context_op(model, &rest, sub)])
}

fn subdomain(model: &Model, w: &[String]) -> Option<Command> {
    let i = (1..w.len()).find(|&i| w[i] == "is")?;
    let mut rest: Vec<String> = w[i + 1..]
        .iter()
        .filter(|x| !["a", "an", "the", "our", "part", "of"].contains(&x.as_str()))
        .cloned()
        .collect();
    let sub = subdomain_at(&rest, 0)?;
    rest.remove(0);
    let ok = rest
        .iter()
        .all(|x| ["domain", "subdomain", "sub", "context", "bounded"].contains(&x.as_str()));
    if !ok || (rest.is_empty() && context_of(model, &w[..i]).is_none()) {
        return None;
    }
    ops(vec![context_op(model, &w[..i], Some(sub))])
}

fn context_map(model: &Model, w: &[String]) -> Option<Command> {
    use ContextPattern::*;
    // (phrase, speaker is upstream, patterns)
    const RULES: &[(&str, bool, &[ContextPattern])] = &[
        ("is downstream of", false, &[]),
        ("is downstream from", false, &[]),
        ("is upstream of", true, &[]),
        ("is upstream from", true, &[]),
        ("conforms to", false, &[Conformist]),
        ("is conformist to", false, &[Conformist]),
        ("is a conformist of", false, &[Conformist]),
        ("uses an anti corruption layer for", false, &[AnticorruptionLayer]),
        ("uses an anti corruption layer to talk to", false, &[AnticorruptionLayer]),
        ("uses an anti corruption layer towards", false, &[AnticorruptionLayer]),
        ("uses an anti corruption layer with", false, &[AnticorruptionLayer]),
        ("uses an anti corruption layer against", false, &[AnticorruptionLayer]),
        ("uses an anticorruption layer for", false, &[AnticorruptionLayer]),
        ("uses an anticorruption layer to talk to", false, &[AnticorruptionLayer]),
        ("uses an anticorruption layer towards", false, &[AnticorruptionLayer]),
        ("uses an anticorruption layer with", false, &[AnticorruptionLayer]),
        ("uses an anticorruption layer against", false, &[AnticorruptionLayer]),
        ("uses an acl for", false, &[AnticorruptionLayer]),
        ("has an anti corruption layer for", false, &[AnticorruptionLayer]),
        ("has an anticorruption layer for", false, &[AnticorruptionLayer]),
        ("protects itself from", false, &[AnticorruptionLayer]),
        ("is a customer of", false, &[CustomerSupplier]),
        ("supplies", true, &[CustomerSupplier]),
        ("is a supplier for", true, &[CustomerSupplier]),
        ("is a supplier of", true, &[CustomerSupplier]),
        ("is the supplier for", true, &[CustomerSupplier]),
        ("offers an open host service to", true, &[OpenHostService]),
        ("offers an open host service for", true, &[OpenHostService]),
        ("provides an open host service to", true, &[OpenHostService]),
        ("provides an open host service for", true, &[OpenHostService]),
        ("exposes an open host service to", true, &[OpenHostService]),
        ("exposes an open host service for", true, &[OpenHostService]),
        ("offers a published language to", true, &[PublishedLanguage]),
        ("provides a published language to", true, &[PublishedLanguage]),
        ("is a partner of", true, &[Partnership]),
        ("partners with", true, &[Partnership]),
        ("has a partnership with", true, &[Partnership]),
        ("works in partnership with", true, &[Partnership]),
        ("shares a kernel with", true, &[SharedKernel]),
        ("has a shared kernel with", true, &[SharedKernel]),
        ("goes separate ways from", true, &[SeparateWays]),
        ("depends on", false, &[]),
    ];
    let (x, y, upstream, patterns) = RULES
        .iter()
        .find_map(|(p, up, pats)| split_is(w, &[p]).map(|(x, y)| (x, y, *up, *pats)))?;
    let (a, b) = (context_of(model, x)?, context_of(model, y)?);
    if a == b {
        return None;
    }
    // "depends on" is also an element relationship: only when no element is named
    if patterns.is_empty()
        && !upstream
        && w.iter().any(|t| t == "depends")
        && (resolve_scored(model, &x.join(" ")).is_some() || resolve_scored(model, &y.join(" ")).is_some())
    {
        return None;
    }
    let (u, d) = if upstream { (a, b) } else { (b, a) };
    let mut all: Vec<ContextPattern> = model
        .context_map
        .iter()
        .find(|r| (r.upstream == u && r.downstream == d) || (r.upstream == d && r.downstream == u))
        .map(|r| r.patterns.clone())
        .unwrap_or_default();
    for p in patterns {
        if !all.contains(p) {
            all.push(*p);
        }
    }
    ops(vec![Op::MapContexts {
        upstream: u,
        downstream: d,
        patterns: all,
        description: None,
    }])
}

fn element_in_context(model: &Model, w: &[String]) -> Option<Command> {
    let ends_ctx = |r: &[String]| r.last().is_some_and(|l| l == "context" || l == "subdomain");
    let (x, y) = if let Some(v) = ["put", "move", "assign"].iter().find(|v| at(w, 0, v)) {
        let rest = &w[plen(v)..];
        let i = (1..rest.len()).find(|&i| ["in", "into", "to", "under"].contains(&rest[i].as_str()))?;
        (rest[..i].to_vec(), rest[i + 1..].to_vec())
    } else {
        let (x, y) = split_is(w, &["belongs to", "is part of", "is in", "lives in", "sits in", "is owned by"])?;
        (x.to_vec(), y.to_vec())
    };
    if !ends_ctx(&y) {
        return None;
    }
    let c = context_of(model, &y)?;
    let id = resolve_whole(model, &x)?;
    ops(vec![Op::Update {
        target: id,
        set: ElementPatch {
            context: Some(c),
            ..Default::default()
        },
    }])
}

fn define(model: &Model, w: &[String], ctx: &Context) -> Option<Command> {
    let (w, pre) = split_context_prefix(model, w);
    let (x, d): (Vec<String>, Vec<String>) = if at(&w, 0, "define") {
        let (x, d) = split_is(&w[1..], &["as", "to be"])?;
        (x.to_vec(), d.to_vec())
    } else if at(&w, 0, "by") {
        let (x, d) = split_is(&w[1..], &["we mean", "i mean", "you mean"])?;
        (x.to_vec(), d.to_vec())
    } else if let Some(l) = ["the definition of", "definition of", "our definition of"]
        .iter()
        .find(|l| at(&w, 0, l))
    {
        let (x, d) = split_is(&w[plen(l)..], &["is"])?;
        (x.to_vec(), d.to_vec())
    } else {
        let (x, d) = split_is(&w, &["is defined as", "means", "is what we call", "stands for"])?;
        (x.to_vec(), d.to_vec())
    };
    if d.len() < 2 {
        return None;
    }
    let mut def = term_target(model, &x, pre, ctx)?;
    def.definition = Some(sentence_case(&d));
    ops(vec![def.op()])
}

/// Words that end a synonym or an avoided word: "a proposal *by* some people".
const QUALIFIERS: &[&str] = &[
    "by",
    "in",
    "when",
    "sometimes",
    "too",
    "as",
    "but",
    "because",
    "although",
    "here",
    "there",
    "anymore",
    "please",
];

fn alias(model: &Model, w: &[String], ctx: &Context) -> Option<Command> {
    let (term, other) = if let Some((x, y)) = split_is(
        w,
        &[
            "is also called",
            "is also known as",
            "is sometimes called",
            "is also referred to as",
            "aka",
            "a k a",
        ],
    ) {
        (x.to_vec(), y.to_vec())
    } else if let Some((y, x)) = split_is(
        w,
        &[
            "is another word for",
            "is a synonym for",
            "is a synonym of",
            "is another name for",
            "is short for",
        ],
    ) {
        (x.to_vec(), y.to_vec())
    } else {
        let l = ["also say", "we also say", "you can also say"].iter().find(|l| at(w, 0, l))?;
        let (y, x) = split_is(&w[plen(l)..], &["for", "instead of"])?;
        (x.to_vec(), y.to_vec())
    };
    let mut other = clean_words(&other);
    // "… also called a proposal by some people": keep the word, drop the rest
    if let Some(i) = other.iter().position(|x| QUALIFIERS.contains(&x.as_str())) {
        other.truncate(i);
    }
    if other.is_empty() || other.len() > 4 {
        return None;
    }
    let mut def = term_target(model, &term, None, ctx)?;
    def.aliases = vec![title_case(&other)];
    ops(vec![def.op()])
}

fn avoid(model: &Model, w: &[String], ctx: &Context) -> Option<Command> {
    const DONT: &[&str] = &[
        "don't say",
        "do not say",
        "dont say",
        "stop saying",
        "never say",
        "don't call it",
        "do not call it",
        "dont call it",
        "don't use",
        "do not use",
        "don't use the word",
        "do not use the word",
    ];
    let (bad, good): (Vec<String>, Vec<String>) = if let Some(l) = DONT.iter().rev().find(|l| at(w, 0, l)) {
        let (y, x) = split_is(&w[plen(l)..], &["but say", "say", "call it", "use", "instead say", "but"])?;
        (y.to_vec(), x.to_vec())
    } else if let Some(l) = ["say", "call it", "use the word", "use"].iter().find(|l| at(w, 0, l)) {
        let (x, y) = split_is(&w[plen(l)..], &["instead of", "rather than", "not"])?;
        (y.to_vec(), x.to_vec())
    } else if at(w, 0, "avoid") {
        let mut rest = &w[1..];
        for l in ["the word", "the term", "saying", "calling it", "using"] {
            if at(rest, 0, l) {
                rest = &rest[plen(l)..];
            }
        }
        let (y, x) = split_is(rest, &["for", "when you mean", "when we mean", "use", "say"])?;
        (y.to_vec(), x.to_vec())
    } else if let Some((x, y)) = split_is(w, &["not"]).filter(|(x, _)| x.first().is_some_and(|f| f == "it's" || f == "its")) {
        (y.to_vec(), x[1..].to_vec())
    } else {
        return None;
    };
    let mut bad = clean_words(&bad);
    if let Some(i) = bad.iter().position(|x| QUALIFIERS.contains(&x.as_str())) {
        bad.truncate(i);
    }
    if bad.is_empty() || bad.len() > 4 {
        return None;
    }
    let mut def = term_target(model, &good, None, ctx)?;
    def.avoid = vec![bad.join(" ")];
    ops(vec![def.op()])
}

/// "order in sales is called sales order in billing"
fn translation(model: &Model, w: &[String]) -> Option<Command> {
    let (left, right) = split_is(
        w,
        &[
            "corresponds to",
            "maps to",
            "translates to",
            "is called",
            "is known as",
            "is the same as",
            "becomes",
        ],
    )?;
    let (lx, lc) = split_context_suffix(model, left);
    let (rx, rc) = split_context_suffix(model, right);
    let (lc, rc) = (lc?, rc?);
    if lc == rc {
        return None;
    }
    let side = |x: &[String], c: &str| -> Option<Def> {
        let words = clean_words(x);
        if words.is_empty() {
            return None;
        }
        match term_of(model, &words, Some(c)).filter(|id| model.term(id).and_then(|t| t.context.as_deref()) == Some(c)) {
            Some(id) => Some(Def {
                name: model.term(&id)?.name.clone(),
                id: Some(id),
                ..Default::default()
            }),
            None => Some(Def {
                name: title_case(&words),
                context: Some(c.to_string()),
                ..Default::default()
            }),
        }
    };
    let (a, mut b) = (side(&lx, &lc)?, side(&rx, &rc)?);
    let a_id = def_id(&a);
    b.maps_to = vec![a_id];
    let mut v = vec![];
    if a.id.is_none() {
        v.push(a.op());
    }
    v.push(b.op());
    ops(v)
}

fn generalisation(model: &Model, w: &[String], ctx: &Context) -> Option<Command> {
    let (x, y) = split_is(
        w,
        &[
            "is a kind of",
            "is a type of",
            "is a special kind of",
            "is a sort of",
            "is a subtype of",
            "is a specialisation of",
            "is a specialization of",
            "is a form of",
            "are a kind of",
            "are a type of",
        ],
    )?;
    let parent = term_target(model, y, None, ctx)?;
    let parent_ctx = parent
        .context
        .clone()
        .or_else(|| parent.id.as_deref().and_then(|i| model.term(i)).and_then(|t| t.context.clone()));
    let mut child = term_target(model, x, parent_ctx, ctx)?;
    child.is_a = Some(def_id(&parent));
    let mut v = vec![];
    if parent.id.is_none() {
        v.push(parent.op());
    }
    v.push(child.op());
    ops(v)
}

fn aggregate_member(model: &Model, w: &[String], ctx: &Context) -> Option<Command> {
    let (x, y) = split_is(w, &["belongs to", "is part of", "is in", "lives in", "sits in", "is inside"])?;
    let y = clean_words(y);
    if y.last()? != "aggregate" || y.len() < 2 {
        return None;
    }
    let mut agg = term_target(model, &y[..y.len() - 1], None, ctx)?;
    let agg_ctx = agg
        .context
        .clone()
        .or_else(|| agg.id.as_deref().and_then(|i| model.term(i)).and_then(|t| t.context.clone()));
    let mut member = term_target(model, x, agg_ctx, ctx)?;
    member.aggregate = Some(def_id(&agg));
    let mut v = vec![];
    if agg.id.is_none()
        || model
            .term(agg.id.as_deref().unwrap_or(""))
            .is_some_and(|t| t.kind == TermKind::Concept)
    {
        agg.kind = Some(TermKind::Aggregate);
        v.push(agg.op());
    }
    v.push(member.op());
    ops(v)
}

fn term_kind(model: &Model, w: &[String], ctx: &Context) -> Option<Command> {
    let i = (1..w.len()).find(|&i| w[i] == "is" || w[i] == "are")?;
    let (x, rest) = (&w[..i], strip_articles(&w[i + 1..]));
    let (kind, n) = term_kind_at(rest, 0)?;
    let (tail, explicit) = split_context_suffix(model, &rest[n..]);
    if !tail.is_empty() {
        return None;
    }
    let words = clean_words(x);
    let hint = explicit.clone().or_else(|| default_context(model, ctx));
    let is_term = term_of(model, &words, hint.as_deref()).is_some();
    if !is_term
        && (resolve_scored(model, &words.join(" ")).is_some() || (hint.is_none() && model.contexts.is_empty() && model.terms.is_empty()))
    {
        return None; // an element ("the order service is a service"): not ours
    }
    let mut def = term_target(model, x, explicit, ctx)?;
    def.kind = Some(kind);
    ops(vec![def.op()])
}

fn add_term(model: &Model, w: &[String], ctx: &Context) -> Option<Command> {
    let lead = ["add", "define", "create", "new", "introduce"].iter().find(|l| at(w, 0, l))?;
    let rest = strip_articles(&w[plen(lead)..]);
    let (kind, n) = term_kind_at(rest, 0).or_else(|| at(rest, 0, "word").then_some((TermKind::Concept, 1)))?;
    let mut rest = rest[n..].to_vec();
    for c in ["called", "named", "for"] {
        if at(&rest, 0, c) {
            rest.remove(0);
        }
    }
    if rest.is_empty() {
        return None;
    }
    let mut def = term_target(model, &rest, None, ctx)?;
    def.kind = Some(kind);
    ops(vec![def.op()])
}

fn cardinality_at(w: &[String]) -> (Option<String>, usize) {
    const CARDS: &[(&str, &str)] = &[
        ("one or more", "1..*"),
        ("at least one", "1..*"),
        ("zero or more", "0..*"),
        ("zero or one", "0..1"),
        ("at most one", "0..1"),
        ("an optional", "0..1"),
        ("optionally a", "0..1"),
        ("optionally an", "0..1"),
        ("exactly one", "1"),
        ("a single", "1"),
        ("one", "1"),
        ("many", "0..*"),
        ("several", "0..*"),
        ("multiple", "0..*"),
        ("lots of", "0..*"),
        ("a list of", "0..*"),
        ("a", "1"),
        ("an", "1"),
    ];
    if let Some((p, c)) = CARDS.iter().find(|(p, _)| at(w, 0, p)) {
        return (Some(c.to_string()), plen(p));
    }
    match w.first().and_then(|n| n.parse::<u32>().ok()) {
        Some(n) => (Some(n.to_string()), 1),
        None => (None, 0),
    }
}

fn associate(model: &Model, w: &[String], ctx: &Context) -> Option<Command> {
    const VERBS: &[&str] = &[
        "has",
        "have",
        "contains",
        "contain",
        "includes",
        "include",
        "holds",
        "references",
        "refers to",
        "is made of",
        "consists of",
        "owns",
        "raises",
        "emits",
        "produces",
        "triggers",
        "is computed from",
        "is derived from",
        "is shown as",
        "is drawn as",
        "results in",
        "is assigned to",
        "is placed by",
        "places",
        "creates",
        "issues",
        "reads",
        "writes",
        "pays",
        "settles",
    ];
    let hint = default_context(model, ctx);
    for i in 1..w.len() {
        let Some(v) = VERBS.iter().find(|v| at(w, i, v)) else { continue };
        let from = term_of(model, &w[..i], hint.as_deref())?;
        let fctx = model.term(&from).and_then(|t| t.context.clone());
        let rest = &w[i + plen(v)..];
        let (card, n) = cardinality_at(rest);
        let to = term_of(model, &rest[n..], fctx.as_deref().or(hint.as_deref()))?;
        let verb = match *v {
            "have" => "has",
            "contain" => "contains",
            "include" => "includes",
            v => v,
        };
        return ops(vec![Op::RelateTerms {
            from,
            verb: verb.to_string(),
            to,
            cardinality: card,
        }]);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{apply_all, parse_ops};

    fn model() -> Model {
        let ops = parse_ops(
            r#"[{"op":"add","kind":"person","name":"Customer"},
                {"op":"add","kind":"system","name":"Shop"},
                {"op":"add","kind":"container","name":"Web App","in":"shop","type":"webapp"},
                {"op":"add","kind":"container","name":"Order Service","in":"shop"},
                {"op":"add","kind":"container","name":"Orders DB","in":"shop","type":"database"}]"#,
        )
        .unwrap();
        apply_all(&Model::new("Shop"), &ops).unwrap().0
    }

    fn one(text: &str) -> Command {
        let r = interpret(&model(), text, &Context::default());
        assert_eq!(r.len(), 1, "{text}: {r:?}");
        r[0].command.clone()
    }

    fn single_op(text: &str) -> Op {
        match one(text) {
            Command::Ops { ops } => {
                assert_eq!(ops.len(), 1);
                ops[0].clone()
            }
            c => panic!("{text}: {c:?}"),
        }
    }

    #[test]
    fn add_commands() {
        match single_op("Add a service called payment service inside the shop written in Go") {
            Op::Add {
                kind,
                name,
                parent,
                technology,
                archetype,
                ..
            } => {
                assert_eq!(kind, Kind::Container);
                assert_eq!(name, "Payment Service");
                assert_eq!(parent.as_deref(), Some("shop"));
                assert_eq!(technology.as_deref(), Some("Go"));
                assert_eq!(archetype.as_deref(), Some("service"));
            }
            o => panic!("{o:?}"),
        }
        match single_op("ok so let's add a redis cache to the shop") {
            Op::Add {
                name,
                archetype,
                technology,
                parent,
                ..
            } => {
                assert_eq!(name, "Redis Cache");
                assert_eq!(archetype.as_deref(), Some("cache"));
                assert_eq!(technology.as_deref(), Some("Redis"));
                assert_eq!(parent.as_deref(), Some("shop"));
            }
            o => panic!("{o:?}"),
        }
        match single_op("speculos, add an external system called Stripe") {
            Op::Add { kind, external, name, .. } => {
                assert_eq!(kind, Kind::System);
                assert!(external);
                assert_eq!(name, "Stripe");
            }
            o => panic!("{o:?}"),
        }
        match single_op("add a repository called order repo in the order service") {
            Op::Add { kind, parent, .. } => {
                assert_eq!(kind, Kind::Component);
                assert_eq!(parent.as_deref(), Some("order-service"));
            }
            o => panic!("{o:?}"),
        }
    }

    #[test]
    fn add_uses_view_context() {
        let ctx = Context {
            view: Some(ViewKind::Containers("shop".into())),
        };
        let r = interpret(&model(), "create a message queue called events", &ctx);
        match &r[0].command {
            Command::Ops { ops } => assert!(matches!(&ops[0], Op::Add { parent: Some(p), .. } if p == "shop")),
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn relationships() {
        match single_op("so basically the web app calls the order service over https") {
            Op::Relate {
                from,
                to,
                label,
                technology,
                ..
            } => {
                assert_eq!(from, "web-app");
                assert_eq!(to, "order-service");
                assert_eq!(label.as_deref(), Some("Calls"));
                assert_eq!(technology.as_deref(), Some("HTTPS"));
            }
            o => panic!("{o:?}"),
        }
        match single_op("the order service stores data in the orders db using sql") {
            Op::Relate { from, to, technology, .. } => {
                assert_eq!((from.as_str(), to.as_str()), ("order-service", "orders-db"));
                assert_eq!(technology.as_deref(), Some("SQL"));
            }
            o => panic!("{o:?}"),
        }
        match single_op("the order service publishes events to the web app") {
            Op::Relate { interaction, .. } => assert_eq!(interaction, Some(Interaction::Async)),
            o => panic!("{o:?}"),
        }
        match single_op("customers use the web app to buy things") {
            Op::Relate { from, label, .. } => {
                assert_eq!(from, "customer");
                assert_eq!(label.as_deref(), Some("Buys things"));
            }
            o => panic!("{o:?}"),
        }
        match single_op("connect the web app to the orders db") {
            Op::Relate { from, to, .. } => assert_eq!((from.as_str(), to.as_str()), ("web-app", "orders-db")),
            o => panic!("{o:?}"),
        }
    }

    #[test]
    fn edits_and_navigation() {
        assert!(matches!(single_op("remove the orders db"), Op::Remove { target } if target == "orders-db"));
        assert!(
            matches!(single_op("rename the web app to storefront"), Op::Update { set, .. } if set.name.as_deref() == Some("Storefront"))
        );
        assert!(matches!(single_op("mark the web app as deprecated"), Op::Update { set, .. } if set.status == Some(Status::Deprecated)));
        assert!(
            matches!(single_op("the order service is written in kotlin"), Op::Update { set, .. } if set.technology.as_deref() == Some("Kotlin"))
        );
        assert!(
            matches!(single_op("the order service is owned by the payments team"), Op::Update { set, .. } if set.team.as_deref() == Some("Payments"))
        );
        assert!(
            matches!(single_op("the order service is responsible for taking orders"), Op::Update { set, .. } if set.description.as_deref() == Some("Responsible for taking orders."))
        );
        assert_eq!(
            one("zoom into the shop"),
            Command::Navigate {
                view: "containers:shop".into()
            }
        );
        assert_eq!(
            one("show me the context of the shop"),
            Command::Navigate {
                view: "context:shop".into()
            }
        );
        assert_eq!(one("go back"), Command::Navigate { view: "..".into() });
        assert_eq!(one("show the landscape"), Command::Navigate { view: "landscape".into() });
        assert_eq!(one("undo that"), Command::Undo);
    }

    #[test]
    fn no_partial_matches_on_unknown_targets() {
        // "orders queue" does not exist; it must not resolve to "Orders DB".
        assert!(interpret(
            &model(),
            "the order service publishes events to the orders queue",
            &Context::default()
        )
        .is_empty());
        match single_op("the order service publishes events to the orders db over amqp") {
            Op::Relate { to, technology, .. } => {
                assert_eq!(to, "orders-db");
                assert_eq!(technology.as_deref(), Some("AMQP"));
            }
            o => panic!("{o:?}"),
        }
    }

    #[test]
    fn trailing_type_nouns() {
        match single_op("the web app reads from the orders db database") {
            Op::Relate { to, .. } => assert_eq!(to, "orders-db"),
            o => panic!("{o:?}"),
        }
        let r = interpret(
            &model(),
            "add a queue called order events in the shop. The order service publishes events to the order events queue.",
            &Context::default(),
        );
        assert_eq!(r.len(), 2, "{r:?}");
    }

    #[test]
    fn tolerates_recognition_errors() {
        match single_op("let's add a cue called order events inside the shop") {
            Op::Add { archetype, name, .. } => {
                assert_eq!(archetype.as_deref(), Some("queue"));
                assert_eq!(name, "Order Events");
            }
            o => panic!("{o:?}"),
        }
    }

    #[test]
    fn ignores_chatter() {
        assert!(interpret(&model(), "I had a great weekend, thanks for asking", &Context::default()).is_empty());
        assert!(interpret(&model(), "what do you think about latency", &Context::default()).is_empty());
    }

    #[test]
    fn multiple_commands() {
        let r = interpret(
            &model(),
            "Add a person called Admin. Then the admin uses the web app.",
            &Context::default(),
        );
        assert_eq!(r.len(), 2);
        let r = interpret(&model(), "zoom into the shop and then remove the orders db", &Context::default());
        assert_eq!(r.len(), 2);
    }

    /// Interpret and apply every utterance in turn; panics on anything not understood.
    fn say_all(mut m: Model, lines: &[&str], view: Option<&str>) -> Model {
        let ctx = Context {
            view: view.map(|v| ViewKind::parse(v).unwrap()),
        };
        for line in lines {
            let r = interpret(&m, line, &ctx);
            assert!(!r.is_empty(), "not understood: {line}");
            for i in r {
                match i.command {
                    Command::Ops { ops } => m = apply_all(&m, &ops).map_err(|(_, e)| format!("{line}: {e} ({ops:?})")).unwrap().0,
                    c => panic!("{line}: unexpected {c:?}"),
                }
            }
        }
        m
    }

    #[test]
    fn strategic_design_by_voice() {
        let m = say_all(
            model(),
            &[
                "add a core bounded context called sales",
                "add a context called billing",
                "billing is a generic subdomain",
                "billing is downstream of sales",
                "billing conforms to sales",
                "add a bounded context called payments",
                "billing uses an anti-corruption layer for the payments context",
                "the order service belongs to the sales context",
            ],
            None,
        );
        assert_eq!(m.context("sales").unwrap().subdomain, SubdomainType::Core);
        assert_eq!(m.context("billing").unwrap().subdomain, SubdomainType::Generic);
        let r = &m.context_map[0];
        assert_eq!((r.upstream.as_str(), r.downstream.as_str()), ("sales", "billing"));
        assert_eq!(r.patterns, vec![ContextPattern::Conformist]);
        assert_eq!(m.context_map[1].patterns, vec![ContextPattern::AnticorruptionLayer]);
        assert_eq!(m.context_map[1].upstream, "payments");
        assert_eq!(m.element("order-service").unwrap().context.as_deref(), Some("sales"));
    }

    #[test]
    fn ubiquitous_language_by_voice() {
        let base = say_all(
            model(),
            &["add a core bounded context called sales", "add a context called billing"],
            None,
        );
        let m = say_all(
            base,
            &[
                "define order as a customer's request to buy products",
                "an order is an aggregate",
                "an order line is part of the order aggregate",
                "an order has one or more order lines",
                "a rush order is a kind of order",
                "an order is also called a purchase by some people",
                "don't say basket, say order",
                "add a domain event called order placed",
                "order placed means an order was accepted",
            ],
            Some("domain:sales"),
        );
        let order = m.term("sales.order").expect("order defined in the context being looked at");
        assert_eq!(order.definition.as_deref(), Some("A customer's request to buy products"));
        assert_eq!(order.kind, TermKind::Aggregate);
        assert_eq!(order.aliases, vec!["Purchase"]);
        assert_eq!(order.avoid, vec!["basket"]);
        assert_eq!(order.relations[0].to, "sales.order-line");
        assert_eq!(order.relations[0].cardinality.as_deref(), Some("1..*"));
        assert_eq!(m.term("sales.order-line").unwrap().aggregate.as_deref(), Some("sales.order"));
        assert_eq!(m.term("sales.rush-order").unwrap().is_a.as_deref(), Some("sales.order"));
        assert_eq!(m.term("sales.order-placed").unwrap().kind, TermKind::DomainEvent);
        assert!(m.term("sales.order-placed").unwrap().definition.is_some());

        // translations between contexts, and context prefixes
        let m = say_all(
            m,
            &[
                "order in sales is called sales order in billing",
                "in billing, an invoice means a request for payment",
            ],
            None,
        );
        assert_eq!(m.term("billing.sales-order").unwrap().maps_to, vec!["sales.order"]);
        assert_eq!(m.term("sales.order").unwrap().maps_to, vec!["billing.sales-order"]);
        assert!(m.term("billing.invoice").is_some());
    }

    #[test]
    fn language_navigation_and_no_false_positives() {
        let m = say_all(model(), &["add a context called billing"], None);
        let nav = |t: &str| match interpret(&m, t, &Context::default()).first().map(|i| i.command.clone()) {
            Some(Command::Navigate { view }) => view,
            other => panic!("{t}: {other:?}"),
        };
        assert_eq!(nav("show me the context map"), "contextmap");
        assert_eq!(nav("zoom into the billing context"), "domain:billing");
        assert_eq!(nav("show the language of billing"), "domain:billing");
        assert_eq!(nav("zoom into the shop"), "containers:shop");
        // C4 phrasing still goes to the C4 rules
        match single_op("the web app calls the order service over https") {
            Op::Relate { .. } => {}
            o => panic!("{o:?}"),
        }
        match single_op("the orders db is a database") {
            Op::Update { .. } => {}
            o => panic!("{o:?}"),
        }
    }
}
