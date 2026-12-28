//! A Session reads that its node lost contact, and until when it goes on; and what Enco writes to
//! it of nodes that went or came back.
use super::*;

/// The note on an input from Enco that says `body`, for the Session of [`input`].
fn told(change: impl Fn(&mut ComposeInput), body: EventBody) -> String {
    let mut input = input();
    let mut item = incoming(1, "2026-10-02T14:47:00-04:00", "");
    let event = event_of(&mut item);
    event.source = EventSource::Enco;
    event.body = body;
    event.interactive = false;
    item.message.parts.clear();
    input.transcript.items = vec![item];
    change(&mut input);
    note_on(&reply(&input), 1).to_owned()
}

fn notice<'a>(node: impl Into<Option<&'a str>>, change: ContactChange) -> EventBody {
    EventBody::Contact(ContactNotice {
        node: node.into().map(String::from),
        change,
    })
}

fn gone(only_votes: bool) -> ContactChange {
    ContactChange::Gone(GoneNode {
        since: datetime("2026-10-02T14:32:00-04:00"),
        only_votes,
    })
}

#[test]
fn a_node_that_lost_contact_says_until_when_and_once_that_it_is_back() {
    let mut input = input();
    owner(&mut input).node.name = "vps".into();
    input.transcript.items = vec![incoming(1, "2026-10-02T14:33:00-04:00", "hello")];
    assert!(!text(&reply(&input)).contains("contact with"));

    input.lost_contact = Some(LostContact {
        since: datetime("2026-10-02T14:32:00-04:00"),
        until: datetime("2026-10-02T14:47:00-04:00"),
    });
    let first = reply(&input);
    let note = text(&first);
    assert!(note.contains("Since 2026-10-02 14:32, `vps`, the node you are on, has been out of contact with the rest of your Space. You go on here as you are until 2026-10-02 14:47."), "{note}");
    // It is the same in every request until contact is back.
    input.previous = Some(first.clone());
    assert_eq!(reply(&input).items, first.items);

    input.lost_contact = None;
    input
        .transcript
        .items
        .push(incoming(2, "2026-10-02T14:40:00-04:00", "and now?"));
    let back = reply(&input);
    assert!(
        text(&back)
            .contains("The node you are on is in contact with the rest of your Space again.")
    );

    let mut unnamed = self::input();
    unnamed.owner_context = None;
    unnamed.lost_contact = Some(LostContact {
        since: datetime("2026-10-02T14:32:00-04:00"),
        until: datetime("2026-10-02T14:47:00-04:00"),
    });
    unnamed.transcript.items = vec![incoming(1, "2026-10-02T14:33:00-04:00", "hello")];
    assert!(
        text(&reply(&unnamed))
            .contains("Since 2026-10-02 14:32, the machine you are on has been out of contact")
    );
}

/// Work that was cut off is there to go on with, so nothing says that the turn may just end.
#[test]
fn work_that_was_cut_off_is_told_as_something_to_go_on_with() {
    let named = told(|_| {}, EventBody::WorkCutOff(Some("mac".into())));
    assert!(named.ends_with("This message is from Enco, not from the owner. Your work on `mac` was cut off when `mac` lost contact with your Space, and no one has asked you for anything new. Go on with what can be done from here, or ask the owner what they would like."), "{named}");
    let unnamed = told(
        |input| input.owner_context = None,
        EventBody::WorkCutOff(None),
    );
    assert!(!unnamed.contains('`') && unnamed.contains("Your work was cut off"));
}

#[test]
fn what_became_of_a_node_is_told_with_what_may_be_done_about_it() {
    let on =
        |here: &'static str| move |input: &mut ComposeInput| owner(input).node.name = here.into();
    let gone_node = told(on("homelab"), notice("vps", gone(false)));
    assert!(gone_node.contains("This message is from Enco, not from the owner. `vps` has been out of contact since 2026-10-02 14:32, and the owner may not know. Decide what comes first: going on with what you were doing, finding out what is wrong with `vps`, or telling the owner."), "{gone_node}");
    let witness = told(on("homelab"), notice("witness", gone(true)));
    assert!(witness.contains("It only votes, so no work waits on it."));

    let lost_at = || ContactChange::Lost(datetime("2026-10-02T14:32:00-04:00"));
    let lost = told(on("vps"), notice("vps", lost_at()));
    assert!(lost.contains("At 2026-10-02 14:32 `vps` lost contact with the rest of your Space while you were on it, and the owner may not know."), "{lost}");

    let back = told(on("homelab"), notice("mac", ContactChange::Back));
    assert!(
        back.contains(
            "`mac` is back in contact. You are on `homelab`; whether to go to `mac` is up to you."
        ),
        "{back}"
    );
    let back = told(on("mac"), notice("mac", ContactChange::Back));
    assert!(back.contains("`mac` is back in contact.") && !back.contains("up to you"));

    // Without the owner's context no node is named.
    let unnamed = |change| told(|input| input.owner_context = None, notice(None, change));
    let gone_node = unnamed(gone(false));
    assert!(gone_node.contains("A machine in your Space has been out of contact since 2026-10-02 14:32, and the owner may not know."), "{gone_node}");
    let lost = unnamed(lost_at());
    assert!(lost.contains("At 2026-10-02 14:32 the machine you were on lost contact with the rest of your Space, and the owner may not know."), "{lost}");
    let back = unnamed(ContactChange::Back);
    assert!(
        back.ends_with("A machine in your Space is back in contact."),
        "{back}"
    );
}
