use teloxide::types::Message;

use crate::model::{Kind, MemberState};

/// What a single message carries, as checked against the Restrictions.
#[derive(Debug, Default)]
pub struct Content {
    /// Length of the text or caption in chars.
    pub text_len: usize,
    pub media: Option<Kind>,
}

/// Text or caption of a message.
pub fn message_text(msg: &Message) -> &str {
    msg.text().or_else(|| msg.caption()).unwrap_or_default()
}

impl Content {
    pub fn of(msg: &Message) -> Self {
        Self {
            text_len: message_text(msg).chars().count(),
            media: Kind::of_message(msg),
        }
    }
}

/// Checks a new message against the Restrictions and consumes Usage if it passes.
/// On rejection nothing is consumed.
pub fn try_accept_new(state: &mut MemberState, content: &Content, message_id: i32) -> bool {
    if !state.check_text(content.text_len) {
        return false;
    }
    if !state.check_limit(Kind::Messages, 1) {
        return false;
    }
    if let Some(kind) = content.media
        && !state.check_limit(kind, 1)
    {
        return false;
    }

    state.add_usage(Kind::Messages, 1);
    if let Some(kind) = content.media {
        state.add_usage(kind, 1);
        state.media_by_message.insert(message_id, kind);
    }
    true
}

/// Checks an edited message. Usage never decreases; only new media is checked and consumed.
/// On rejection nothing new is consumed.
pub fn try_accept_edit(state: &mut MemberState, content: &Content, message_id: i32) -> bool {
    if !state.check_text(content.text_len) {
        return false;
    }

    let previous = state.media_by_message.get(&message_id).copied();
    let added = match content.media {
        Some(kind) if previous != Some(kind) => Some(kind),
        _ => None,
    };
    if let Some(kind) = added
        && !state.check_limit(kind, 1)
    {
        return false;
    }
    if let Some(kind) = added {
        state.add_usage(kind, 1);
    }

    match content.media {
        Some(kind) => {
            state.media_by_message.insert(message_id, kind);
        }
        None => {
            state.media_by_message.remove(&message_id);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{self, Op, SetValue};

    fn content(text_len: usize, media: Option<Kind>) -> Content {
        Content { text_len, media }
    }

    fn state(ops: &[Op]) -> MemberState {
        let mut state = MemberState::default();
        commands::apply(&mut state, ops);
        state
    }

    #[test]
    fn messages_limit_counts_every_message() {
        let mut s = state(&[Op::Set(Kind::Messages, SetValue::Limit(2))]);
        let text = content(3, None);
        assert!(try_accept_new(&mut s, &text, 1));
        assert!(try_accept_new(&mut s, &content(1, Some(Kind::Photo)), 2));
        assert!(!try_accept_new(&mut s, &text, 3));
        assert_eq!(s.usage.get(&Kind::Messages), Some(&2));
    }

    #[test]
    fn photo_limit_is_per_message_and_nothing_consumed_on_reject() {
        let mut s = state(&[Op::Set(Kind::Photo, SetValue::Limit(5))]);
        assert!(try_accept_new(&mut s, &content(0, Some(Kind::Photo)), 1));
        assert!(try_accept_new(&mut s, &content(0, Some(Kind::Photo)), 2));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&2));
    }

    #[test]
    fn full_restriction_blocks_but_allows_other_kinds() {
        let mut s = state(&[Op::Set(Kind::Photo, SetValue::Full)]);
        assert!(!try_accept_new(&mut s, &content(0, Some(Kind::Photo)), 1));
        assert!(try_accept_new(&mut s, &content(4, None), 2));
    }

    #[test]
    fn text_full_blocks_text_and_captions() {
        let mut s = state(&[Op::Set(Kind::Text, SetValue::Full)]);
        assert!(!try_accept_new(&mut s, &content(1, None), 1));
        assert!(try_accept_new(&mut s, &content(0, Some(Kind::Photo)), 2));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&1));
    }

    #[test]
    fn text_limit_measures_chars() {
        let mut s = state(&[Op::Set(Kind::Text, SetValue::Limit(5))]);
        assert!(try_accept_new(&mut s, &content(5, None), 1));
        assert!(!try_accept_new(&mut s, &content(6, None), 2));
    }

    #[test]
    fn all_full_blocks_everything_and_off_clears() {
        let mut s = state(&[Op::Set(Kind::Photo, SetValue::Limit(2)), Op::AllFull]);
        assert!(!try_accept_new(&mut s, &content(1, None), 1));
        assert!(!try_accept_new(&mut s, &content(0, Some(Kind::Photo)), 2));
        // a later per-kind line overrides `all`
        commands::apply(&mut s, &[Op::Set(Kind::Messages, SetValue::Limit(10))]);
        assert!(!try_accept_new(&mut s, &content(1, None), 3));
        commands::apply(&mut s, &[Op::Set(Kind::Text, SetValue::Limit(150))]);
        assert!(try_accept_new(&mut s, &content(1, None), 4));
        assert!(!try_accept_new(&mut s, &content(0, Some(Kind::Photo)), 5));
        commands::apply(&mut s, &[Op::AllClear]);
        assert!(s.restrictions.is_empty());
        assert!(try_accept_new(&mut s, &content(0, Some(Kind::Photo)), 6));
    }

    #[test]
    fn edit_adds_only_new_media_and_never_refunds() {
        let mut s = state(&[Op::Set(Kind::Photo, SetValue::Limit(5))]);
        assert!(try_accept_new(&mut s, &content(0, None), 10));
        assert!(try_accept_edit(&mut s, &content(0, Some(Kind::Photo)), 10));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&1));
        // same media again consumes nothing
        assert!(try_accept_edit(&mut s, &content(0, Some(Kind::Photo)), 10));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&1));
        // removing media never refunds
        assert!(try_accept_edit(&mut s, &content(0, None), 10));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&1));
    }

    #[test]
    fn edit_rejected_on_text_length() {
        let mut s = state(&[Op::Set(Kind::Text, SetValue::Limit(5))]);
        assert!(try_accept_new(&mut s, &content(4, None), 7));
        assert!(!try_accept_edit(&mut s, &content(6, None), 7));
    }
}
