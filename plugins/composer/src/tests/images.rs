//! Which images a request carries, and what is said of those it does not.
use super::*;

#[test]
fn images_stop_at_the_first_entry_that_does_not_fit_and_text_targets_keep_descriptions() {
    let mut input = input();
    for (index, (count, megabytes)) in [(1, 4), (2, 9), (2, 9), (1, 9)].into_iter().enumerate() {
        let image = image(megabytes * 1024 * 1024);
        let mut item = incoming(
            u64::try_from(index + 1).unwrap(),
            "2026-10-02T14:00:00Z",
            "describe",
        );
        item.message
            .parts
            .extend(vec![Part::Image(image.clone()); count]);
        let EventBody::UserMessage(message) = &mut event_of(&mut item).body else {
            panic!("owner fixture")
        };
        message.attachments = vec![AttachmentRef::Image(image); count];
        input.transcript.items.push(item);
    }
    let plan = reply(&input);
    let selected: Vec<_> = plan
        .items
        .iter()
        .filter_map(|item| match item {
            PlanItem::Log(reference) => Some(reference.images),
            _ => None,
        })
        .collect();
    assert_eq!(selected, [false, false, true, true]);
    assert_eq!(plan.omitted.len(), 3);
    input.previous = Some(plan);
    input.reply.accepts.clear();
    let text_only = reply(&input);
    assert!(
        text_only
            .items
            .iter()
            .all(|item| !matches!(item, PlanItem::Log(reference) if reference.images))
    );
    assert!(text(&text_only).contains("at /images/9437184.png"));
    assert_eq!(text_only.omitted.len(), 6);
}

#[test]
fn an_oversized_image_entry_is_omitted_as_a_whole() {
    let mut input = input();
    let mut item = incoming(1, "2026-10-02T14:00:00Z", "images");
    item.message
        .parts
        .extend(vec![Part::Image(image(9 * 1024 * 1024)); 4]);
    input.transcript.items.push(item);
    let plan = reply(&input);
    assert!(
        plan.items
            .iter()
            .all(|item| !matches!(item, PlanItem::Log(reference) if reference.images))
    );
    assert_eq!(plan.omitted.len(), 4);
}
