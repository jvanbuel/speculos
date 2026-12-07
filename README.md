# speculos

**A shared understanding of software architecture, built by talking, by agents and by hand.**

speculos keeps a typed, C4-based architecture model **and its domain model**
(bounded contexts, context map, ubiquitous language) in a plain
`speculos.yaml` next to your code, and turns it into live, consistently
laid-out diagrams.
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
| **Logos** | Picked from `technology` (`Python`, `PostgreSQL`, `Databricks`, from the [Simple Icons](https://simpleicons.org) set). Set `icon` to another technology name or an image URL | You see the stack without reading every label. |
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
- search with ⌘K or `/`: jump to any element, view, bounded context, term or
  flow;
- exports to SVG, Mermaid and Structurizr DSL.

| Flow playback | Live voice suggestions |
|---|---|
| ![Flow playback](docs/flow.png) | ![Voice panel](docs/voice.png) |

## The domain model: DDD and a ubiquitous language

Architecture diagrams say *where* code runs; they rarely say *what the words
mean*. speculos puts domain-driven design next to C4 in the same model:

- **Bounded contexts**, each a `core`, `supporting` or `generic` subdomain.
  Containers and components belong to a context (children inherit it).
- **The context map**: upstream/downstream relations between contexts, with
  their patterns (open host service, published language, customer/supplier,
  conformist, anticorruption layer, partnership, shared kernel, separate
  ways).
- **The ubiquitous language** of each context: terms with a kind
  (aggregate, entity, value object, domain event, command, policy, read
  model, service, role, concept), a definition, aliases, **words to avoid**,
  the aggregate they belong to, generalisations (`isA`), associations with
  a verb and cardinality, the matching term in another context (`mapsTo`)
  and the elements that implement them (`implementedBy`).

The theme follows the domain model. Terms are drawn as **EventStorming
sticky notes** (orange domain events, blue commands, yellow aggregates,
lilac policies, green read models, …). Contexts are coloured by subdomain:
core warm and vivid with a double ring, supporting cool, generic muted and
dashed. When contexts exist, the C4 views are **coloured by context** by
default, and *group by context* draws context boundaries around the
containers.

| Context map | Ubiquitous language of a context |
|---|---|
| ![Context map of speculos](docs/contextmap.png) | ![The language of the modelling context](docs/language.png) |

- the `contextmap` view shows contexts with `U`/`D` badges and pattern
  abbreviations (OHS, PL, CF, ACL, …) at each end of a relation;
- `domain:<context>` shows a context's language: aggregates as boundaries
  around their members, associations, generalisations (hollow arrows),
  translations to other contexts (dotted), and terms from other contexts
  dashed;
- the **Language** tab is a searchable glossary with an editor; words of the
  language are highlighted in descriptions and in the live transcript, and
  avoided words are struck through.

Lint keeps the language honest: undefined terms, avoided words used in names
or descriptions, the same word in two contexts without a translation,
aggregates that cross contexts, unmapped contexts.

The voice grammar understands the language as people speak it:

> “add a core bounded context called sales” · “billing is a generic
> subdomain” · “billing conforms to sales” · “billing uses an
> anti-corruption layer for the payments context” · “the order service
> belongs to the sales context” · “define order as a customer's request to
> buy products” · “an order is an aggregate” · “an order line is part of the
> order aggregate” · “an order has one or more order lines” · “a rush order
> is a kind of order” · “an order is also called a purchase” · “don't say
> basket, say order” · “add a domain event called order placed” · “order in
> sales is called sales order in billing” · “show me the context map” ·
> “show the language of billing”

### Capturing the ubiquitous language in OWL

`speculos export owl` writes the domain model as an OWL 2 ontology in Turtle,
combined with SKOS for the linguistic side. `speculos import owl` reads one
back, so a language can be kept in Protégé, a triple store or a corporate
vocabulary and still be drawn and discussed in speculos.

| speculos | OWL / SKOS |
|---|---|
| bounded context | one `owl:Ontology` (also a `spec:BoundedContext`) with its own namespace, `urn:speculos:<model>:<context>#` by default |
| term | `owl:Class`, `rdfs:subClassOf` the DDD class of its kind (`spec:Aggregate`, `spec:DomainEvent`, `spec:ValueObject`, …) |
| name, aliases, definition | `skos:prefLabel` + `rdfs:label`, `skos:altLabel`, `skos:definition` |
| words to avoid | `spec:avoidLabel`, a subproperty of `skos:hiddenLabel` (so search still finds them) |
| `isA` | `rdfs:subClassOf` |
| association | `owl:ObjectProperty` with domain and range; cardinality as a qualified cardinality restriction |
| aggregate membership | `spec:partOfAggregate` |
| translation between contexts | `skos:closeMatch` (same idea, different model: not `owl:equivalentClass`) |
| context map | reified `spec:ContextRelationship` with upstream, downstream and patterns |
| implemented by | `spec:implementedBy` pointing at the C4 element (an individual typed `spec:Container`, …) |

The small vocabulary for DDD and C4 (`urn:speculos:vocabulary#`, in
[`crates/speculos-core/ontology/speculos.ttl`](crates/speculos-core/ontology/speculos.ttl))
is included in every export, so the file stands on its own and a reasoner can
use it: a `spec:Aggregate` is a `spec:Entity`, which is a `spec:DomainConcept`.
Import accepts speculos exports as well as foreign ontologies: `owl:Class`,
`rdfs:Class` and `skos:Concept` become terms, `skos:broader` becomes `isA`,
`skos:exactMatch`/`closeMatch` become translations. Imported content becomes
ordinary operations, so it can be reviewed, undone and linted like any other
change.

```bash
speculos export owl -o domain.ttl
speculos import owl vocabulary.ttl --context billing --dry-run
```

## Architecture

The deterministic parts are Rust; the machine-learning parts are local Python
models; the browser draws.

```
speculos-core (Rust)   metamodel · ops · name resolution · views + roll-up · lint · exports · rule interpreter
                       domain model (contexts, context map, language) · OWL/SKOS export and import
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

### Git

`speculos.yaml` is a plain file, so you version it with the rest of your code.
The **changes** button in the top bar draws the uncommitted edits on the
diagram, at every level: added boxes and lines are green, changed ones amber,
removed ones stay in place in red. A box whose lower levels changed shows how
many changes are inside it, so you know where to drill in. Select a changed
box to see its old and new values.

The **History** tab lists the commits that touched it. Pick one to see the
model as it was then (read-only), drawn the same way against its parent, with
a list of every added, removed and changed element, relationship, flow,
context and term. Click an entry to open the level where it is drawn. The top
entry shows uncommitted changes in the live model.

The same data is on the API: `GET /api/git/log`, `GET /api/git/model?rev=`,
`GET /api/git/diff?rev=` (a commit against its parent) or
`?from=&to=` (`to` defaults to the live model), and `rev=` on `/api/view`.
`base=` on `/api/view` merges the view with the same view at that revision
and adds a `diff` of what changed.

To keep the model in a remote repository instead of a local checkout:

```bash
speculos serve --repo git@github.com:acme/architecture.git \
  [--branch main] [--file arch/speculos.yaml] [--checkout ~/arch]
```

speculos clones the repository (by default into `~/.cache/speculos/`), commits
each edit after 3 seconds without changes, pushes it, and pulls every 30
seconds. The commit message lists the changes. Only the model file is
committed. On a conflict or a rejected push speculos aborts the rebase, shows the git
error and tries again on the next pull. It never force-pushes; resolve the
conflict in the checkout. git uses your own
credentials and never prompts.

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

### Chat

The **Chat** tab talks to an agent built on the
[Claude Agent SDK](https://code.claude.com/docs/en/agent-sdk). The chat is
[CopilotKit](https://copilotkit.ai)'s, and the browser and agent speak the
[AG-UI](https://docs.ag-ui.com) protocol. The agent runs as a small Node
service next to the server:

```bash
cd agent && npm install
SPECULOS_SERVER=http://127.0.0.1:4321 npm start         # http://127.0.0.1:4323/api/copilotkit
speculos serve --agent http://127.0.0.1:4323/api/copilotkit
```

The agent works like a coding agent at a terminal. It loads the speculos
skill (this repository is also a Claude Code plugin) and changes the model only
through the `speculos` CLI, so changes appear live and can be undone. It also
sees which view and element you are looking at, and can open a view and select
an element for you.

Its permissions are fixed. It can run `speculos` commands and read files in the
model's folder, and anything else is refused. It loads none of your Claude Code
settings, hooks or MCP servers. It listens on 127.0.0.1, and in a browser only
the speculOS page can use it: requests from other sites are refused. It waits
for the speculOS server if that is not up yet.

| Variable | Default |
|----------|---------|
| `SPECULOS_SERVER` | `http://127.0.0.1:4321` |
| `SPECULOS_AGENT_PORT` | `4323` |
| `SPECULOS_AGENT_MODEL` | `claude-opus-5-5` |
| `SPECULOS_BIN_DIR` | `../target/release` |
| `SPECULOS_AGENT_ORIGINS` | the server's URL |

Credentials: set `ANTHROPIC_API_KEY`. Without it, the Agent SDK uses
your Claude Code login.

## CLI

```text
speculos init [--example]                    create speculos.yaml
speculos convert [--out DIR]                 write the model as a folder of LikeC4 files
speculos serve [--port 4321] [--interpreter rules|llm|hybrid|off] [--auto-apply]
speculos show                                outline of the model (ids included)
speculos views | view <view> [--lens] [--flow]   views include contextmap, domain:<context>
speculos lint [--strict]
speculos add <kind> <name> [--in P] [--type T] [--tech T] [-d D] [--team T] [--status S] [--external]
speculos relate <from> <to> [label] [--tech T] [-i sync|async|data]
speculos update <target> [--name] [--type] [--tech] [-d] [--team] [--status] [--context C]
speculos remove <target> | unrelate <from> <to> | move <target> --in <parent>
speculos flow <name> --step "a>b:label" ...
speculos context <name> [-t core|supporting|generic] [-d D] [--namespace IRI] [--remove]
speculos map <upstream> <downstream> -p open-host-service -p conformist ...
speculos define <name> [definition] [-c context] [-k kind] [-a alias] [--avoid W] [--aggregate T] [--is-a T] [--maps-to T]
speculos relate-terms <from> <verb> <to> [--card 1..*]
speculos glossary [context]
speculos import owl <file.ttl> [--context C] [--dry-run]
speculos apply '<json ops>' | -              atomic batch (see skills/speculos/SKILL.md)
speculos say "<sentence>" [--apply]          try the voice interpreter
speculos transcript | suggestions | accept <id> | reject <id> | undo | redo
speculos export yaml|json|outline|glossary|owl|mermaid|structurizr [--view V] [-o file]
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
    context: sales
  - id: orders-db
    kind: container
    name: Orders DB
    type: database
    technology: PostgreSQL
    icon: postgresql     # optional: picked from technology anyway; or an image URL
relationships:
- from: order-service
  to: orders-db
  label: Stores orders
  technology: SQL
flows: []
contexts:
- id: sales
  name: Sales
  type: core
  terms:
  - name: Order
    kind: aggregate
    definition: A customer's request to buy products
    avoid:
    - basket
    relations:
    - verb: contains
      to: sales.order-line
      cardinality: 1..*
    implementedBy:
    - order-service
  - name: Order Line
    kind: entity
    aggregate: sales.order
    definition: One product and quantity in an order
- id: payments
  name: Payments
  type: generic
contextMap:
- upstream: sales
  downstream: payments
  patterns:
  - open-host-service
```

The file is nested for readability, written in a stable order, and is meant to
be reviewed in pull requests.

### As LikeC4 files

The model can also live in a folder of [LikeC4](https://likec4.dev) files, so
edits to different systems land in different files, and the LikeC4 VS Code
extension checks names across files while you edit by hand.

```text
speculos convert [--out speculos/]   write the folder; the YAML file is left in place
speculos serve -f speculos/          or run commands from the folder's parent
```

```text
speculos/
  likec4.config.json      model name (title), description, namespace
  specification.c4        element kinds, relationship kinds, tags
  model/shop.c4           one top-level element, its children, and the relationships that start there
  domain/sales.c4         one bounded context with its terms and context-map relationships
  domain/terms.c4         terms outside a context
  flows/checkout.c4       one flow as a dynamic view
  views/speculos.c4       a static view per level speculos draws, rewritten on every save
```

```c4
model {
  shop = system "Shop" {
    order-service = container "Order Service" {
      technology "Go"
    }
    orders-db = container "Orders DB" {
      technology "PostgreSQL"
      icon tech:postgresql
      metadata {
        archetype "database"
        team "Checkout"
      }
    }
  }
  shop.order-service -> shop.orders-db "Stores orders" {
    technology "SQL"
  }
}
```

- Fields LikeC4 has (title, description, technology, icon, tags) map directly.
  The rest (type, team, status, external, context) goes into `metadata`.
- Bounded contexts and terms are elements of kind `context` and `term`.
  Context-map relationships have the kind `contextMap`. Term relationships
  have the kinds `partOf`, `isA`, `mapsTo` and `implementedBy`, or no kind
  (verb as title).
- An id LikeC4 cannot use (a keyword such as `order`, a leading digit, a
  clash with a context id) is written escaped (`order_`), with the real id in
  `metadata { id }`.
- A change rewrites the `model` block and flows of the files it touches, so
  comments inside those blocks are lost. Other files are left as they are.
  Elements stay in the file they are in. Other blocks (static views,
  deployment, your own specification) and dynamic views with more than
  plain steps are kept as written.
- It reads what it writes, plus the common hand-written forms (kind before
  id, nested relationships, names looked up the way LikeC4 does). `extend`,
  two-way relationships, `link` and `style` are errors that name the file
  and line, because speculos could not store them. A `summary` is read as
  the description.
- `views/speculos.c4` holds a view for the landscape and for each element
  with children, so LikeC4's tools show the same levels. For example
  `npx likec4 export drawio speculos/` writes one `.drawio` file per view.
  Put your own views in another
  file; a hand-written view id wins and the generated one gets a `_view`
  suffix.
- LikeC4 rejects a relationship between an element and its own parent;
  speculos allows one, so avoid it in a LikeC4 folder.
- Logos: LikeC4 has its own icon set. A logo it does not have is kept in
  `metadata { logo }` and shown by speculos only.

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
- The rule grammar covers common phrasings of the language; free-form
  discussion of meaning is better served by the `llm` or `hybrid` mode.
- OWL export uses one ontology per context and *punning* (the ontology IRI
  is also a `spec:BoundedContext` individual), which is valid OWL 2 DL but
  some tools warn about it. Imported OWL axioms beyond classes, labels,
  subclassing, object properties and matches are ignored.
- Next: decision records (ADRs) linked to elements, deployment views, an MCP
  server next to the skill, and
  server-side SVG export.
