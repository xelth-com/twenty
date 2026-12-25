//! The `eck-crm` gateway: in development mode, a transparent streaming
//! reverse proxy in front of a stock Twenty Node server.

#![forbid(unsafe_code)]

pub mod app;
pub mod bridge;
pub mod caller;
pub mod clientconfig;
pub mod commands;
pub mod config;
pub mod files;
pub mod identity;
pub mod locale;
pub mod native;
pub mod permissions;
pub mod proxy;
pub mod record;
pub mod release;
pub mod rest;
pub mod snapshot;
pub mod startup;
pub mod state;
pub mod stream;
pub mod surface;
