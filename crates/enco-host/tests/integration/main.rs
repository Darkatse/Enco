//! Integration tests share one binary, so an edit relinks the host once rather than per file.
// A harness starts a whole node in one async fn; laying out that future nests more queries than
// the default limit of 128 allows.
#![recursion_limit = "256"]
mod aligning;
mod backtrack;
mod catching_up;
mod channel;
mod content;
mod continuity;
mod copying;
mod delegation;
mod environment;
mod fallback;
mod following;
mod forwarding;
mod history;
mod home_following;
mod home_paths;
mod images;
mod instructions;
mod joining;
mod kernel;
mod memory;
mod node_intent;
mod overflow;
mod plugin_tools;
mod profiles;
mod recovery;
mod registered_elsewhere;
mod registrations;
mod registry;
mod remote;
mod removal;
mod renaming;
mod reports;
mod roaming;
mod roots;
mod secrets;
mod silence;
mod starting;
mod status;
mod store;
mod support;
mod takeover;
mod tools;
mod witness;
mod working_dir;
