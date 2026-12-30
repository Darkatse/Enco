//! Integration tests share one binary, so an edit relinks the host once rather than per file.
mod channel_mapper;
mod channel_socket;
#[path = "../../src/client.rs"]
mod client;
mod composer;
mod configuration;
mod daemon;
mod decision;
mod development;
mod discord_mapper;
mod gemini;
mod init;
mod joining;
mod lifecycle;
mod live;
mod memory;
mod onebot;
mod overflow;
#[path = "../../src/paths.rs"]
#[expect(dead_code, reason = "the tests use the layout, not every accessor")]
mod paths;
mod process;
mod profiles;
#[path = "../../src/protocol.rs"]
mod protocol;
mod provider_records;
mod quotes;
mod reminder;
mod secrets;
mod stand_in;
mod support;
mod telegram_images;
mod telegram_outgoing;
mod web;
