//! Native storage, tools and context policies.
#![warn(missing_docs)]

pub mod channel;
mod clock;
mod context;
pub mod development;
mod file;
mod limits;
pub mod memory;
pub mod secrets;
mod sqlite;
pub mod status;
mod store;
mod tools;

pub use clock::SystemClock;
pub use context::{
    InstructionsContextSource, ProfileInstructionFile, ProfileInstructionFiles,
    profile_instruction_files,
};
pub use memory::{
    Memories, MemoryContextSource, MemoryError, MemoryList, MemoryPaths, Recall, memory_tool_specs,
    memory_tools,
};
pub use store::{Founder, SqliteStore, StorePaths, blob_path};
pub use tools::{
    LIFELINE, development_tool_specs, development_tools, native_tools, self_status_spec,
};

/// Configuration ownership for the host components assembled by the application.
pub const TABLE_OWNERS: [enco_kernel::TableOwner; 2] = [memory::TABLE_OWNER, channel::TABLE_OWNER];
