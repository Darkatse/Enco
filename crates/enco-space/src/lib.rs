//! What every node of a Space must compute alike: the commands to the control plane, how each
//! is decided, and how a node's own Sessions follow the decided state.
//!
//! Each function reads only its arguments: no clock, no new identity, no storage. Agreeing on
//! the order of commands, storing them and writing the rows belong to the host.
#![warn(missing_docs)]
mod command;
mod control;
mod invariant;
mod member;
mod root;
mod sessions;
mod version;
pub use command::*;
pub use control::*;
pub use invariant::*;
pub use member::*;
pub use root::*;
pub use sessions::*;
pub use version::*;
