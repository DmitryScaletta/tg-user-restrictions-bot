use std::collections::BTreeMap;

use teloxide::types::Message;

use crate::model::{Kind, MemberState, Restriction};

#[derive(Debug, Default)]
pub struct Content {
    /// Length of the text or caption in chars (longest caption in an album).
    pub text_len: usize,
    pub media: BTreeMap<Kind, u32>,
}

pub fn media_kind(msg: &Message) -> Option<Kind> {
    if msg.photo().is_some() {
        Some(Kind::Photo)
    } else if msg.video().is_some() {
        Some(Kind::Video)
    } else if msg.video_note().is_some() {
        Some(Kind::Circles)
    } else if msg.audio().is_some() {
        Some(Kind::Audio)
    } else if msg.voice().is_some() {
        Some(Kind::Voice)
    } else if msg.animation().is_some() {
        Some(Kind::Gifs)
    } else if msg.sticker().is_some() {
        Some(Kind::Stickers)
    } else if msg.poll().is_some() {
        Some(Kind::Polls)
    } else if msg.document().is_some() {
        Some(Kind::Files)
    } else {
        None
    }
}

pub fn content_of(msgs: &[Message]) -> Content {
    let mut content = Content::default();
    for msg in msgs {
        if let Some(kind) = media_kind(msg) {
            content
                .media
                .entry(kind)
                .and_modify(|count| *count = count.saturating_add(1))
                .or_insert(1);
        }
        let text = msg.text().or_else(|| msg.caption()).unwrap_or_default();
        let len = text.chars().count();
        if len > content.text_len {
            content.text_len = len;
        }
    }
    content
}

/// Checks a new message (or album) against the Restrictions and consumes Usage if it passes.
/// On rejection nothing is consumed. `single_message` is the message id for edit-delta tracking
/// (None for albums).
pub fn try_accept_new(state: &mut MemberState, content: &Content, single_message: Option<i32>) -> bool {
    if !check_text(state, content.text_len) {
        return false;
    }
    if !check_limit(state, Kind::Messages, 1) {
        return false;
    }
    for (kind, count) in &content.media {
        if !check_limit(state, *kind, *count) {
            return false;
        }
    }

    add_usage(state, Kind::Messages, 1);
    for (kind, count) in &content.media {
        add_usage(state, *kind, *count);
    }
    if let Some(message_id) = single_message
        && !content.media.is_empty()
    {
        state.media.insert(message_id, content.media.clone());
    }
    true
}

/// Checks an edited message. Usage never decreases; only the growth of media counts is checked
/// and consumed. On rejection nothing new is consumed.
pub fn try_accept_edit(state: &mut MemberState, content: &Content, message_id: i32) -> bool {
    if !check_text(state, content.text_len) {
        return false;
    }

    let previous = state.media.get(&message_id).cloned().unwrap_or_default();
    let mut deltas: Vec<(Kind, u32)> = Vec::new();
    for (kind, count) in &content.media {
        let had = previous.get(kind).copied().unwrap_or(0);
        if *count > had {
            let delta = count.saturating_sub(had);
            if !check_limit(state, *kind, delta) {
                return false;
            }
            deltas.push((*kind, delta));
        }
    }

    for (kind, delta) in deltas {
        add_usage(state, kind, delta);
    }
    if content.media.is_empty() {
        state.media.remove(&message_id);
    } else {
        state.media.insert(message_id, content.media.clone());
    }
    true
}

fn check_text(state: &MemberState, len: usize) -> bool {
    match state.restrictions.get(&Kind::Text) {
        None => true,
        Some(Restriction::Full) => len == 0,
        Some(Restriction::Limit(max)) => match u32::try_from(len) {
            Ok(len) => len <= *max,
            Err(_err) => false,
        },
    }
}

fn check_limit(state: &MemberState, kind: Kind, add: u32) -> bool {
    match state.restrictions.get(&kind) {
        None => true,
        Some(Restriction::Full) => false,
        Some(Restriction::Limit(max)) => {
            let used = state.usage.get(&kind).copied().unwrap_or(0);
            used.saturating_add(add) <= *max
        }
    }
}

fn add_usage(state: &mut MemberState, kind: Kind, add: u32) {
    state
        .usage
        .entry(kind)
        .and_modify(|used| *used = used.saturating_add(add))
        .or_insert(add);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{self, Op, SetValue};

    fn content(text_len: usize, media: &[(Kind, u32)]) -> Content {
        Content {
            text_len,
            media: media.iter().copied().collect(),
        }
    }

    fn state(ops: &[Op]) -> MemberState {
        let mut state = MemberState::default();
        commands::apply(&mut state, ops);
        state
    }

    #[test]
    fn messages_limit_counts_every_message() {
        let mut s = state(&[Op::Set(Kind::Messages, SetValue::Limit(2))]);
        let text = content(3, &[]);
        assert!(try_accept_new(&mut s, &text, None));
        assert!(try_accept_new(&mut s, &content(1, &[(Kind::Photo, 1)]), None));
        assert!(!try_accept_new(&mut s, &text, None));
        assert_eq!(s.usage.get(&Kind::Messages), Some(&2));
    }

    #[test]
    fn photo_limit_is_per_item_and_nothing_consumed_on_reject() {
        let mut s = state(&[Op::Set(Kind::Photo, SetValue::Limit(5))]);
        assert!(try_accept_new(&mut s, &content(0, &[(Kind::Photo, 3)]), None));
        assert!(!try_accept_new(&mut s, &content(0, &[(Kind::Photo, 6)]), None));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&3));
        assert!(try_accept_new(&mut s, &content(0, &[(Kind::Photo, 2)]), None));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&5));
    }

    #[test]
    fn full_restriction_blocks_but_allows_other_kinds() {
        let mut s = state(&[Op::Set(Kind::Photo, SetValue::Full)]);
        assert!(!try_accept_new(&mut s, &content(0, &[(Kind::Photo, 1)]), None));
        assert!(try_accept_new(&mut s, &content(4, &[]), None));
    }

    #[test]
    fn text_full_blocks_text_and_captions() {
        let mut s = state(&[Op::Set(Kind::Text, SetValue::Full)]);
        assert!(!try_accept_new(&mut s, &content(1, &[]), None));
        assert!(try_accept_new(&mut s, &content(0, &[(Kind::Photo, 1)]), None));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&1));
    }

    #[test]
    fn text_limit_measures_chars() {
        let mut s = state(&[Op::Set(Kind::Text, SetValue::Limit(5))]);
        assert!(try_accept_new(&mut s, &content(5, &[]), None));
        assert!(!try_accept_new(&mut s, &content(6, &[]), None));
    }

    #[test]
    fn all_full_blocks_everything_and_off_clears() {
        let mut s = state(&[Op::Set(Kind::Photo, SetValue::Limit(2)), Op::AllFull]);
        assert!(!try_accept_new(&mut s, &content(1, &[]), None));
        assert!(!try_accept_new(&mut s, &content(0, &[(Kind::Photo, 1)]), None));
        // a later per-kind line overrides `all`
        commands::apply(&mut s, &[Op::Set(Kind::Messages, SetValue::Limit(10))]);
        assert!(!try_accept_new(&mut s, &content(1, &[]), None));
        commands::apply(&mut s, &[Op::Set(Kind::Text, SetValue::Limit(150))]);
        assert!(try_accept_new(&mut s, &content(1, &[]), None));
        assert!(!try_accept_new(&mut s, &content(0, &[(Kind::Photo, 1)]), None));
        commands::apply(&mut s, &[Op::AllClear]);
        assert!(s.restrictions.is_empty());
        assert!(try_accept_new(&mut s, &content(0, &[(Kind::Photo, 1)]), None));
    }

    #[test]
    fn edit_adds_only_the_delta_and_never_refunds() {
        let mut s = state(&[Op::Set(Kind::Photo, SetValue::Limit(5))]);
        assert!(try_accept_new(&mut s, &content(0, &[]), Some(10)));
        assert!(try_accept_edit(&mut s, &content(0, &[(Kind::Photo, 2)]), 10));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&2));
        assert!(try_accept_edit(&mut s, &content(0, &[(Kind::Photo, 4)]), 10));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&4));
        assert!(!try_accept_edit(&mut s, &content(0, &[(Kind::Photo, 6)]), 10));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&4));
        assert!(try_accept_edit(&mut s, &content(0, &[(Kind::Photo, 1)]), 10));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&4));
    }

    #[test]
    fn edit_rejected_on_text_length() {
        let mut s = state(&[Op::Set(Kind::Text, SetValue::Limit(5))]);
        assert!(try_accept_new(&mut s, &content(4, &[]), Some(7)));
        assert!(!try_accept_edit(&mut s, &content(6, &[]), 7));
    }
}
