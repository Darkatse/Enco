//! Fixed P0 policy limits; these are not runtime configuration.
pub(crate) const FILE_READ_DEFAULT_LINES: u64 = 2_000;
pub(crate) const FILE_READ_MAX_LINES: u64 = 10_000;
// Telegram states its upload limits in MB; decimal bytes stay within either reading.
pub(crate) const MESSAGE_FILE_MAX_BYTES: u64 = 50_000_000;
/// How long a call waits for its command to end; the command then goes on in the background.
pub(crate) const COMMAND_WAIT: std::time::Duration = std::time::Duration::from_secs(120);
/// How long it waits when the command is to run in the background. Most commands with a mistake in
/// them fail at once, so the call shows it.
pub(crate) const COMMAND_WAIT_IN_BACKGROUND: std::time::Duration =
    std::time::Duration::from_secs(1);
/// How long the pipe of a command that has ended is still read while something keeps it open.
pub(crate) const COMMAND_EXIT_GRACE: std::time::Duration = std::time::Duration::from_millis(500);
/// While a call waits for a command, how much of the beginning of its output is kept in memory, and
/// as much of the end.
pub(crate) const COMMAND_OUTPUT_KEPT_BYTES: usize = 1024 * 1024;
/// How much the Agent is shown of the end of a background command's output.
pub(crate) const COMMAND_OUTPUT_LAST_BYTES: usize = 4 * 1024;
/// How much of a background command's output goes to its file; `fs_read` reads a file whole.
pub(crate) const COMMAND_OUTPUT_FILE_BYTES: usize = 64 * 1024 * 1024;
/// How long that file is kept once nothing more is written to it.
pub(crate) const COMMAND_OUTPUT_FILE_KEPT_FOR: std::time::Duration =
    std::time::Duration::from_hours(7 * 24);
/// How much is shown of a command line.
pub(crate) const COMMAND_LINE_CHARS: usize = 200;
/// How long to wait before trying again what could not be written about a background command.
pub(crate) const COMMAND_RETRY_PAUSE: std::time::Duration = std::time::Duration::from_secs(1);
pub(crate) const MEMORY_RECALL_DEFAULT: u64 = 8;
pub(crate) const MEMORY_RECALL_MAX: u64 = 20;
pub(crate) const MEMORY_RELEVANCE_THRESHOLD: f64 = 0.5;
pub(crate) const EMBED_BATCH: usize = 64;
pub(crate) const SECRET_VALUE_MAX_BYTES: usize = 64 * 1024;

// A destination that stays unavailable must not starve later logical deliveries.
pub(crate) const CHANNEL_ATTEMPTS: u32 = 4;
pub(crate) const CHANNEL_ACTIVITY_BATCH: usize = 2;
pub(crate) const CHANNEL_ACTIVITY_TOOLS: usize = 5;
pub(crate) const CHANNEL_ACTIVITY_LINE_CHARS: usize = 60;
pub(crate) const CHANNEL_ACTIVITY_INTERVAL: std::time::Duration = std::time::Duration::from_secs(4);
/// For how long a node lets the others go first after it served an account and could not read from
/// the service.
///
/// That the service says which account it is does not tell that it can be read again. To find out,
/// the node has to take the account, for as long as it goes on trying to read.
pub(crate) const CHANNEL_OTHERS_FIRST: std::time::Duration = std::time::Duration::from_hours(1);
pub(crate) const RECENT_DELIVERY_FAILURES: u32 = 10;
pub(crate) const BUILD_DIAGNOSTICS: usize = 12;
pub(crate) const PLAN_CHAIN_LIMIT: usize = 32;
/// How many changed Sessions wait for a listener; one that falls further behind looks at every
/// Session instead.
pub(crate) const SESSION_CHANGES_CAPACITY: usize = 1024;
