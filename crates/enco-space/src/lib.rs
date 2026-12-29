//! What every node of a Space must compute alike.
//!
//! That is the commands to the control plane, how each is decided, how a node's own Sessions follow
//! the decided state, how its copies follow what other nodes tell of trees and channel accounts,
//! and whose turn it is to serve such an account.
//!
//! Each function reads only its arguments: no clock, no new identity, no storage. Agreeing on
//! the order of commands, storing them and writing the rows belong to the host.
#![warn(missing_docs)]
mod account;
mod command;
mod control;
mod decision;
mod follow;
mod invariant;
mod lease;
mod member;
mod root;
mod sessions;
mod version;
mod voting;
pub use account::*;
pub use command::*;
pub use control::*;
pub use decision::*;
pub use follow::*;
pub use invariant::*;
pub use lease::*;
pub use member::*;
pub use root::*;
pub use sessions::*;
pub use version::*;
pub use voting::*;
