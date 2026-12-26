//! AI auto edit for FilmCraft.
//!
//! An auto edit runs in four steps, and every step but the model call is in this crate:
//!
//! 1. The engine analyses the footage (shots, motion, brightness, colour, speech, image labels)
//!    and fills a [`context::VideoContext`].
//! 2. The editing styles the user picked are mixed ([`styles::mix`]) into one set of
//!    [`styles::StyleParams`]: pace, transitions, speed changes, punch-in zooms, colour look,
//!    captions and frame shape.
//! 3. A planner turns both into an [`plan::EditPlan`]: the built-in planner ([`heuristic`]), which
//!    needs no model and no network, or a model ([`providers`]): Apple's on-device model, Ollama,
//!    Gemini, Claude, OpenAI or any OpenAI-compatible server. A model's answer is checked and
//!    repaired by [`plan::EditPlan::validate`] before anything uses it; an answer that can't be used
//!    falls back to the built-in plan, and the result says so.
//! 4. The engine applies the plan to a new sequence through its own commands, as one undo step.
//!
//! On top of the styles, [`video_types`] describes the kinds of video people post (a Short, a vlog,
//! a tutorial, a full podcast episode…) and [`upload_kit`] makes what posting one needs: title
//! options, a description, tags, chapters, thumbnail moments and checks against the site's rules.
//! [`reference`] measures how a reference video is edited and plans the user's footage the same way.
//!
//! API keys never live in this crate: the caller passes them in a [`providers::ProviderConfig`].

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod base64;
pub mod context;
pub mod heuristic;
pub mod music;
pub mod plan;
pub mod planner;
pub mod prompt;
pub mod providers;
pub mod reels;
pub mod reference;
pub mod styles;
pub mod upload_kit;
pub mod video_types;

#[cfg(feature = "native")]
pub mod native;

/// Why a plan could not be made.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum AiError {
    /// The provider is not set up (no key, no helper, unknown provider).
    #[error("{0}")]
    NotConfigured(String),
    /// The request failed (network, HTTP status, the provider's own error message).
    #[error("{0}")]
    Request(String),
    /// The provider answered, but not with a usable plan.
    #[error("{0}")]
    BadAnswer(String),
}

pub type Result<T> = std::result::Result<T, AiError>;
