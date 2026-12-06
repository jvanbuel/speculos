//! Optional LLM interpreter backed by a local Ollama server.
//!
//! The rule-based interpreter handles explicit commands deterministically. For
//! free-form discussion ("we'll probably put a queue between checkout and
//! fulfilment so a slow warehouse doesn't block customers") a local model
//! reads the recent transcript and proposes operations. Its output is never
//! applied blindly: every operation is validated by `speculos-core` and lands
//! in the suggestion queue unless auto-apply is on.

use crate::state::Segment;
use anyhow::{anyhow, Result};
use serde_json::json;
use speculos_core::{export, ops, Model, Op};

const SYSTEM: &str = r#"You maintain a C4 software architecture model and its domain model (DDD) while people talk about it.
Read the latest conversation and propose operations that capture architecture facts that were stated or agreed.
Only propose changes clearly supported by what was said; ignore chatter, questions and speculation that was rejected.
Do not repeat what the model already contains. Prefer few, precise operations. Reference elements by their #id.

Metamodel:
- kinds: person, system (top level), container (inside a system), component (inside a container)
- container types: service, webapp, mobile, desktop, cli, database, cache, queue, topic, storage, function, gateway, batch, file, library
- component types: component, module, controller, repository, worker, ui, adapter, store
- status: existing, proposed, deprecated, removed ("we plan to", "we will" => proposed)
- relationship interaction: sync (request/response), async (events, queues), data (replication, batch)
- bounded contexts (type core | supporting | generic), related on a context map with patterns:
  partnership, shared-kernel, customer-supplier, conformist, anticorruption-layer, open-host-service, published-language, separate-ways
- the ubiquitous language: terms in a context, kind concept | entity | value-object | aggregate | domain-event | command | policy | service | read-model | role,
  with a definition, aliases, words to avoid, the aggregate they belong to, generalisation (isA), associations, and translations (mapsTo) to terms of other contexts.
  When people agree what a word means, or that a word should not be used, record it.

Respond with JSON: {"ops": [...]} where each op is one of
{"op":"add","kind":"container","name":"Order Service","in":"<parent id>","type":"service","technology":"Go","description":"...","status":"proposed"}
{"op":"relate","from":"<id>","to":"<id>","label":"Places orders","technology":"HTTPS","interaction":"sync"}
{"op":"update","target":"<id>","set":{"technology":"...","description":"...","status":"deprecated","team":"..."}}
{"op":"remove","target":"<id>"}
{"op":"unrelate","from":"<id>","to":"<id>"}
{"op":"context","name":"Billing","type":"core","description":"..."}
{"op":"mapContexts","upstream":"<context id>","downstream":"<context id>","patterns":["open-host-service","conformist"]}
{"op":"define","name":"Invoice","context":"<context id>","kind":"aggregate","definition":"...","aliases":["Bill"],"avoid":["receipt"],"aggregate":"<term id>","isA":"<term id>","mapsTo":["<term id>"]}
{"op":"relateTerms","from":"<term id>","verb":"contains","to":"<term id>","cardinality":"1..*"}
{"op":"update","target":"<element id>","set":{"context":"<context id>"}}
Use {"ops": []} when nothing should change."#;

pub async fn interpret(url: &str, model_name: &str, model: &Model, segments: &[Segment]) -> Result<Vec<Op>> {
    let conversation: String = segments.iter().map(|s| format!("{}: {}\n", s.speaker, s.text)).collect();
    let user = format!("Current model:\n{}\nConversation:\n{}", export::outline(model), conversation);
    let body = json!({
        "model": model_name,
        "stream": false,
        "format": "json",
        "options": {"temperature": 0},
        "messages": [{"role": "system", "content": SYSTEM}, {"role": "user", "content": user}],
    });
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(120)).build()?;
    let resp: serde_json::Value = client
        .post(format!("{}/api/chat", url.trim_end_matches('/')))
        .json(&body)
        .send()
        .await
        .map_err(|e| anyhow!("cannot reach Ollama at {url}: {e}"))?
        .error_for_status()?
        .json()
        .await?;
    let content = resp["message"]["content"]
        .as_str()
        .ok_or_else(|| anyhow!("unexpected Ollama response"))?;
    Ok(validate(model, content))
}

/// Parse the model's answer and keep only operations that apply cleanly, in order.
pub fn validate(model: &Model, content: &str) -> Vec<Op> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(content) else {
        return vec![];
    };
    let items = match v.get("ops") {
        Some(serde_json::Value::Array(a)) => a.clone(),
        _ => return vec![],
    };
    let mut scratch = model.clone();
    let mut kept = vec![];
    for item in items {
        if let Ok(op) = serde_json::from_value::<Op>(item) {
            if ops::apply_op(&mut scratch, &op).is_ok() {
                kept.push(op);
            }
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_valid_ops() {
        let m = Model::new("t");
        let out = validate(
            &m,
            r#"{"ops":[{"op":"add","kind":"system","name":"Shop"},{"op":"add","kind":"container","name":"X"},{"op":"bogus"},
                       {"op":"add","kind":"container","name":"Web","in":"shop"}]}"#,
        );
        assert_eq!(out.len(), 2);
        assert!(validate(&m, "not json").is_empty());
    }
}
