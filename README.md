# speculos

**A shared understanding of software architecture, built by talking, by agents and by hand.**

speculos keeps a typed, C4-based architecture model in a plain `speculos.yaml`
next to your code, and turns it into live, consistently laid-out diagrams.
Everyone in a design session sees the same picture while it changes:

- **people talk**: a local speech pipeline transcribes several voices at once,
  tells speakers apart, and turns what they say into suggested changes;
- **agents edit**: a Claude Code skill and a CLI let a coding agent document
  a codebase or turn a meeting transcript into model changes;
- **anyone clicks**: inspect, edit, zoom, replay flows in the browser.

![Speculos documenting itself: the containers of Speculos](docs/hero.png)

*The screenshots are speculos documenting itself: [`speculos.yaml`](speculos.yaml)
in this repository is the architecture of speculos, built with its own CLI.*

## More structure than C4

C4 gives four useful levels of abstraction, but on its own it is a notation:
boxes and arrows you draw by hand, and that drift apart from each other.
speculos keeps the C4 levels and adds a **metamodel** so that diagrams can be
derived, checked and styled instead of drawn:

| | What it adds | Why it matters |
|---|---|---|
| **Typed elements** | Every container or component has an *archetype*: `service`, `webapp`, `database`, `queue`, `topic`, `function`, `gateway`, `repository`, `worker`, … | Shapes and icons carry meaning: a cylinder is always storage, a pipe always a queue. The vocabulary is small and shared, and the linter keeps it that way. |
| **Typed relationships** | `interaction: sync \| async \| data`, plus label and technology | Request/response, messaging and data flow look different (solid, animated dashes, dots). |
| **Lifecycle** | `status: existing \| proposed \| deprecated \| removed` | One model holds both the as-is and the to-be. The **As-is / To-be** lens shows either. |
| **Ownership** | `team` | **Colour by team** shows Conway's law at a glance. |
| **Views as queries** | `landscape`, `context:<system>`, `containers:<system>`, `components:<container>` | Views are computed, never drawn, so they can't contradict each other. |
| **Relationship roll-up** | Model a relationship once, between the most detailed elements you know | It shows up between their containers and systems in every higher view, merged and counted. |
| **Flows** | Ordered steps over relationships | Walk through a use case step by step, on any view (dynamic views). |
| **Lint** | Orphans, missing labels or technology, unknown types, status mismatches, flow steps that don't follow a relationship | The model stays a trustworthy shared reference. |
| **Deterministic layout** | ELK layered layout with orthogonal routing and nested boundaries | The same model always gives the same picture, so people can build a mental map. |

### And more pleasing to look at

- one design language: dark canvas, a colour per level, subtle gradients,
  archetype shapes (person, cylinder, pipe, browser window, document,
  component tabs) and a consistent icon set;
- nested boundaries for system and container, orthogonal edges with rounded
  corners, label pills with technology underneath;
- async edges animate in the direction of the message;
- semantic zoom: double-click a system to open its containers, a container to
  open its components, with animated transitions; the layout eases into
  place when the model changes live;
- flow playback with numbered steps; hovering highlights a node's neighbours;
- exports to SVG, Mermaid C4 and Structurizr DSL.

| Flow playback | Live voice suggestions |
|---|---|
| ![Flow playback](docs/flow.png) | ![Voice panel](docs/voice.png) |

## Architecture

The deterministic parts are Rust; the machine-learning parts are local Python
models; the browser draws.

```
speculos-core (Rust)   metamodel · ops · name resolution · views + roll-up · lint · exports · rule interpreter
speculos (Rust)        CLI + server (axum): live session, undo/redo, file watcher, WebSocket hub, LLM interpreter
web/ (React + ELK)     layout and rendering, inspector, microphone capture, captions, suggestion review
voice/ (Python)        sherpa-onnx: VAD → speech recognition → speaker embeddings, one stream per audio source
```

Open `containers:speculos` in the app for the real picture, or run
`speculos show` for the outline.

The core is pure and deterministic: the same operations on the same model
always give the same model, the same views and the same lint result. The
same utterance always gives the same rule-based interpretation. Anything
non-deterministic (speech recognition, an LLM) produces **suggestions** that
are validated by the core and reviewed by people unless auto-apply is on.

## Quick start

Requirements: Rust (stable), Node 20+, and for voice Python 3.10+ (or `uv`).

```bash
# build
cargo build --release
(cd web && npm install && npm run build)

# open speculos on its own architecture
./target/release/speculos serve          # http://127.0.0.1:4321

# or start your own model
cd ~/my-project
speculos init --example                  # or: speculos init --name "My System"
speculos serve
```

### Voice

```bash
cd voice
uv venv && uv pip install -e .           # or: pip install -e .
speculos-voice download                  # ~300 MB: Silero VAD, Moonshine ASR, WeSpeaker
speculos-voice serve                     # ws://127.0.0.1:4322
```

Then open the **Voice** tab and press **Join**. Every participant can join
from their own laptop:

- **My microphone**: this audio stream is you. Your voice is also *enrolled*,
  so a shared room microphone recognises you by name later.
- **Room microphone**: one microphone, several people. Each utterance is
  attributed by voice (online clustering of speaker embeddings, with
  automatic `Speaker 1`, `Speaker 2`, … for voices nobody has enrolled).

Each audio source gets its own voice-activity detector, and utterances are
recognised in parallel on a thread pool, so people talking **at the same
time** on separate microphones are transcribed independently. Everything runs
on your machine; no audio leaves it.

Other ways to feed audio:

```bash
speculos-voice listen --device 2 --speaker Ana --device 5 --speaker Ben   # several local mics
speculos-voice listen                                                    # default mic as a room mic
speculos-voice transcribe Ana=ana.wav Ben=ben.wav --realtime             # recordings, concurrently
speculos-voice models                                                    # Moonshine, Whisper, Parakeet
```

#### What happens to speech

The server interprets every new utterance, using the mode chosen in the
Voice tab:

| mode | what it does |
|---|---|
| `rules` (default) | Deterministic grammar in `speculos-core`. Understands commands and common phrasing: “add a postgres database called orders db in the shop”, “the web app calls the order service over https”, “the order service publishes events to the order events queue”, “mark the legacy importer as deprecated”, “the billing service is owned by the payments team”, “zoom into the shop”, “go back”, “undo that”. Names are matched fuzzily, filler words are ignored, and common recognition errors (“cue” → queue) are corrected. |
| `llm` | A local model through [Ollama](https://ollama.com) reads the conversation and proposes operations for free-form discussion. Set `SPECULOS_OLLAMA_URL` / `SPECULOS_OLLAMA_MODEL` (default `qwen2.5:7b`). |
| `hybrid` | Rules first; whatever they didn't understand goes to the LLM. |
| `off` | Transcript only: an agent reads it with `speculos transcript`. |

Interpretations become **suggestions** in the Voice tab (*Apply* / *Dismiss*),
or are applied immediately with **Auto-apply**. Later utterances may refer to
elements that are still waiting in pending suggestions. Navigation commands
(“zoom into …”) move every connected screen.

### Agents

```bash
speculos skill install            # writes .claude/skills/speculos/SKILL.md into your project
```

Then ask Claude Code to *“document the architecture of this repository with
speculos”* or *“update the model with what we decided in the meeting”*. The
skill teaches the metamodel and the CLI workflow. Agents read with
`speculos show` and write atomic batches with `speculos apply`. If a server is
running, changes appear live in every browser; otherwise the file is edited
directly (the server also picks up direct edits to `speculos.yaml`).

## CLI

```text
speculos init [--example]                    create speculos.yaml
speculos serve [--port 4321] [--interpreter rules|llm|hybrid|off] [--auto-apply]
speculos show                                outline of the model (ids included)
speculos views | view <view> [--lens] [--flow]
speculos lint [--strict]
speculos add <kind> <name> [--in P] [--type T] [--tech T] [-d D] [--team T] [--status S] [--external]
speculos relate <from> <to> [label] [--tech T] [-i sync|async|data]
speculos update <target> [--name] [--type] [--tech] [-d] [--team] [--status]
speculos remove <target> | unrelate <from> <to> | move <target> --in <parent>
speculos flow <name> --step "a>b:label" ...
speculos apply '<json ops>' | -              atomic batch (see skills/speculos/SKILL.md)
speculos say "<sentence>" [--apply]          try the voice interpreter
speculos transcript | suggestions | accept <id> | reject <id> | undo | redo
speculos export yaml|json|outline|mermaid|structurizr [--view V] [-o file]
speculos skill install|print
```

References accept ids or names (`"order service"`, `order-service`).

## The model file

```yaml
name: Shop
elements:
- id: shop
  kind: system
  name: Shop
  children:
  - id: order-service
    kind: container
    name: Order Service
    type: service
    technology: Go
    team: Checkout
    description: Takes and tracks orders
  - id: orders-db
    kind: container
    name: Orders DB
    type: database
    technology: PostgreSQL
relationships:
- from: order-service
  to: orders-db
  label: Stores orders
  technology: SQL
flows: []
```

The file is nested for readability, written in a stable order, and is meant to
be reviewed in pull requests.

## Development

```bash
cargo test                      # core, CLI and server
(cd voice && uv pip install -e '.[test]' && pytest)
(cd web && npm run dev)         # Vite on :5173, proxies /api to :4321
```

Speculos is developed with speculos: when you change the architecture, update
[`speculos.yaml`](speculos.yaml) (`speculos lint` must stay clean; CI checks it).

## Status and roadmap

This is a first version. Known limitations and next steps:

- Overlapping speech on a **single** room microphone isn't separated: each
  utterance gets one speaker. Use one microphone per person for simultaneous
  speech. Speech separation models are a natural next step.
- Captions appear when an utterance ends (VAD plus offline recognition), not
  word by word. A streaming recogniser could add partial captions.
- The speaker threshold (`--threshold`, default 0.6) is calibrated on the
  WeSpeaker model and may need tuning for your microphones.
- Next: decision records (ADRs) linked to elements, deployment views, an MCP
  server next to the skill, model diffs between git revisions, and
  server-side SVG export.
