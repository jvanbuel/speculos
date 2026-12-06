//! HTTP + WebSocket server: serves the web app, exposes the model API used by
//! the CLI and agents, receives transcript segments from the voice service,
//! and keeps every client in sync.

use crate::state::{InterpreterMode, Segment, Session, Settings};
use crate::{llm, workspace};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path as AxPath, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::{SinkExt, StreamExt};
use notify::{RecursiveMode, Watcher};
use serde::Deserialize;
use serde_json::{json, Value};
use speculos_core::{export, format, lint, view, Lens, Op, ViewKind};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

pub type Shared = Arc<Mutex<Session>>;

pub struct ServeOptions {
    pub file: PathBuf,
    pub host: String,
    pub port: u16,
    pub web_dir: Option<PathBuf>,
    pub settings: Settings,
}

pub async fn serve(opts: ServeOptions) -> anyhow::Result<()> {
    let file = workspace::canonical(&opts.file);
    if !file.exists() {
        let m = speculos_core::Model::new(workspace::default_name(&file));
        workspace::save(&file, &m)?;
        eprintln!("created {}", file.display());
    }
    let model = workspace::load(&file)?;
    let text = std::fs::read_to_string(&file)?;
    let mut session = Session::new(file.clone(), model, text);
    session.settings = opts.settings;
    let shared: Shared = Arc::new(Mutex::new(session));

    watch_file(shared.clone(), file.clone())?;
    spawn_llm_worker(shared.clone());

    let api = Router::new()
        .route("/info", get(info))
        .route("/model", get(get_model))
        .route("/model.yaml", get(get_yaml))
        .route("/ops", post(post_ops))
        .route("/undo", post(undo))
        .route("/redo", post(redo))
        .route("/view", get(get_view))
        .route("/views", get(get_views))
        .route("/lint", get(get_lint))
        .route("/export", get(get_export))
        .route("/import", post(post_import))
        .route("/interpret", post(post_interpret))
        .route("/transcript", get(get_transcript).post(post_transcript))
        .route("/suggestions", get(get_suggestions))
        .route("/suggestions/{id}/{decision}", post(decide))
        .route("/settings", get(get_settings).put(put_settings))
        .route("/ws", get(ws))
        .with_state(shared.clone());

    let mut app = Router::new().nest("/api", api);
    match find_web_dir(opts.web_dir) {
        Some(dir) => {
            let index = dir.join("index.html");
            app = app.fallback_service(ServeDir::new(&dir).fallback(ServeFile::new(index)));
        }
        None => {
            eprintln!("web UI not built: run `npm install && npm run build` in web/ (API still available)");
            app = app.fallback(|| async { Html(NO_WEB) });
        }
    }
    let app = app.layer(CorsLayer::permissive());

    let addr: SocketAddr = format!("{}:{}", opts.host, opts.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    eprintln!("speculos serving {} on http://{}", file.display(), addr);
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

const NO_WEB: &str =
    "<!doctype html><title>speculos</title><body style='font-family:sans-serif;background:#0b1020;color:#e2e8f0;padding:3rem'>\
<h1>speculos</h1><p>The web UI has not been built. Run <code>npm install &amp;&amp; npm run build</code> in <code>web/</code>, \
or start <code>npm run dev</code> there for development.</p></body>";

fn find_web_dir(explicit: Option<PathBuf>) -> Option<PathBuf> {
    let mut candidates = vec![];
    if let Some(p) = explicit {
        candidates.push(p);
    }
    if let Ok(p) = std::env::var("SPECULOS_WEB_DIR") {
        candidates.push(PathBuf::from(p));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(d) = exe.parent() {
            candidates.push(d.join("web"));
            candidates.push(d.join("../../web/dist"));
            candidates.push(d.join("../share/speculos/web"));
        }
    }
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/dist"));
    candidates
        .into_iter()
        .find(|p| p.join("index.html").is_file())
        .map(|p| workspace::canonical(&p))
}

fn watch_file(shared: Shared, file: PathBuf) -> anyhow::Result<()> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
    let target = file.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(ev) = res {
            if ev.paths.iter().any(|p| p.file_name() == target.file_name()) {
                let _ = tx.send(());
            }
        }
    })?;
    watcher.watch(file.parent().unwrap_or(Path::new(".")), RecursiveMode::NonRecursive)?;
    tokio::spawn(async move {
        let _keep = watcher;
        while rx.recv().await.is_some() {
            // Debounce bursts of events from editors.
            tokio::time::sleep(Duration::from_millis(120)).await;
            while rx.try_recv().is_ok() {}
            if let Ok(text) = tokio::fs::read_to_string(&file).await {
                shared.lock().await.external_change(text);
            }
        }
    });
    Ok(())
}

/// Batches transcript for the LLM interpreter: waits for a pause in the
/// conversation, then sends the recent window to the local model.
fn spawn_llm_worker(shared: Shared) {
    tokio::spawn(async move {
        let mut context: Vec<Segment> = vec![];
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let (batch, model, url, name) = {
                let mut s = shared.lock().await;
                let quiet = s
                    .llm_pending
                    .last()
                    .map(|l| crate::state::now_ms().saturating_sub(l.at) > 2500)
                    .unwrap_or(false);
                if !quiet || !matches!(s.settings.interpreter, InterpreterMode::Llm | InterpreterMode::Hybrid) {
                    if !matches!(s.settings.interpreter, InterpreterMode::Llm | InterpreterMode::Hybrid) {
                        s.llm_pending.clear();
                    }
                    continue;
                }
                (
                    std::mem::take(&mut s.llm_pending),
                    s.model.clone(),
                    s.settings.ollama_url.clone(),
                    s.settings.ollama_model.clone(),
                )
            };
            context.extend(batch.iter().cloned());
            let keep = context.len().saturating_sub(30);
            context.drain(..keep);
            match llm::interpret(&url, &name, &model, &context).await {
                Ok(ops) if !ops.is_empty() => {
                    let last = batch.last().cloned().unwrap();
                    let joined = Segment {
                        text: batch.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join(" "),
                        ..last
                    };
                    shared.lock().await.suggest("llm", &joined, ops);
                }
                Ok(_) => {}
                Err(e) => shared.lock().await.send(json!({"type": "error", "message": e.to_string()})),
            }
        }
    });
}

fn bad(status: StatusCode, v: Value) -> Response {
    (status, Json(v)).into_response()
}

async fn info(State(s): State<Shared>) -> Json<Value> {
    let s = s.lock().await;
    Json(json!({"file": s.file.display().to_string(), "version": s.version, "name": s.model.name}))
}

async fn get_model(State(s): State<Shared>) -> Json<Value> {
    Json(s.lock().await.model_message("api", &[]))
}

async fn get_yaml(State(s): State<Shared>) -> Response {
    let s = s.lock().await;
    ([(header::CONTENT_TYPE, "text/yaml; charset=utf-8")], format::to_yaml(&s.model)).into_response()
}

#[derive(Deserialize)]
struct OpsBody {
    ops: Value,
    #[serde(default)]
    source: Option<String>,
}

async fn post_ops(State(s): State<Shared>, Json(body): Json<OpsBody>) -> Response {
    let ops: Vec<Op> = match speculos_core::ops::parse_ops(&body.ops.to_string()) {
        Ok(o) => o,
        Err(e) => return bad(StatusCode::BAD_REQUEST, json!({"error": e})),
    };
    let mut s = s.lock().await;
    match s.apply(&ops, body.source.as_deref().unwrap_or("api")) {
        Ok(r) => Json(json!(r)).into_response(),
        Err(e) => bad(StatusCode::UNPROCESSABLE_ENTITY, json!(e)),
    }
}

#[derive(Deserialize)]
struct ImportQuery {
    #[serde(default)]
    context: Option<String>,
}

/// POST a Turtle document: its classes become terms (through ordinary ops).
async fn post_import(State(s): State<Shared>, Query(q): Query<ImportQuery>, body: String) -> Response {
    let mut s = s.lock().await;
    let ops = match speculos_core::owl::import(&s.model, &body, q.context.as_deref().filter(|c| !c.is_empty())) {
        Ok(o) => o,
        Err(e) => return bad(StatusCode::BAD_REQUEST, json!({"error": e})),
    };
    match s.apply(&ops, "import") {
        Ok(r) => Json(json!(r)).into_response(),
        Err(e) => bad(StatusCode::UNPROCESSABLE_ENTITY, json!(e)),
    }
}

async fn undo(State(s): State<Shared>) -> Response {
    match s.lock().await.undo() {
        Ok(done) => Json(json!({"done": done})).into_response(),
        Err(e) => bad(StatusCode::INTERNAL_SERVER_ERROR, json!({"error": e.to_string()})),
    }
}

async fn redo(State(s): State<Shared>) -> Response {
    match s.lock().await.redo() {
        Ok(done) => Json(json!({"done": done})).into_response(),
        Err(e) => bad(StatusCode::INTERNAL_SERVER_ERROR, json!({"error": e.to_string()})),
    }
}

#[derive(Deserialize)]
struct ViewQuery {
    #[serde(default)]
    view: Option<String>,
    #[serde(default)]
    lens: Option<String>,
    #[serde(default)]
    flow: Option<String>,
    /// `context`: group nodes by bounded context
    #[serde(default)]
    group: Option<String>,
}

async fn get_view(State(s): State<Shared>, Query(q): Query<ViewQuery>) -> Response {
    let s = s.lock().await;
    let kind = match ViewKind::parse(q.view.as_deref().unwrap_or("landscape")) {
        Ok(k) => k,
        Err(e) => return bad(StatusCode::BAD_REQUEST, json!({"error": e})),
    };
    let lens = match Lens::parse(q.lens.as_deref().unwrap_or("all")) {
        Ok(l) => l,
        Err(e) => return bad(StatusCode::BAD_REQUEST, json!({"error": e})),
    };
    match view::compute(&s.model, &kind, lens, q.flow.as_deref().filter(|f| !f.is_empty())) {
        Ok(mut v) => {
            if q.group.as_deref() == Some("context") && !matches!(kind, ViewKind::ContextMap | ViewKind::Domain(_)) {
                view::group_by_context(&s.model, &mut v);
            }
            Json(json!(v)).into_response()
        }
        Err(e) => bad(StatusCode::NOT_FOUND, json!({"error": e.to_string()})),
    }
}

async fn get_views(State(s): State<Shared>) -> Json<Value> {
    let s = s.lock().await;
    let views: Vec<Value> = view::available_views(&s.model)
        .into_iter()
        .map(|(k, t)| json!({"view": k, "title": t}))
        .collect();
    Json(json!(views))
}

async fn get_lint(State(s): State<Shared>) -> Json<Value> {
    Json(json!(lint::lint(&s.lock().await.model)))
}

#[derive(Deserialize)]
struct ExportQuery {
    format: String,
    #[serde(default)]
    view: Option<String>,
}

async fn get_export(State(s): State<Shared>, Query(q): Query<ExportQuery>) -> Response {
    let s = s.lock().await;
    let text = match q.format.as_str() {
        "yaml" => format::to_yaml(&s.model),
        "json" => serde_json::to_string_pretty(&s.model).unwrap(),
        "outline" => export::outline(&s.model),
        "glossary" => export::glossary(&s.model, None),
        "structurizr" => export::structurizr(&s.model),
        "owl" | "ttl" | "turtle" => {
            let name = speculos_core::model::slugify(&s.model.name);
            return (
                [
                    (header::CONTENT_TYPE, "text/turtle; charset=utf-8".to_string()),
                    (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}.ttl\"")),
                ],
                speculos_core::owl::export(&s.model),
            )
                .into_response();
        }
        "mermaid" => {
            let kind = match ViewKind::parse(q.view.as_deref().unwrap_or("landscape")) {
                Ok(k) => k,
                Err(e) => return bad(StatusCode::BAD_REQUEST, json!({"error": e})),
            };
            match view::compute(&s.model, &kind, Lens::All, None) {
                Ok(v) => export::mermaid(&v),
                Err(e) => return bad(StatusCode::NOT_FOUND, json!({"error": e.to_string()})),
            }
        }
        f => return bad(StatusCode::BAD_REQUEST, json!({"error": format!("unknown format `{f}`")})),
    };
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], text).into_response()
}

#[derive(Deserialize)]
struct InterpretBody {
    text: String,
    #[serde(default)]
    view: Option<String>,
}

/// Dry-run the rule interpreter (used by `speculos say` and the UI's command box).
async fn post_interpret(State(s): State<Shared>, Json(b): Json<InterpretBody>) -> Json<Value> {
    let s = s.lock().await;
    let view = b.view.or(s.shared_view.clone());
    let ctx = speculos_core::interpret::Context {
        view: view.as_deref().and_then(|v| ViewKind::parse(v).ok()),
    };
    Json(json!(speculos_core::interpret::interpret(&s.model, &b.text, &ctx)))
}

#[derive(Deserialize)]
struct TranscriptQuery {
    #[serde(default)]
    since: Option<u64>,
    #[serde(default)]
    limit: Option<usize>,
}

async fn get_transcript(State(s): State<Shared>, Query(q): Query<TranscriptQuery>) -> Json<Value> {
    let s = s.lock().await;
    let since = q.since.unwrap_or(0);
    let all: Vec<&Segment> = s.transcript.iter().filter(|x| x.id > since).collect();
    let limit = q.limit.unwrap_or(200);
    let start = all.len().saturating_sub(limit);
    Json(json!(&all[start..]))
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TranscriptBody {
    Many { segments: Vec<Segment> },
    One(Segment),
}

async fn post_transcript(State(s): State<Shared>, Json(b): Json<TranscriptBody>) -> Json<Value> {
    let segs = match b {
        TranscriptBody::Many { segments } => segments,
        TranscriptBody::One(s) => vec![s],
    };
    let mut s = s.lock().await;
    let n = segs.len();
    for seg in segs {
        s.add_segment(seg);
    }
    Json(json!({"accepted": n}))
}

async fn get_suggestions(State(s): State<Shared>) -> Json<Value> {
    Json(json!(s.lock().await.suggestions))
}

async fn decide(State(s): State<Shared>, AxPath((id, decision)): AxPath<(u64, String)>) -> Response {
    let accept = match decision.as_str() {
        "accept" => true,
        "reject" => false,
        _ => return bad(StatusCode::NOT_FOUND, json!({"error": "use accept or reject"})),
    };
    match s.lock().await.decide(id, accept) {
        Ok(()) => Json(json!({"ok": true})).into_response(),
        Err(e) => bad(StatusCode::UNPROCESSABLE_ENTITY, json!({"error": e})),
    }
}

async fn get_settings(State(s): State<Shared>) -> Json<Value> {
    Json(json!(s.lock().await.settings))
}

async fn put_settings(State(s): State<Shared>, Json(settings): Json<Settings>) -> Json<Value> {
    let mut s = s.lock().await;
    s.set_settings(settings);
    Json(json!(s.settings))
}

async fn ws(State(s): State<Shared>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |socket| client(socket, s))
}

async fn client(socket: WebSocket, shared: Shared) {
    let (mut sink, mut stream) = socket.split();
    let (hello, mut rx) = {
        let s = shared.lock().await;
        (s.hello().to_string(), s.tx.subscribe())
    };
    if sink.send(Message::Text(hello.into())).await.is_err() {
        return;
    }
    let forward = tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(msg) => {
                    if sink.send(Message::Text(msg.into())).await.is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });
    while let Some(Ok(msg)) = stream.next().await {
        if let Message::Text(t) = msg {
            if let Ok(v) = serde_json::from_str::<Value>(&t) {
                // Clients report the view they look at; it is the context for voice commands.
                if v["type"] == "view" {
                    if let Some(view) = v["view"].as_str() {
                        shared.lock().await.shared_view = Some(view.to_string());
                    }
                }
            }
        }
    }
    forward.abort();
}
