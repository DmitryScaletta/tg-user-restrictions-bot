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

/// Kinds a message consumes one Usage of: `messages`, plus its media Kind when present.
pub fn consumed_kinds(content: &Content) -> impl Iterator<Item = Kind> {
    std::iter::once(Kind::Messages).chain(content.media)
}

/// Checks a new message against the Restrictions and consumes Usage if it passes.
/// On rejection nothing is consumed.
pub fn try_accept_new(state: &mut MemberState, content: &Content) -> bool {
    if !state.check_text(content.text_len) {
        return false;
    }
    if !consumed_kinds(content).all(|kind| state.check_limit(kind, 1)) {
        return false;
    }

    for kind in consumed_kinds(content) {
        state.add_usage(kind, 1);
    }
    true
}

/// Checks an edited message's text; edits never consume Usage.
pub fn try_accept_edit(state: &MemberState, content: &Content) -> bool {
    state.check_text(content.text_len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Op, SetValue};

    fn content(text_len: usize, media: Option<Kind>) -> Content {
        Content { text_len, media }
    }

    #[test]
    fn messages_limit_counts_every_message() {
        let mut s = MemberState::from_ops(&[Op::Set(Kind::Messages, SetValue::Limit(2))]);
        let text = content(3, None);
        assert!(try_accept_new(&mut s, &text));
        assert!(try_accept_new(&mut s, &content(1, Some(Kind::Photo))));
        assert!(!try_accept_new(&mut s, &text));
        assert_eq!(s.usage.get(&Kind::Messages), Some(&2));
    }

    #[test]
    fn photo_limit_is_per_message_and_nothing_consumed_on_reject() {
        let mut s = MemberState::from_ops(&[Op::Set(Kind::Photo, SetValue::Limit(5))]);
        assert!(try_accept_new(&mut s, &content(0, Some(Kind::Photo))));
        assert!(try_accept_new(&mut s, &content(0, Some(Kind::Photo))));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&2));
    }

    #[test]
    fn full_restriction_blocks_but_allows_other_kinds() {
        let mut s = MemberState::from_ops(&[Op::Set(Kind::Photo, SetValue::Full)]);
        assert!(!try_accept_new(&mut s, &content(0, Some(Kind::Photo))));
        assert!(try_accept_new(&mut s, &content(4, None)));
    }

    #[test]
    fn text_full_blocks_text_and_captions() {
        let mut s = MemberState::from_ops(&[Op::Set(Kind::Text, SetValue::Full)]);
        assert!(!try_accept_new(&mut s, &content(1, None)));
        assert!(try_accept_new(&mut s, &content(0, Some(Kind::Photo))));
        assert_eq!(s.usage.get(&Kind::Photo), Some(&1));
    }

    #[test]
    fn text_limit_measures_chars() {
        let mut s = MemberState::from_ops(&[Op::Set(Kind::Text, SetValue::Limit(5))]);
        assert!(try_accept_new(&mut s, &content(5, None)));
        assert!(!try_accept_new(&mut s, &content(6, None)));
    }

    #[test]
    fn all_full_blocks_everything_and_off_clears() {
        let mut s = MemberState::from_ops(&[Op::Set(Kind::Photo, SetValue::Limit(2)), Op::AllFull]);
        assert!(!try_accept_new(&mut s, &content(1, None)));
        assert!(!try_accept_new(&mut s, &content(0, Some(Kind::Photo))));
        // a later per-kind line overrides `all`
        s.apply(Op::Set(Kind::Messages, SetValue::Limit(10)));
        assert!(!try_accept_new(&mut s, &content(1, None)));
        s.apply(Op::Set(Kind::Text, SetValue::Limit(150)));
        assert!(try_accept_new(&mut s, &content(1, None)));
        assert!(!try_accept_new(&mut s, &content(0, Some(Kind::Photo))));
        s.apply(Op::AllClear);
        assert!(s.restrictions.is_empty());
        assert!(try_accept_new(&mut s, &content(0, Some(Kind::Photo))));
    }
}
