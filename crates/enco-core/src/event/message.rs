//! What of an input the model reads as a message.
use super::{Event, EventBody};
use crate::{Attachment, Message, Part, Quote, Role};

impl Event {
    /// The sole mapping from input to a model message: its own text, quoted pictures, then its own
    /// pictures.
    ///
    /// The composer narrates the circumstances, such as arrival and planned times. Input without
    /// text, such as a photo alone or a backtrack, has no text part; nor has one whose text is
    /// blank, which says nothing and which some services refuse.
    pub fn canonical_message(&self) -> Message {
        let (text, quote, attachments) = match &self.body {
            EventBody::UserMessage {
                text,
                quote,
                attachments,
                ..
            } => (text.as_str(), quote.as_ref(), attachments.as_slice()),
            EventBody::PluginRolledBack { text, .. } | EventBody::Reminder { text, .. } => {
                (text.as_str(), None, &[][..])
            }
            EventBody::SessionMessage(message) => (message.text.as_str(), None, &[][..]),
            EventBody::Fork(notice) => (notice.text.as_str(), None, &[][..]),
            EventBody::BackgroundCommandEnded(ended) => (ended.output.as_str(), None, &[][..]),
            EventBody::Backtrack { .. }
            | EventBody::ChildRunEnded { .. }
            | EventBody::WorkCutOff { .. }
            | EventBody::Contact(..)
            | EventBody::Halt(..)
            | EventBody::Compact
            | EventBody::SetProfile { .. }
            | EventBody::SetWorkingDir { .. }
            | EventBody::CancelSchedule { .. }
            | EventBody::Roam { .. } => ("", None, &[][..]),
        };
        let text = (!text.trim().is_empty()).then(|| Part::Text { text: text.into() });
        Message {
            role: Role::User,
            parts: text
                .into_iter()
                .chain(
                    quote
                        .into_iter()
                        .flat_map(Quote::images)
                        .chain(attachments.iter().filter_map(Attachment::image))
                        .cloned()
                        .map(Part::Image),
                )
                .collect(),
        }
    }
}
