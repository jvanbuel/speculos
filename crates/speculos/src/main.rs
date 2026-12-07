//! `speculos` — command line and server.
//!
//! Every mutating command produces core operations. When a server is running
//! on the same model file the operations are sent to it (so every open
//! browser updates live); otherwise the file is edited directly.

mod git;
mod llm;
mod server;
mod state;
mod workspace;

use anyhow::{anyhow, bail, Context, Result};
use clap::{Args, Parser, Subcommand};
use serde_json::{json, Value};
use speculos_core::interpret::{self, Command as VoiceCommand};
use speculos_core::lint::Severity;
use speculos_core::ops::{ElementPatch, Op};
use speculos_core::{
    export, format, lint, ops, view, ContextPattern, FlowStep, Interaction, Kind, Lens, Model, Status, SubdomainType, TermKind, ViewKind,
};
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

const SKILL: &str = include_str!("../../../skills/speculos/SKILL.md");

#[derive(Parser)]
#[command(name = "speculos", version, about = "Shared understanding of software architecture", long_about = None)]
struct Cli {
    #[command(flatten)]
    global: Global,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Args, Clone)]
struct Global {
    /// Model file (default: nearest speculos.yaml)
    #[arg(short, long, global = true, env = "SPECULOS_FILE")]
    file: Option<PathBuf>,
    /// Running speculos server to send changes to
    #[arg(long, global = true, env = "SPECULOS_SERVER", default_value = "http://127.0.0.1:4321")]
    server: String,
    /// Never talk to a server; edit the file directly
    #[arg(long, global = true)]
    offline: bool,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create a speculos.yaml
    Init {
        #[arg(long)]
        name: Option<String>,
        /// Start from a small example model
        #[arg(long)]
        example: bool,
    },
    /// Write the model as a folder of LikeC4 files, one per system, context and flow.
    /// The YAML file is left in place; delete it once you have checked the folder.
    Convert {
        /// The folder to create (default: `speculos/` next to the file)
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Serve the web UI, the API and live voice integration
    Serve {
        #[arg(short, long, default_value_t = 4321, env = "SPECULOS_PORT")]
        port: u16,
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Directory with the built web UI
        #[arg(long)]
        web_dir: Option<PathBuf>,
        /// Voice interpreter: off, rules, llm or hybrid
        #[arg(long, default_value = "rules")]
        interpreter: String,
        /// Apply voice suggestions without review
        #[arg(long)]
        auto_apply: bool,
        /// Serve the model from a remote git repository: clone it, then commit
        /// and push every edit and pull remote changes. `--file` is then the
        /// path inside the repository (default speculos.yaml).
        #[arg(long)]
        repo: Option<String>,
        /// Branch to clone with --repo (default: the remote's default branch)
        #[arg(long, requires = "repo")]
        branch: Option<String>,
        /// Where to keep the clone (default: ~/.cache/speculos/<repo>)
        #[arg(long, requires = "repo")]
        checkout: Option<PathBuf>,
        /// AG-UI endpoint of the chat agent (see agent/); shows the Chat tab
        #[arg(long, env = "SPECULOS_AGENT_URL")]
        agent: Option<String>,
    },
    /// Print the model as an outline (the best way for an agent to read it)
    Show {
        #[arg(long)]
        json: bool,
    },
    /// Compute a view: landscape, context:<system>, containers:<system>, components:<container>
    View {
        #[arg(default_value = "landscape")]
        view: String,
        #[arg(long, default_value = "all")]
        lens: String,
        #[arg(long)]
        flow: Option<String>,
    },
    /// List the views that exist for this model
    Views,
    /// Check the model for problems
    Lint {
        /// Exit with an error on warnings too
        #[arg(long)]
        strict: bool,
        #[arg(long)]
        json: bool,
    },
    /// Apply JSON operations (argument or stdin)
    Apply {
        /// JSON op, array of ops, or {"ops": [...]}; `-` or empty reads stdin
        ops: Option<String>,
        /// Validate only
        #[arg(long)]
        dry_run: bool,
    },
    /// Add an element
    Add {
        /// person, system, container or component
        kind: String,
        name: String,
        /// Parent element (id or name)
        #[arg(long = "in")]
        parent: Option<String>,
        /// Archetype, e.g. service, database, queue, webapp
        #[arg(long = "type", short = 't')]
        archetype: Option<String>,
        #[arg(long)]
        tech: Option<String>,
        #[arg(long, short = 'd')]
        desc: Option<String>,
        #[arg(long)]
        team: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        external: bool,
        #[arg(long)]
        id: Option<String>,
        #[arg(long = "tag")]
        tags: Vec<String>,
        /// Bounded context the element belongs to
        #[arg(long)]
        context: Option<String>,
    },
    /// Relate two elements
    Relate {
        from: String,
        to: String,
        label: Option<String>,
        #[arg(long)]
        tech: Option<String>,
        /// sync, async or data
        #[arg(long, short = 'i')]
        interaction: Option<String>,
        #[arg(long)]
        status: Option<String>,
    },
    /// Change fields of an element (empty string clears a field)
    Update {
        target: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long = "type", short = 't')]
        archetype: Option<String>,
        #[arg(long)]
        tech: Option<String>,
        /// Logo: a technology name (`python`, `postgresql`) or an image URL; empty clears
        #[arg(long)]
        logo: Option<String>,
        #[arg(long, short = 'd')]
        desc: Option<String>,
        #[arg(long)]
        team: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        external: Option<bool>,
        /// Bounded context ("" clears)
        #[arg(long)]
        context: Option<String>,
    },
    /// Remove an element (with its children and relationships)
    Remove { target: String },
    /// Remove the relationships between two elements
    Unrelate { from: String, to: String },
    /// Move an element to another parent
    Move {
        target: String,
        #[arg(long = "in")]
        parent: Option<String>,
    },
    /// Define a flow: speculos flow "Checkout" --step "customer>web:Places order" --step ...
    Flow {
        name: String,
        #[arg(long = "step", required = true)]
        steps: Vec<String>,
        #[arg(long, short = 'd')]
        desc: Option<String>,
    },
    /// Add or update a bounded context
    Context {
        name: String,
        /// core, supporting or generic
        #[arg(long = "type", short = 't')]
        subdomain: Option<String>,
        #[arg(long, short = 'd')]
        desc: Option<String>,
        #[arg(long)]
        team: Option<String>,
        #[arg(long)]
        id: Option<String>,
        /// IRI namespace of the context's ontology
        #[arg(long)]
        namespace: Option<String>,
        /// Remove the context, its terms and its context-map relations
        #[arg(long)]
        remove: bool,
    },
    /// Relate two bounded contexts on the context map
    Map {
        upstream: String,
        downstream: String,
        /// Patterns: partnership, shared-kernel, customer-supplier, conformist,
        /// anticorruption-layer, open-host-service, published-language, separate-ways
        #[arg(long = "pattern", short = 'p')]
        patterns: Vec<String>,
        #[arg(long, short = 'd')]
        desc: Option<String>,
        #[arg(long)]
        remove: bool,
    },
    /// Define a term of the ubiquitous language (or update it)
    Define {
        name: String,
        /// The definition
        definition: Option<String>,
        #[arg(long, short = 'c')]
        context: Option<String>,
        /// concept, entity, value-object, aggregate, domain-event, command, policy, service, read-model, role
        #[arg(long, short = 'k')]
        kind: Option<String>,
        #[arg(long = "alias", short = 'a')]
        aliases: Vec<String>,
        /// A word not to use for this concept
        #[arg(long = "avoid")]
        avoid: Vec<String>,
        #[arg(long)]
        aggregate: Option<String>,
        #[arg(long = "is-a")]
        is_a: Option<String>,
        /// Corresponding term in another context
        #[arg(long = "maps-to")]
        maps_to: Vec<String>,
        /// Element implementing the concept
        #[arg(long = "implemented-by")]
        implemented_by: Vec<String>,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        remove: bool,
    },
    /// Associate two terms: speculos relate-terms order contains "order line" --card "1..*"
    RelateTerms {
        from: String,
        verb: String,
        to: String,
        #[arg(long = "card")]
        cardinality: Option<String>,
        #[arg(long)]
        remove: bool,
    },
    /// Print the ubiquitous language, per bounded context
    Glossary { context: Option<String> },
    /// Import a domain ontology (Turtle/OWL) as terms of a bounded context
    Import {
        /// owl (Turtle)
        format: String,
        file: PathBuf,
        /// Bounded context for terms whose ontology doesn't name one
        #[arg(long, short = 'c')]
        context: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Interpret a sentence as a voice command would (dry run unless --apply)
    Say {
        text: String,
        #[arg(long)]
        apply: bool,
        /// View the speaker is looking at (gives context to "add a cache")
        #[arg(long)]
        view: Option<String>,
    },
    /// Show the live transcript from the running server
    Transcript {
        #[arg(long)]
        since: Option<u64>,
        #[arg(long, default_value_t = 100)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// List voice suggestions from the running server
    Suggestions {
        #[arg(long)]
        all: bool,
    },
    /// Accept a voice suggestion
    Accept { id: u64 },
    /// Reject a voice suggestion
    Reject { id: u64 },
    /// Undo the last change (running server)
    Undo,
    /// Redo (running server)
    Redo,
    /// Export: yaml, json, outline, glossary, owl (Turtle), mermaid, structurizr
    Export {
        format: String,
        #[arg(long, default_value = "landscape")]
        view: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Manage the agent skill
    Skill {
        #[command(subcommand)]
        cmd: SkillCmd,
    },
}

#[derive(Subcommand)]
enum SkillCmd {
    /// Install the speculos agent skill into a project (default .claude/skills/speculos)
    Install {
        #[arg(long, default_value = ".claude/skills")]
        dir: PathBuf,
    },
    /// Print the skill
    Print,
}

fn parse_opt<T: std::str::FromStr<Err = String>>(v: Option<String>) -> Result<Option<T>> {
    v.map(|s| s.parse::<T>().map_err(|e| anyhow!(e))).transpose()
}

struct Ctx {
    g: Global,
    file: PathBuf,
    http: reqwest::Client,
}

impl Ctx {
    /// The server, if one is running on the same file.
    async fn server(&self) -> Option<String> {
        if self.g.offline {
            return None;
        }
        let base = self.g.server.trim_end_matches('/').to_string();
        let info: Value = self
            .http
            .get(format!("{base}/api/info"))
            .timeout(Duration::from_millis(500))
            .send()
            .await
            .ok()?
            .json()
            .await
            .ok()?;
        let theirs = PathBuf::from(info["file"].as_str()?);
        (workspace::canonical(&theirs) == workspace::canonical(&self.file)).then_some(base)
    }

    async fn require_server(&self) -> Result<String> {
        self.server().await.ok_or_else(|| {
            anyhow!(
                "no speculos server is running for {} (start one with `speculos serve`)",
                self.file.display()
            )
        })
    }

    async fn mutate(&self, ops_: Vec<Op>, source: &str) -> Result<()> {
        if let Some(base) = self.server().await {
            let resp = self
                .http
                .post(format!("{base}/api/ops"))
                .json(&json!({"ops": ops_, "source": source}))
                .send()
                .await?;
            let ok = resp.status().is_success();
            let v: Value = resp.json().await?;
            if !ok {
                bail!("{}", describe_error(&v));
            }
            for c in v["changes"].as_array().into_iter().flatten() {
                println!("{}", c.as_str().unwrap_or_default());
            }
            return Ok(());
        }
        let model = workspace::load(&self.file)?;
        let (next, changes) = ops::apply_all(&model, &ops_).map_err(|(i, e)| anyhow!("operation {i}: {e}"))?;
        workspace::save(&self.file, &next)?;
        for c in &changes {
            println!("{}", c.describe(&next));
        }
        Ok(())
    }
}

fn describe_error(v: &Value) -> String {
    match (v["error"].as_str(), v["index"].as_u64()) {
        (Some(e), Some(i)) => format!("operation {i}: {e}"),
        (Some(e), None) => e.to_string(),
        _ => v.to_string(),
    }
}

fn print_lint(model: &Model) -> (usize, usize) {
    let issues = lint::lint(model);
    let (mut errors, mut warnings) = (0, 0);
    for i in &issues {
        let tag = match i.severity {
            Severity::Error => {
                errors += 1;
                "error"
            }
            Severity::Warning => {
                warnings += 1;
                "warn "
            }
            Severity::Info => "info ",
        };
        println!("{tag} [{}] {}", i.rule, i.message);
    }
    if issues.is_empty() {
        println!("no issues");
    }
    (errors, warnings)
}

fn example_model(name: &str) -> Model {
    let src = r#"[
      {"op":"meta","description":"An example to get started; replace it with your own architecture."},
      {"op":"add","kind":"person","name":"Customer","description":"Buys things online"},
      {"op":"add","kind":"system","name":"Shop","description":"Lets customers browse and order products","team":"Commerce"},
      {"op":"add","kind":"system","name":"Payment Provider","external":true,"description":"Card payments"},
      {"op":"add","kind":"container","name":"Storefront","in":"shop","type":"webapp","technology":"React","description":"Product catalogue and checkout UI"},
      {"op":"add","kind":"container","name":"Order Service","in":"shop","type":"service","technology":"Go","description":"Takes and tracks orders"},
      {"op":"add","kind":"container","name":"Orders DB","in":"shop","type":"database","technology":"PostgreSQL","description":"Orders and their state"},
      {"op":"relate","from":"customer","to":"storefront","label":"Browses and orders","technology":"HTTPS"},
      {"op":"relate","from":"storefront","to":"order-service","label":"Places orders","technology":"JSON/HTTPS"},
      {"op":"relate","from":"order-service","to":"orders-db","label":"Stores orders","technology":"SQL"},
      {"op":"relate","from":"order-service","to":"payment-provider","label":"Charges cards","technology":"HTTPS"},
      {"op":"context","name":"Sales","type":"core","description":"Selling products: catalogue, cart and orders"},
      {"op":"context","name":"Payments","type":"generic","description":"Taking card payments through the provider"},
      {"op":"mapContexts","upstream":"payments","downstream":"sales","patterns":["open-host-service","anticorruption-layer"]},
      {"op":"update","target":"storefront","set":{"context":"sales"}},
      {"op":"update","target":"order-service","set":{"context":"sales"}},
      {"op":"update","target":"orders-db","set":{"context":"sales"}},
      {"op":"define","name":"Order","context":"sales","kind":"aggregate","definition":"A customer's commitment to buy a set of products","avoid":["basket"],"implementedBy":["order-service"]},
      {"op":"define","name":"Order Line","context":"sales","kind":"entity","aggregate":"sales.order","definition":"One product and its quantity in an order"},
      {"op":"relateTerms","from":"sales.order","verb":"contains","to":"sales.order-line","cardinality":"1..*"},
      {"op":"define","name":"Place Order","context":"sales","kind":"command","definition":"The customer confirms the cart"},
      {"op":"define","name":"Order Placed","context":"sales","kind":"domain-event","definition":"An order was accepted and can be paid"},
      {"op":"relateTerms","from":"sales.place-order","verb":"results in","to":"sales.order-placed"},
      {"op":"define","name":"Payment","context":"payments","kind":"aggregate","definition":"Money taken for an order, with its state at the provider","mapsTo":["sales.order"]}
    ]"#;
    let ops_ = ops::parse_ops(src).expect("example ops");
    let mut m = ops::apply_all(&Model::new(name), &ops_).expect("example applies").0;
    m.name = name.to_string();
    m
}

fn parse_step(s: &str) -> Result<FlowStep> {
    let (pair, label) = match s.split_once(':') {
        Some((p, l)) => (p, Some(l.trim().to_string())),
        None => (s, None),
    };
    let (from, to) = pair
        .split_once('>')
        .ok_or_else(|| anyhow!("step `{s}` must look like from>to[:label]"))?;
    Ok(FlowStep {
        from: from.trim().into(),
        to: to.trim().into(),
        label,
    })
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

async fn run() -> Result<()> {
    let cli = Cli::parse();
    let file = workspace::locate(cli.global.file.as_deref());
    let ctx = Ctx {
        g: cli.global.clone(),
        file,
        http: reqwest::Client::new(),
    };

    match cli.cmd {
        Cmd::Init { name, example } => {
            if ctx.file.exists() {
                bail!("{} already exists", ctx.file.display());
            }
            let name = name.unwrap_or_else(|| workspace::default_name(&ctx.file));
            let m = if example { example_model(&name) } else { Model::new(name) };
            workspace::save(&ctx.file, &m)?;
            println!("created {}", ctx.file.display());
        }
        Cmd::Convert { out } => {
            if workspace::is_folder(&ctx.file) {
                bail!("{} is already a folder", ctx.file.display());
            }
            let m = workspace::load(&ctx.file)?;
            let dir = out.unwrap_or_else(|| workspace::canonical(&ctx.file).with_file_name(workspace::DEFAULT_DIR));
            if dir.exists() {
                bail!("{} already exists", dir.display());
            }
            workspace::save(&dir, &m)?;
            let back = workspace::load(&dir).context("reading the new folder back")?;
            if !speculos_core::likec4::same_model(&m, &back) {
                bail!(
                    "{} does not read back as the same model; {} is unchanged",
                    dir.display(),
                    ctx.file.display()
                );
            }
            println!(
                "wrote {} and checked it reads back as the same model. {} is unchanged: delete it when you are happy with the folder.",
                dir.display(),
                ctx.file.display()
            );
        }
        Cmd::Serve {
            port,
            host,
            web_dir,
            interpreter,
            auto_apply,
            repo,
            branch,
            checkout,
            agent,
        } => {
            let file = match &repo {
                Some(url) => {
                    let dir = checkout.unwrap_or_else(|| git::default_checkout(url));
                    eprintln!("checking out {url} in {}", dir.display());
                    git::checkout(url, branch.as_deref(), &dir)?;
                    let inner = ctx.g.file.clone().unwrap_or_else(|| PathBuf::from(workspace::DEFAULT_FILE));
                    if inner.is_absolute() {
                        bail!("with --repo, --file is a path inside the repository");
                    }
                    dir.join(inner)
                }
                None => ctx.file.clone(),
            };
            let settings = state::Settings {
                interpreter: serde_json::from_value(json!(interpreter))
                    .map_err(|_| anyhow!("--interpreter must be off, rules, llm or hybrid"))?,
                auto_apply,
                ..Default::default()
            };
            server::serve(server::ServeOptions {
                file,
                host,
                port,
                web_dir,
                settings,
                remote: repo,
                agent,
            })
            .await?;
        }
        Cmd::Show { json } => {
            let m = workspace::load(&ctx.file)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&m)?);
            } else {
                print!("{}", export::outline(&m));
            }
        }
        Cmd::View { view: v, lens, flow } => {
            let m = workspace::load(&ctx.file)?;
            let kind = ViewKind::parse(&v).map_err(|e| anyhow!(e))?;
            let lens = Lens::parse(&lens).map_err(|e| anyhow!(e))?;
            let computed = view::compute(&m, &kind, lens, flow.as_deref())?;
            println!("{}", serde_json::to_string_pretty(&computed)?);
        }
        Cmd::Views => {
            let m = workspace::load(&ctx.file)?;
            for (k, t) in view::available_views(&m) {
                println!("{k:40} {t}");
            }
        }
        Cmd::Lint { strict, json } => {
            let m = workspace::load(&ctx.file)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&lint::lint(&m))?);
                return Ok(());
            }
            let (errors, warnings) = print_lint(&m);
            if errors > 0 || (strict && warnings > 0) {
                std::process::exit(2);
            }
        }
        Cmd::Apply { ops: src, dry_run } => {
            let src = match src.as_deref() {
                None | Some("-") => {
                    let mut s = String::new();
                    std::io::stdin().read_to_string(&mut s)?;
                    s
                }
                Some(s) => s.to_string(),
            };
            let ops_ = ops::parse_ops(&src).map_err(|e| anyhow!(e))?;
            if dry_run {
                let m = workspace::load(&ctx.file)?;
                let (next, changes) = ops::apply_all(&m, &ops_).map_err(|(i, e)| anyhow!("operation {i}: {e}"))?;
                for c in changes {
                    println!("would have {}", c.describe(&next));
                }
            } else {
                ctx.mutate(ops_, "cli").await?;
            }
        }
        Cmd::Add {
            kind,
            name,
            parent,
            archetype,
            tech,
            desc,
            team,
            status,
            external,
            id,
            tags,
            context,
        } => {
            let kind: Kind = kind.parse().map_err(|e: String| anyhow!(e))?;
            let op = Op::Add {
                id,
                kind,
                name,
                parent,
                archetype,
                description: desc,
                technology: tech,
                team,
                status: parse_opt::<Status>(status)?,
                external,
                tags,
                context,
            };
            ctx.mutate(vec![op], "cli").await?;
        }
        Cmd::Relate {
            from,
            to,
            label,
            tech,
            interaction,
            status,
        } => {
            let op = Op::Relate {
                id: None,
                from,
                to,
                label,
                technology: tech,
                interaction: parse_opt::<Interaction>(interaction)?,
                status: parse_opt::<Status>(status)?,
            };
            ctx.mutate(vec![op], "cli").await?;
        }
        Cmd::Update {
            target,
            name,
            archetype,
            tech,
            logo,
            desc,
            team,
            status,
            external,
            context,
        } => {
            let set = ElementPatch {
                name,
                archetype,
                description: desc,
                technology: tech,
                icon: logo,
                team,
                status: parse_opt::<Status>(status)?,
                external,
                tags: None,
                context,
            };
            ctx.mutate(vec![Op::Update { target, set }], "cli").await?;
        }
        Cmd::Remove { target } => ctx.mutate(vec![Op::Remove { target }], "cli").await?,
        Cmd::Unrelate { from, to } => {
            ctx.mutate(
                vec![Op::Unrelate {
                    id: None,
                    from: Some(from),
                    to: Some(to),
                }],
                "cli",
            )
            .await?
        }
        Cmd::Move { target, parent } => ctx.mutate(vec![Op::Move { target, parent }], "cli").await?,
        Cmd::Flow { name, steps, desc } => {
            let steps = steps.iter().map(|s| parse_step(s)).collect::<Result<Vec<_>>>()?;
            ctx.mutate(
                vec![Op::Flow {
                    id: None,
                    name,
                    description: desc,
                    steps,
                }],
                "cli",
            )
            .await?;
        }
        Cmd::Say { text, apply, view: v } => {
            let m = workspace::load(&ctx.file)?;
            let ictx = interpret::Context {
                view: v.as_deref().map(ViewKind::parse).transpose().map_err(|e| anyhow!(e))?,
            };
            let result = interpret::interpret(&m, &text, &ictx);
            if result.is_empty() {
                println!("(not understood by the rule interpreter)");
            }
            let mut all = vec![];
            for i in &result {
                match &i.command {
                    VoiceCommand::Ops { ops: o } => {
                        for op in o {
                            println!("{}", ops::summarize(op));
                            println!("  {}", serde_json::to_string(op)?);
                        }
                        all.extend(o.clone());
                    }
                    VoiceCommand::Navigate { view } => println!("navigate to {view}"),
                    VoiceCommand::Undo => println!("undo"),
                }
            }
            if apply && !all.is_empty() {
                ctx.mutate(all, "say").await?;
            }
        }
        Cmd::Transcript { since, limit, json } => {
            let base = ctx.require_server().await?;
            let mut url = format!("{base}/api/transcript?limit={limit}");
            if let Some(s) = since {
                url += &format!("&since={s}");
            }
            let v: Value = ctx.http.get(url).send().await?.json().await?;
            if json {
                println!("{}", serde_json::to_string_pretty(&v)?);
            } else {
                for s in v.as_array().into_iter().flatten() {
                    println!(
                        "[{}] {}: {}",
                        s["id"],
                        s["speaker"].as_str().unwrap_or("?"),
                        s["text"].as_str().unwrap_or("")
                    );
                }
            }
        }
        Cmd::Suggestions { all } => {
            let base = ctx.require_server().await?;
            let v: Value = ctx.http.get(format!("{base}/api/suggestions")).send().await?.json().await?;
            for s in v.as_array().into_iter().flatten() {
                if !all && s["status"] != "pending" {
                    continue;
                }
                println!(
                    "#{} [{}] {} said: “{}”",
                    s["id"],
                    s["status"].as_str().unwrap_or(""),
                    s["speaker"].as_str().unwrap_or(""),
                    s["text"].as_str().unwrap_or("")
                );
                for line in s["summary"].as_array().into_iter().flatten() {
                    println!("    {}", line.as_str().unwrap_or(""));
                }
            }
        }
        Cmd::Accept { id } => decide(&ctx, id, "accept").await?,
        Cmd::Reject { id } => decide(&ctx, id, "reject").await?,
        Cmd::Undo | Cmd::Redo => {
            let base = ctx.require_server().await?;
            let which = if matches!(cli.cmd, Cmd::Undo) { "undo" } else { "redo" };
            let v: Value = ctx.http.post(format!("{base}/api/{which}")).send().await?.json().await?;
            println!(
                "{}",
                if v["done"] == true {
                    format!("{which} done")
                } else {
                    format!("nothing to {which}")
                }
            );
        }
        Cmd::Context {
            name,
            subdomain,
            desc,
            team,
            id,
            namespace,
            remove,
        } => {
            let op = if remove {
                Op::RemoveContext { target: name }
            } else {
                Op::Context {
                    id,
                    name,
                    subdomain: parse_opt::<SubdomainType>(subdomain)?,
                    description: desc,
                    team,
                    namespace,
                }
            };
            ctx.mutate(vec![op], "cli").await?;
        }
        Cmd::Map {
            upstream,
            downstream,
            patterns,
            desc,
            remove,
        } => {
            let op = if remove {
                Op::UnmapContexts { upstream, downstream }
            } else {
                Op::MapContexts {
                    upstream,
                    downstream,
                    patterns: patterns
                        .iter()
                        .flat_map(|p| p.split(','))
                        .map(|p| p.parse::<ContextPattern>().map_err(|e| anyhow!(e)))
                        .collect::<Result<_>>()?,
                    description: desc,
                }
            };
            ctx.mutate(vec![op], "cli").await?;
        }
        Cmd::Define {
            name,
            definition,
            context,
            kind,
            aliases,
            avoid,
            aggregate,
            is_a,
            maps_to,
            implemented_by,
            id,
            remove,
        } => {
            let op = if remove {
                Op::Undefine {
                    target: match context {
                        Some(c) => format!("{c}.{name}"),
                        None => name,
                    },
                }
            } else {
                Op::Define {
                    id,
                    name,
                    context,
                    kind: parse_opt::<TermKind>(kind)?,
                    definition,
                    aliases,
                    avoid,
                    aggregate,
                    is_a,
                    maps_to,
                    implemented_by,
                }
            };
            ctx.mutate(vec![op], "cli").await?;
        }
        Cmd::RelateTerms {
            from,
            verb,
            to,
            cardinality,
            remove,
        } => {
            let op = if remove {
                Op::UnrelateTerms {
                    from,
                    to,
                    verb: Some(verb),
                }
            } else {
                Op::RelateTerms {
                    from,
                    verb,
                    to,
                    cardinality,
                }
            };
            ctx.mutate(vec![op], "cli").await?;
        }
        Cmd::Glossary { context } => {
            let m = workspace::load(&ctx.file)?;
            let c = match context {
                Some(c) => Some(speculos_core::resolve::resolve_context(&m, &c)?),
                None => None,
            };
            print!("{}", export::glossary(&m, c.as_deref()));
        }
        Cmd::Import {
            format: f,
            file,
            context,
            dry_run,
        } => {
            if f != "owl" && f != "ttl" && f != "turtle" {
                bail!("unknown import format `{f}` (owl)");
            }
            let src = std::fs::read_to_string(&file).with_context(|| format!("cannot read {}", file.display()))?;
            let m = workspace::load(&ctx.file)?;
            let ops = speculos_core::owl::import(&m, &src, context.as_deref()).map_err(|e| anyhow!(e))?;
            if dry_run {
                println!("{}", serde_json::to_string_pretty(&ops)?);
            } else {
                ctx.mutate(ops, "import").await?;
            }
        }
        Cmd::Export {
            format: f,
            view: v,
            output,
        } => {
            let m = workspace::load(&ctx.file)?;
            let text = match f.as_str() {
                "yaml" => format::to_yaml(&m),
                "json" => serde_json::to_string_pretty(&m)?,
                "outline" => export::outline(&m),
                "glossary" => export::glossary(&m, None),
                "owl" | "ttl" | "turtle" => speculos_core::owl::export(&m),
                "structurizr" | "dsl" => export::structurizr(&m),
                "mermaid" => {
                    let kind = ViewKind::parse(&v).map_err(|e| anyhow!(e))?;
                    export::mermaid(&view::compute(&m, &kind, Lens::All, None)?)
                }
                other => bail!("unknown format `{other}` (yaml, json, outline, glossary, owl, mermaid, structurizr)"),
            };
            match output {
                Some(p) => {
                    std::fs::write(&p, text).with_context(|| format!("cannot write {}", p.display()))?;
                    println!("wrote {}", p.display());
                }
                None => print!("{text}"),
            }
        }
        Cmd::Skill { cmd } => match cmd {
            SkillCmd::Install { dir } => {
                let target = dir.join("speculos");
                std::fs::create_dir_all(&target)?;
                let p = target.join("SKILL.md");
                std::fs::write(&p, SKILL)?;
                println!("installed {}", p.display());
            }
            SkillCmd::Print => print!("{SKILL}"),
        },
    }
    Ok(())
}

async fn decide(ctx: &Ctx, id: u64, decision: &str) -> Result<()> {
    let base = ctx.require_server().await?;
    let resp = ctx.http.post(format!("{base}/api/suggestions/{id}/{decision}")).send().await?;
    let ok = resp.status().is_success();
    let v: Value = resp.json().await?;
    if !ok {
        bail!("{}", describe_error(&v));
    }
    println!("suggestion #{id}: {decision}ed");
    Ok(())
}
