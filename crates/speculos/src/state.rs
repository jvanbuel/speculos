//! Live session state shared by every client of a running server: the model
//! with undo/redo, the transcript, and voice suggestions.

use crate::workspace;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use speculos_core::interpret::{self, Command, Context};
use speculos_core::{lint, ops, Model, Op, ViewKind};
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;

const UNDO_DEPTH: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Segment {
    #[serde(default)]
    pub id: u64,
    /// The audio source (a browser tab, a microphone).
    #[serde(default)]
    pub source: String,
    /// Who spoke: an enrolled name or an automatic label like "Speaker 2".
    #[serde(default = "unknown")]
    pub speaker: String,
    pub text: String,
    #[serde(default)]
    pub start: Option<f64>,
    #[serde(default)]
    pub end: Option<f64>,
    #[serde(default)]
    pub at: u64,
}

fn unknown() -> String {
    "Unknown".into()
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SuggestionStatus {
    Pending,
    Applied,
    Rejected,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggestion {
    pub id: u64,
    /// `rules` or `llm`.
    pub source: String,
    pub speaker: String,
    pub text: String,
    pub summary: Vec<String>,
    pub ops: Vec<Op>,
    pub status: SuggestionStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub at: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum InterpreterMode {
    /// Transcribe only; an agent reads the transcript.
    Off,
    /// Deterministic rule-based interpreter.
    Rules,
    /// Local LLM (Ollama) reads the conversation.
    Llm,
    /// Rules first, LLM for whatever rules did not understand.
    Hybrid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub interpreter: InterpreterMode,
    /// Apply voice suggestions immediately instead of queueing them.
    pub auto_apply: bool,
    pub ollama_url: String,
    pub ollama_model: String,
    /// WebSocket URL of the voice service, used by browsers to stream audio.
    pub voice_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            interpreter: InterpreterMode::Rules,
            auto_apply: false,
            ollama_url: std::env::var("SPECULOS_OLLAMA_URL").unwrap_or_else(|_| "http://127.0.0.1:11434".into()),
            ollama_model: std::env::var("SPECULOS_OLLAMA_MODEL").unwrap_or_else(|_| "qwen2.5:7b".into()),
            voice_url: std::env::var("SPECULOS_VOICE_URL").unwrap_or_else(|_| "ws://127.0.0.1:4322".into()),
        }
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct Session {
    pub file: PathBuf,
    pub model: Model,
    pub version: u64,
    undo: Vec<Model>,
    redo: Vec<Model>,
    /// Last text we wrote, so the file watcher can ignore our own writes.
    pub last_written: String,
    pub transcript: Vec<Segment>,
    pub suggestions: Vec<Suggestion>,
    pub settings: Settings,
    /// The view most recently opened by any client: context for voice.
    pub shared_view: Option<String>,
    /// Segments not yet seen by the LLM interpreter.
    pub llm_pending: Vec<Segment>,
    next_id: u64,
    pub tx: broadcast::Sender<String>,
    /// In remote mode: receives the change summaries of every save, to commit.
    pub saved: Option<tokio::sync::mpsc::UnboundedSender<Vec<String>>>,
    /// Remote repository URL in remote mode.
    pub remote: Option<String>,
    /// AG-UI endpoint of the chat agent, if one runs.
    pub agent: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct OpsResult {
    pub version: u64,
    pub changes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct OpsError {
    pub error: String,
    pub index: Option<usize>,
}

impl Session {
    pub fn new(file: PathBuf, model: Model, last_written: String) -> Self {
        let (tx, _) = broadcast::channel(256);
        let transcript = load_transcript(&file);
        let next_id = transcript.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        Session {
            file,
            model,
            version: 1,
            undo: vec![],
            redo: vec![],
            last_written,
            transcript,
            suggestions: vec![],
            settings: Settings::default(),
            shared_view: None,
            llm_pending: vec![],
            next_id,
            tx,
            saved: None,
            remote: None,
            agent: None,
        }
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn send(&self, v: Value) {
        let _ = self.tx.send(v.to_string());
    }

    pub fn model_message(&self, source: &str, changes: &[String]) -> Value {
        json!({
            "type": "model",
            "version": self.version,
            "model": self.model,
            "lint": lint::lint(&self.model),
            "source": source,
            "changes": changes,
            "canUndo": !self.undo.is_empty(),
            "canRedo": !self.redo.is_empty(),
        })
    }

    pub fn hello(&self) -> Value {
        let start = self.transcript.len().saturating_sub(300);
        json!({
            "type": "hello",
            "file": self.file.display().to_string(),
            "state": self.model_message("hello", &[]),
            "settings": self.settings,
            "suggestions": self.suggestions,
            "transcript": &self.transcript[start..],
            "sharedView": self.shared_view,
        })
    }

    fn commit(&mut self, next: Model, source: &str, changes: Vec<String>) -> anyhow::Result<()> {
        let prev = std::mem::replace(&mut self.model, next);
        self.undo.push(prev);
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
        if let Err(e) = self.persist_and_broadcast(source, &changes) {
            // Not written: keep memory and disk the same.
            if let Some(prev) = self.undo.pop() {
                self.model = prev;
            }
            return Err(e);
        }
        Ok(())
    }

    fn persist_and_broadcast(&mut self, source: &str, changes: &[String]) -> anyhow::Result<()> {
        self.last_written = workspace::save(&self.file, &self.model)?;
        self.version += 1;
        if let Some(tx) = &self.saved {
            let _ = tx.send(changes.to_vec());
        }
        self.send(self.model_message(source, changes));
        Ok(())
    }

    pub fn apply(&mut self, ops_: &[Op], source: &str) -> Result<OpsResult, OpsError> {
        let (next, changes) = ops::apply_all(&self.model, ops_).map_err(|(i, e)| OpsError {
            error: e.to_string(),
            index: Some(i),
        })?;
        let described: Vec<String> = changes.iter().map(|c| c.describe(&next)).collect();
        self.commit(next, source, described.clone()).map_err(|e| OpsError {
            error: e.to_string(),
            index: None,
        })?;
        Ok(OpsResult {
            version: self.version,
            changes: described,
        })
    }

    pub fn undo(&mut self) -> anyhow::Result<bool> {
        let Some(prev) = self.undo.pop() else { return Ok(false) };
        let cur = std::mem::replace(&mut self.model, prev);
        self.redo.push(cur);
        self.persist_and_broadcast("undo", &["undo".into()])?;
        Ok(true)
    }

    pub fn redo(&mut self) -> anyhow::Result<bool> {
        let Some(next) = self.redo.pop() else { return Ok(false) };
        let cur = std::mem::replace(&mut self.model, next);
        self.undo.push(cur);
        self.persist_and_broadcast("redo", &["redo".into()])?;
        Ok(true)
    }

    /// The file changed on disk (an agent or a human edited it).
    pub fn external_change(&mut self, snap: Option<crate::workspace::Snapshot>) {
        let Some((text, parsed)) = snap else { return };
        if text == self.last_written {
            return;
        }
        match parsed {
            Ok(m) if m == self.model => self.last_written = text,
            Ok(m) => {
                let prev = std::mem::replace(&mut self.model, m);
                self.undo.push(prev);
                self.redo.clear();
                self.version += 1;
                self.last_written = text;
                self.send(self.model_message("file", &["model file changed on disk".into()]));
            }
            Err(e) => self.send(json!({"type": "error", "message": format!("{}: {e}", self.file.display())})),
        }
    }

    pub fn set_settings(&mut self, s: Settings) {
        self.settings = s;
        self.send(json!({"type": "settings", "settings": self.settings}));
    }

    fn broadcast_suggestions(&self) {
        let start = self.suggestions.len().saturating_sub(100);
        self.send(json!({"type": "suggestions", "suggestions": &self.suggestions[start..]}));
    }

    pub fn suggest(&mut self, source: &str, seg: &Segment, ops_: Vec<Op>) {
        let id = self.id();
        let summary = ops_.iter().map(ops::summarize).collect();
        let mut s = Suggestion {
            id,
            source: source.into(),
            speaker: seg.speaker.clone(),
            text: seg.text.clone(),
            summary,
            ops: ops_,
            status: SuggestionStatus::Pending,
            error: None,
            at: now_ms(),
        };
        if self.settings.auto_apply {
            match self.apply(&s.ops, &format!("voice:{}", seg.speaker)) {
                Ok(_) => s.status = SuggestionStatus::Applied,
                Err(e) => {
                    s.status = SuggestionStatus::Failed;
                    s.error = Some(e.error);
                }
            }
        }
        self.suggestions.push(s);
        if self.suggestions.len() > 500 {
            self.suggestions.drain(..100);
        }
        self.broadcast_suggestions();
    }

    pub fn decide(&mut self, id: u64, accept: bool) -> Result<(), String> {
        let idx = self.suggestions.iter().position(|s| s.id == id).ok_or("unknown suggestion")?;
        if self.suggestions[idx].status != SuggestionStatus::Pending && self.suggestions[idx].status != SuggestionStatus::Failed {
            return Err("suggestion already decided".into());
        }
        if accept {
            let ops_ = self.suggestions[idx].ops.clone();
            let who = format!("voice:{}", self.suggestions[idx].speaker);
            match self.apply(&ops_, &who) {
                Ok(_) => {
                    self.suggestions[idx].status = SuggestionStatus::Applied;
                    self.suggestions[idx].error = None;
                }
                Err(e) => {
                    self.suggestions[idx].status = SuggestionStatus::Failed;
                    self.suggestions[idx].error = Some(e.error.clone());
                    self.broadcast_suggestions();
                    return Err(e.error);
                }
            }
        } else {
            self.suggestions[idx].status = SuggestionStatus::Rejected;
        }
        self.broadcast_suggestions();
        Ok(())
    }

    /// The model with every pending suggestion applied (best effort).
    pub fn preview(&self) -> Model {
        let mut m = self.model.clone();
        for s in self.suggestions.iter().filter(|s| s.status == SuggestionStatus::Pending) {
            if let Ok((next, _)) = ops::apply_all(&m, &s.ops) {
                m = next;
            }
        }
        m
    }

    /// A new transcript segment arrived. Returns true when the LLM
    /// interpreter should look at the conversation.
    pub fn add_segment(&mut self, mut seg: Segment) -> bool {
        seg.id = self.id();
        if seg.at == 0 {
            seg.at = now_ms();
        }
        seg.text = seg.text.trim().to_string();
        if seg.text.is_empty() {
            return false;
        }
        append_transcript(&self.file, &seg);
        self.transcript.push(seg.clone());
        if self.transcript.len() > 5000 {
            self.transcript.drain(..1000);
        }
        self.send(json!({"type": "segment", "segment": seg}));

        let mode = self.settings.interpreter;
        let mut understood = false;
        if matches!(mode, InterpreterMode::Rules | InterpreterMode::Hybrid) {
            let ctx = Context {
                view: self.shared_view.as_deref().and_then(|v| ViewKind::parse(v).ok()),
            };
            let mut batch = vec![];
            // Interpret against the model as it would be with pending
            // suggestions accepted, so people can build on what was just said.
            let preview = self.preview();
            for i in interpret::interpret(&preview, &seg.text, &ctx) {
                understood = true;
                match i.command {
                    Command::Navigate { view } => self.send(json!({"type": "navigate", "view": view, "speaker": seg.speaker})),
                    Command::Undo => {
                        let _ = self.undo();
                    }
                    Command::Ops { ops } => batch.extend(ops),
                }
            }
            if !batch.is_empty() {
                self.suggest("rules", &seg, batch);
            }
        }
        let wants_llm = mode == InterpreterMode::Llm || (mode == InterpreterMode::Hybrid && !understood);
        if wants_llm {
            self.llm_pending.push(seg);
        }
        wants_llm
    }
}

fn transcript_path(file: &std::path::Path) -> PathBuf {
    workspace::data_dir(file).join("transcript.jsonl")
}

fn append_transcript(file: &std::path::Path, seg: &Segment) {
    let p = transcript_path(file);
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "{}", serde_json::to_string(seg).unwrap_or_default());
    }
}

pub fn load_transcript(file: &std::path::Path) -> Vec<Segment> {
    std::fs::read_to_string(transcript_path(file))
        .map(|s| s.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> (tempdir::Dir, Session) {
        let d = tempdir::Dir::new();
        let file = d.0.join("speculos.yaml");
        let m = Model::new("t");
        let text = workspace::save(&file, &m).unwrap();
        (d, Session::new(file, m, text))
    }

    mod tempdir {
        pub struct Dir(pub std::path::PathBuf);
        impl Dir {
            pub fn new() -> Self {
                let p = std::env::temp_dir().join(format!("speculos-test-{}-{}-{}", std::process::id(), super::now_ms(), rand()));
                std::fs::create_dir_all(&p).unwrap();
                Dir(p)
            }
        }
        fn rand() -> u64 {
            use std::sync::atomic::{AtomicU64, Ordering};
            static N: AtomicU64 = AtomicU64::new(0);
            N.fetch_add(1, Ordering::SeqCst)
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    fn seg(speaker: &str, text: &str) -> Segment {
        Segment {
            id: 0,
            source: "test".into(),
            speaker: speaker.into(),
            text: text.into(),
            start: None,
            end: None,
            at: 0,
        }
    }

    #[test]
    fn voice_to_suggestion_to_model() {
        let (_d, mut s) = session();
        s.add_segment(seg("Ana", "add a system called shop"));
        assert_eq!(s.suggestions.len(), 1);
        assert!(s.model.elements.is_empty());
        let id = s.suggestions[0].id;
        s.decide(id, true).unwrap();
        assert_eq!(s.model.elements.len(), 1);
        // Auto-apply, and the second speaker refers to what the first created.
        s.settings.auto_apply = true;
        s.add_segment(seg("Ben", "add a web app called storefront in the shop"));
        assert_eq!(s.model.elements.len(), 2);
        assert!(s.undo().unwrap());
        assert_eq!(s.model.elements.len(), 1);
        assert!(s.redo().unwrap());
        assert_eq!(s.model.elements.len(), 2);
        // Persisted.
        assert_eq!(workspace::load(&s.file).unwrap(), s.model);
        // Building on a suggestion that is still pending.
        s.settings.auto_apply = false;
        s.add_segment(seg("Ana", "add a queue called events in the shop"));
        s.add_segment(seg("Ben", "the storefront publishes events to the events queue"));
        let pending: Vec<_> = s.suggestions.iter().filter(|x| x.status == SuggestionStatus::Pending).collect();
        assert_eq!(
            pending.len(),
            2,
            "{:?}",
            pending.iter().map(|p| (&p.text, &p.summary)).collect::<Vec<_>>()
        );
        assert_eq!(load_transcript(&s.file).len(), 4);
    }

    #[test]
    fn external_edits_are_picked_up() {
        let (_d, mut s) = session();
        let mut rx = s.tx.subscribe();
        let snap = |t: &str| Some((t.to_string(), speculos_core::format::parse_any(t).map_err(|e| e.to_string())));
        s.external_change(snap("name: edited\nelements: []\nrelationships: []\n"));
        assert_eq!(s.model.name, "edited");
        assert!(rx.try_recv().unwrap().contains("\"source\":\"file\""));
        s.external_change(snap("name: [broken"));
        assert_eq!(s.model.name, "edited");
    }
}
