//! The `eck-crm` gateway: in development mode, a transparent streaming
//! reverse proxy in front of a stock Twenty Node server.

#![forbid(unsafe_code)]

pub mod app;
pub mod bridge;
pub mod caller;
pub mod commands;
pub mod config;
pub mod identity;
pub mod native;
pub mod proxy;
pub mod record;
pub mod state;
