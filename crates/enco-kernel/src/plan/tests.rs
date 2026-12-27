use super::*;
use crate::{test_support::*, transcript};

/// The text messages that a plan with `item` alone sends of `transcript`.
fn sent(item: PlanItem, transcript: &Transcript) -> Result<Vec<String>, PlanError> {
    let plan = ContextPlan {
        items: vec![item],
        tools: vec![],
        max_output_tokens: std::num::NonZeroU32::MIN,
        omitted: vec![],
    };
    let request = resolve(&plan, transcript, PluginId::new())?;
    Ok(request.messages.iter().map(Message::joined_text).collect())
}

/// A plan says what the model is told: what it refers to always sends something, and where the
/// fact sends nothing of its own, that is the note.
#[test]
fn a_plan_refers_to_nothing_that_the_model_does_not_get() {
    let mut photo = said("");
    if let EventBody::UserMessage { attachments, .. } = &mut photo {
        attachments.push(Attachment::Image(Image {
            format: ImageFormat::Png,
            size: 4,
            content: ContentHash::of(b"blob"),
        }));
    }
    let history = entries(vec![
        holder_changed(&node_ref("here"), &node_ref("there")),
        consumed(photo),
        consumed(said("words")),
    ]);
    let [moved, photo, words] = [0, 1, 2].map(|index| history[index].pos);
    let transcript = transcript::project(&transcript::conversation(&history));
    let note = |text: &str| Inline {
        role: Role::User,
        text: text.into(),
        sources: vec![],
    };
    let refer = |pos, images, told: Option<&str>| {
        let note = told.map(note);
        sent(PlanItem::Log { pos, images, note }, &transcript)
    };

    assert!(refer(moved, true, None).is_err());
    assert_eq!(refer(moved, true, Some("moved")).unwrap(), ["moved"]);
    assert!(refer(photo, false, None).is_err());
    assert_eq!(refer(photo, true, None).unwrap(), [""]);
    assert_eq!(refer(photo, false, Some("a photo")).unwrap(), ["a photo"]);
    assert_eq!(
        refer(words, true, Some("said now")).unwrap(),
        ["said now", "words"]
    );
    // A blank text says nothing, wherever the composer writes it.
    assert!(refer(words, true, Some(" \n")).is_err());
    assert!(sent(PlanItem::Message(note(" ")), &transcript).is_err());
}
