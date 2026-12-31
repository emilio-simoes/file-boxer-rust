//! The desktop application of FileBoxer.
//!
//! The logic is apart from the views, so that it can be tested without a window: the models of [`application`],
//! [`disk`], [`search`] and [`dialogs`] know nothing about how they look.

pub mod application;
pub mod commands;
pub mod copier;
pub mod dialogs;
pub mod disk;
pub mod entries;
pub mod errors;
pub mod formatting;
pub mod log;
pub mod operations;
pub mod search;
pub mod selection;
pub mod services;
pub mod settings;
pub mod texts;
pub mod unexpected;
pub mod views;
