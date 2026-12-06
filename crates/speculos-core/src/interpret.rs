//! Rule-based interpreter: turns transcribed speech into operations.
//!
//! This is deliberately deterministic: the same utterance against the same
//! model always yields the same suggestion. It understands explicit commands
//! ("add a postgres database called orders db in the shop") and common
//! architecture phrasing ("the web app calls the order service over https").
//! Element names are resolved fuzzily against the model, so filler words
//! around them do not matter. Free-form discussion that matches no rule is
//! left to an LLM interpreter or to an agent reading the transcript.

use crate::model::{Interaction, Kind, Model, Status};
use crate::ops::{ElementPatch, Op};
use crate::resolve::{normalize, resolve_scored};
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
}
