//! Real repositories in temporary folders. Nothing reads the real home folder or the network.

#![allow(clippy::unwrap_used, reason = "a test stops at the first surprise")]

mod checkpoints;
mod deliver;
mod diffs;
mod files;
mod large;
mod pulls;
mod repos;
mod sandbox;
mod worktrees;
