//! The main program: it holds everything together, and nothing of it draws or listens itself.
#![allow(dead_code)]
pub mod brain;
pub mod cut;
pub mod desktop;
pub mod download;
pub mod engine;
#[cfg(test)]
mod engine_tests;
pub mod eyes;
pub mod hands;
pub mod later;
pub mod live;
pub mod opener;
pub mod part;
pub mod ports;
pub mod server;
pub mod session;
pub mod start;
pub mod steps;
pub mod trouble;
pub mod web;
