//! The machine a node runs on.
use serde::{Deserialize, Serialize};
use std::fmt;

/// The system and hardware of the machine a node runs on, as far as they stay the same while Enco
/// runs.
///
/// Its text form is what the status shows of a node, such as
/// `macOS (arm64), 10 cores, 32 GB memory`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    /// The operating system, such as `macOS` or `Linux`.
    pub system: String,
    /// The processor architecture as `uname -m` names it there, such as `arm64` or `x86_64`.
    pub architecture: String,
    /// How many processor cores Enco may use.
    pub cores: u32,
    /// The total memory in bytes; none when the machine did not say.
    pub memory: Option<u64>,
}

impl fmt::Display for Machine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            system,
            architecture,
            cores,
            memory,
        } = self;
        let plural = if *cores == 1 { "" } else { "s" };
        write!(f, "{system} ({architecture}), {cores} core{plural}, ")?;
        let Some(bytes) = memory else {
            return f.write_str("memory unknown");
        };
        // One decimal, left out when it is zero, as machines are sold by whole gigabytes.
        let tenths = (u128::from(*bytes) * 10 + GIGABYTE / 2) / GIGABYTE;
        match (tenths / 10, tenths % 10) {
            (whole, 0) => write!(f, "{whole} GB memory"),
            (whole, tenth) => write!(f, "{whole}.{tenth} GB memory"),
        }
    }
}

/// The bytes in one gigabyte of memory.
const GIGABYTE: u128 = 1 << 30;

#[cfg(test)]
mod tests {
    use super::Machine;

    #[test]
    fn a_machine_is_told_in_one_phrase() {
        let machine = |cores, memory| {
            let machine = Machine {
                system: "Linux".into(),
                architecture: "x86_64".into(),
                cores,
                memory,
            };
            machine.to_string()
        };
        assert_eq!(
            machine(10, Some(32 << 30)),
            "Linux (x86_64), 10 cores, 32 GB memory"
        );
        assert_eq!(
            machine(1, Some(2_055_208_960)),
            "Linux (x86_64), 1 core, 1.9 GB memory"
        );
        assert_eq!(machine(2, None), "Linux (x86_64), 2 cores, memory unknown");
    }
}
