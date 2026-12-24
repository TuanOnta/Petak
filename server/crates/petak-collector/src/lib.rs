//! Readers that turn Kubernetes and CSV input into snapshots. They never write to what they read.

pub mod csv;
pub mod image;
pub mod kubernetes;
pub mod policies;
pub mod watch;
