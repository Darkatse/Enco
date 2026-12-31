//! Native storage, tools and context policies.
#![warn(missing_docs)]

mod answers;
mod background;
pub mod channel;
mod clock;
mod command_process;
pub mod development;
mod environment;
mod file;
mod following;
pub mod key_file;
mod limits;
pub mod link;
mod machine;
mod markdown;
pub mod membership;
pub mod memory;
mod output;
mod process_group;
mod questions;
mod removal;
pub mod secrets;
mod sqlite;
pub mod status;
mod store;
mod tools;

pub use background::BackgroundCommands;
pub use clock::{MachineClock, SteadyClock, SystemClock};
pub use following::Following;
pub use machine::this_machine;
pub use memory::{
    Memories, MemoryContextSource, MemoryError, MemoryList, Recall, memory_tool_specs, memory_tools,
};
pub use questions::answer_questions;
pub use removal::stand_in;
pub use status::self_status_spec;
pub use store::{
    CONTENT_MAX_BYTES, CreatedTo, Entrant, FullNodeStore, InvalidManifest, InvalidSourcePath, Join,
    JoinAs, Joining, KnownNodes, Manifest, OngoingBackgroundCommand, OpenStoreError, Opened,
    Quorums, SourcePath, SpaceStore, StorePaths, blob_path,
};
pub use tools::{
    LIFELINE, development_tool_specs, development_tools, native_tool_specs, native_tools,
};

/// Configuration ownership for the host components assembled by the application.
pub const TABLE_OWNERS: [enco_kernel::TableOwner; 2] = [memory::TABLE_OWNER, channel::TABLE_OWNER];
