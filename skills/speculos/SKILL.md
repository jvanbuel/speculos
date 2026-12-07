---
name: speculos
description: Model, document and evolve software architecture and its domain model with speculos (typed C4 plus domain-driven design: bounded contexts, context map, ubiquitous language, exportable as OWL). Use when asked to document a codebase's architecture, draw or update architecture/C4 diagrams, capture a ubiquitous language or glossary, map bounded contexts, record what was decided in a design discussion, turn a meeting transcript into architecture changes, or keep speculos.yaml in sync with the code.
---

# speculos

speculos keeps a **typed C4 architecture model** in `speculos.yaml` and renders
it as live diagrams. You change the model with the `speculos` CLI; if a
`speculos serve` is running, every open browser updates immediately.

Never draw diagrams by hand: add elements and relationships, and the views
(landscape, context, containers, components) are derived and laid out
automatically.

## Read first

```bash
speculos show            # the whole model as an outline, with #ids
speculos lint            # problems to fix
speculos views           # views that exist
```

No `speculos.yaml` yet? `speculos init --name "<System name>"`.

The model may instead be a `speculos/` folder of LikeC4 `.c4` files (see the
README). Change it with the same commands; they keep each element in its
file. If you edit `.c4` files by hand, run `speculos lint` after: it reports
syntax speculos cannot store with the file and line.

## The metamodel

| kind | lives in | types (`--type`) |
|------|----------|------------------|
| `person` | top level | person, team, role |
| `system` | top level | system (`--external` for systems you don't own) |
| `container` | a system | service, webapp, mobile, desktop, cli, database, cache, queue, topic, storage, function, gateway, batch, file, library |
| `component` | a container | component, module, controller, repository, worker, ui, adapter, store |

A **container** is something that runs or stores data on its own (a deployable
service, a database, a SPA, a CLI, a queue). A **component** is a major part
inside one container (a module, a controller, a repository). Pick the type
that matches; it drives the shape and icon.

Every element can have `description` (one sentence, what it does and why),
`technology`, `team`, `status` (`existing`, `proposed`, `deprecated`,
`removed`) and `tags`. Systems, containers and components show a logo picked
from `technology` (`Python`, `PostgreSQL`, `Databricks`, ...). Set `icon`
(CLI: `update --logo`) to a technology name or an image URL to choose another
one; an empty value clears it.

Relationships have a `label` (a verb phrase: "Places orders", "Reads
settings from"), `technology` ("JSON/HTTPS", "SQL", "Kafka") and
`interaction`: `sync` (request/response), `async` (events, queues), `data`
(replication, batch, file drop).

**Model relationships at the most detailed level you know.** A relationship
between two components automatically appears between their containers and
systems in higher-level views. Do not add the same relationship again at a
higher level.

## The domain model (DDD)

The same file holds the **strategic and tactical design**:

- **Bounded contexts** (`type`: `core`, `supporting`, `generic`). Assign
  containers or components to one with `context` (children inherit it).
- The **context map**: `mapContexts` from upstream to downstream with
  patterns `open-host-service`, `published-language`, `customer-supplier`,
  `conformist`, `anticorruption-layer`, `partnership`, `shared-kernel`,
  `separate-ways`.
- The **ubiquitous language**: terms in a context, with `kind`
  (`aggregate`, `entity`, `value-object`, `domain-event`, `command`,
  `policy`, `read-model`, `service`, `role`, `concept`), a `definition` in
  the words of the domain experts, `aliases`, words to `avoid`, the
  `aggregate` it belongs to, `isA` (generalisation), associations
  (`relateTerms` with a verb and cardinality), `mapsTo` (the corresponding
  term in another context) and `implementedBy` (element ids).

Term ids are `<context>.<slug>` (`sales.order-line`). The same word may name
different terms in different contexts: that is the point of bounded
contexts; say how they translate with `mapsTo`.

```bash
speculos apply - <<'EOF'
[
  {"op":"context","name":"Sales","type":"core","description":"Taking orders"},
  {"op":"context","name":"Billing","type":"generic"},
  {"op":"mapContexts","upstream":"sales","downstream":"billing","patterns":["open-host-service","conformist"]},
  {"op":"update","target":"order-service","set":{"context":"sales"}},
  {"op":"define","name":"Order","context":"sales","kind":"aggregate","definition":"A customer's request to buy products","avoid":["basket"],"implementedBy":["order-service"]},
  {"op":"define","name":"Order Line","context":"sales","kind":"entity","aggregate":"sales.order","definition":"One product and quantity in an order"},
  {"op":"relateTerms","from":"sales.order","verb":"contains","to":"sales.order-line","cardinality":"1..*"},
  {"op":"define","name":"Order Placed","context":"sales","kind":"domain-event","definition":"A customer committed to an order"},
  {"op":"define","name":"Invoice","context":"billing","kind":"aggregate","definition":"A request for payment","mapsTo":["sales.order"]}
]
EOF
speculos glossary [context]                          # the language, per context
speculos export owl -o domain.ttl                    # OWL/SKOS Turtle, one ontology per context
speculos import owl vocabulary.ttl --context billing # OWL classes or SKOS concepts become terms
```

Shortcuts: `speculos context`, `speculos map`, `speculos define`,
`speculos relate-terms` (see `--help`). Other operations: `removeContext`,
`unmapContexts`, `undefine` (`target`), `unrelateTerms` (`from`, `to`,
optional `verb`). `define` on an existing term updates it and merges
`aliases`, `avoid` and `mapsTo`.

When documenting a codebase, derive the language from the code's domain
types (aggregates, events, commands) and from READMEs and issue titles; ask
the user before inventing definitions. Lint flags words to avoid that are
used in names and descriptions, terms without definitions, and the same word
in two contexts without a translation.

## Changing the model

Batch changes with `apply` (atomic: all or nothing). References may be ids or
names.

```bash
speculos apply - <<'EOF'
[
  {"op":"add","kind":"system","name":"Shop","description":"Lets customers buy products"},
  {"op":"add","kind":"container","name":"Order Service","in":"shop","type":"service","technology":"Go","description":"Takes and tracks orders"},
  {"op":"add","kind":"container","name":"Orders DB","in":"shop","type":"database","technology":"PostgreSQL"},
  {"op":"relate","from":"order-service","to":"orders-db","label":"Stores orders","technology":"SQL"},
  {"op":"update","target":"order-service","set":{"team":"Checkout","status":"existing"}},
  {"op":"flow","name":"Checkout","steps":[{"from":"customer","to":"storefront","label":"Pays"},{"from":"storefront","to":"order-service","label":"Places order"}]}
]
EOF
```

Other operations: `remove` (`target`, cascades to children and
relationships), `move` (`target`, `in`), `unrelate` (`from`+`to` or `id`),
`updateRelationship` (`from`+`to` or `id`, `set`), `meta` (`name`,
`description`), `removeFlow` (`target`). Use `--dry-run` to validate first.

Single changes have shortcuts:

```bash
speculos add container "Order Service" --in shop --type service --tech Go -d "Takes and tracks orders"
speculos relate storefront order-service "Places orders" --tech JSON/HTTPS
speculos relate order-service events "Publishes OrderPlaced" -i async
speculos update order-service --status deprecated
speculos remove legacy-batch
```

Ids are derived from names (`Order Service` → `order-service`). Use the ids
printed by `show`.

## Documenting a codebase

1. `speculos show` to see what is already modelled.
2. Survey the repository: deployables (Dockerfiles, `main` entry points,
   workspace members, serverless functions, frontends), data stores and
   queues (connection strings, ORM config, docker-compose services), external
   APIs (HTTP clients, SDKs), and who uses the system.
3. Add people and the system first, then containers with technology and a
   one-line description, then components for the containers that matter.
4. Add relationships from imports, HTTP clients, queue producers/consumers
   and database access, at component level where you know it.
5. Add one or two flows for the most important use cases.
6. Identify bounded contexts, assign containers to them, map how they
   relate, and record the key terms of each context with definitions.
7. `speculos lint` and fix every warning (missing technology, labels,
   orphans, missing definitions, avoided words).
8. Tell the user which views to open (`speculos views`), e.g.
   `containers:<system>`, `contextmap`, `domain:<context>`.

## Turning a conversation into changes

When a `speculos serve` session is running with voice:

```bash
speculos transcript --limit 50      # who said what
speculos suggestions                # what the rule interpreter proposed
speculos accept 12 / speculos reject 12
```

Read the transcript, extract only what was **stated or agreed** (things "we
will" do are `status: proposed`), and apply it as one batch. Listen for the
language too: when people agree what a word means, or that a word is
confusing, record it with `define` (`definition`, `aliases`, `avoid`). Mention who
proposed what when you report back.

`speculos say "<sentence>"` shows how the deterministic interpreter would
understand a sentence; add `--apply` to apply it.

## Exports

```bash
speculos export mermaid --view containers:shop   # Mermaid flowchart, C4 styled
speculos export structurizr                      # Structurizr DSL
speculos export outline
speculos export glossary
speculos export owl                              # Turtle: OWL classes + SKOS labels
speculos export mermaid --view domain:sales      # Mermaid flowchart of a language
```

## Rules

- Keep descriptions to one sentence, technologies concrete ("Rust, axum",
  not "backend").
- Don't model classes or functions; components are coarse-grained.
- Prefer `proposed` over deleting when a change is only planned.
- Run `speculos lint` after changes and leave the model lint-clean.
