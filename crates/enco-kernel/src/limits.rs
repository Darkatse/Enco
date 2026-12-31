use std::time::Duration;
pub(crate) const MAX_ATTEMPTS: u32 = 3;
pub(crate) const BACKOFF: [Duration; MAX_ATTEMPTS as usize - 1] =
    [Duration::from_secs(1), Duration::from_secs(4)];
/// Shrunk requests a Round sends after its service turned requests away as too large.
pub(crate) const MAX_OVERFLOW_RESENDS: u32 = 3;
pub(crate) const TOOL_RESULT_INLINE_BYTES: usize = 16 * 1024;
/// The most the root reads of what a node had done that a takeover left out.
pub(crate) const FORK_TEXT_BYTES: usize = TOOL_RESULT_INLINE_BYTES;
/// The most characters it reads of one message among that.
pub(crate) const FORK_WORDS_CHARS: usize = 300;
/// How much is shown of the beginning, and as much of the end, of a longer result.
pub(crate) const TOOL_RESULT_PREVIEW_BYTES: usize = 4 * 1024;
/// Entries the first read back from a Log's end asks for.
///
/// Each further read asks for as many as were read, so this only changes how often the store is
/// asked, never what the reads see.
pub(crate) const LOG_PAGE: usize = 256;
pub(crate) const SCHEDULER_TICK: Duration = Duration::from_secs(1);
pub(crate) const MIN_RECURRENCE_INTERVAL: Duration = Duration::from_secs(15 * 60);
pub(crate) const RECURRENCE_CHECK: usize = 100;

/// Successful trial calls required before a generation becomes a rollback target.
pub const TRIAL_CALLS: u32 = 5;

/// Maximum original bytes accepted for one image.
pub const IMAGE_MAX_BYTES: u64 = 10 * 1024 * 1024;

/// The longest wait between attempts of a channel operation, and how long a socket must stay open
/// before its reconnect skips the wait.
pub const CHANNEL_MAX_BACKOFF: Duration = Duration::from_secs(30);

/// How long reading from a channel's service may go on failing, attempt after attempt, before this
/// node counts as one that cannot serve the account.
pub const CHANNEL_UNANSWERED_MAX: Duration = Duration::from_mins(2);

pub(crate) const CONFIG_PROBE_IMAGE: &[u8] = include_bytes!("image/probe.png");

pub(crate) const CONFIG_PROBE_PROMPT: &str = "Reply with the single word OK.";

pub(crate) const CONFIG_PROBE_QUESTION: &str = "Does the state ask for the word OK?";
pub(crate) static CONFIG_PROBE_TOOL: std::sync::LazyLock<enco_core::DisclosedTool> =
    std::sync::LazyLock::new(|| {
        (&enco_core::ToolSpec {
            name: "probe".into(),
            description: "Configuration probe; you do not need to call this tool.".into(),
            input_schema: enco_core::InputSchema::empty(),
            effect: enco_core::Effect::ReadOnly,
        })
            .into()
    });
