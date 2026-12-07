//! # speculos-core
//!
//! The deterministic heart of speculos. Everything here is pure: the same
//! input always gives the same output, which makes the model safe to drive
//! from agents, from the CLI, from the web UI and from live voice at once.

pub mod diff;
pub mod domain;
pub mod export;
pub mod format;
pub mod interpret;
pub mod likec4;
pub mod lint;
pub mod model;
pub mod ops;
pub mod owl;
pub mod resolve;
pub mod view;

pub use model::{
    BoundedContext, ContextPattern, ContextRelation, Element, Flow, FlowStep, Interaction, Kind, Model, Relationship, Status,
    SubdomainType, Term, TermKind, TermRelation,
};
pub use ops::{apply_all, Change, Op};
pub use view::{Lens, View, ViewKind};
