use jiff::civil::Date;

use crate::model::{Kind, MemberState, Restriction};

fn describe(restriction: Restriction, kind: Kind) -> String {
    match restriction {
        Restriction::Full => "blocked".to_string(),
        Restriction::Limit(max) if kind == Kind::Text => format!("max {max} chars"),
        Restriction::Limit(max) => format!("max {max} per day"),
    }
}

/// Feedback listing a Target's active Restrictions.
pub fn restrictions(label: &str, state: &MemberState) -> String {
    if state.restrictions.is_empty() {
        return format!("Restrictions for {label}: none");
    }
    let mut out = format!("Restrictions for {label}:");
    for (kind, restriction) in &state.restrictions {
        let description = describe(*restriction, *kind);
        out.push_str(&format!("\n- {}: {description}", kind.name()));
    }
    out
}

/// Feedback listing today's Usage for every Kind with a Limit.
pub fn usage(label: &str, state: &MemberState, today: Date) -> String {
    let usage_current = state.day == Some(today);
    let mut lines: Vec<String> = Vec::new();
    for (kind, restriction) in &state.restrictions {
        let Restriction::Limit(max) = restriction else {
            continue;
        };
        let line = if *kind == Kind::Text {
            format!("- {}: max {max} chars", kind.name())
        } else {
            let used = if usage_current {
                state.usage.get(kind).copied().unwrap_or(0)
            } else {
                0
            };
            format!("- {}: {used}/{max}", kind.name())
        };
        lines.push(line);
    }
    if lines.is_empty() {
        return format!("Usage today for {label}: none");
    }
    let mut out = format!("Usage today for {label}:");
    for line in lines {
        out.push('\n');
        out.push_str(&line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Op, SetValue};

    fn day(text: &str) -> Option<Date> {
        text.parse().ok()
    }

    #[test]
    fn feedback_lists_restrictions() {
        let mut state = MemberState::default();
        assert_eq!(restrictions("@bob", &state), "Restrictions for @bob: none");
        for op in [
            Op::Set(Kind::Photo, SetValue::Limit(5)),
            Op::Set(Kind::Text, SetValue::Limit(150)),
            Op::Set(Kind::Video, SetValue::Full),
        ] {
            state.apply(op);
        }
        let text = restrictions("@bob", &state);
        assert!(text.contains("- photo: max 5 per day"));
        assert!(text.contains("- text: max 150 chars"));
        assert!(text.contains("- video: blocked"));
    }

    #[test]
    fn usage_lists_limit_kinds() {
        let mut state = MemberState::default();
        let Some(today) = day("2026-12-21") else {
            return;
        };
        assert_eq!(usage("@bob", &state, today), "Usage today for @bob: none");
        for op in [
            Op::Set(Kind::Messages, SetValue::Limit(10)),
            Op::Set(Kind::Photo, SetValue::Limit(5)),
            Op::Set(Kind::Video, SetValue::Full),
            Op::Set(Kind::Text, SetValue::Limit(100)),
        ] {
            state.apply(op);
        }
        state.day = Some(today);
        state.usage.insert(Kind::Messages, 3);
        state.usage.insert(Kind::Photo, 2);
        let text = usage("@bob", &state, today);
        assert_eq!(
            text,
            "Usage today for @bob:\n- messages: 3/10\n- text: max 100 chars\n- photo: 2/5"
        );
        // stale day reads as zero usage
        let Some(tomorrow) = day("2026-12-22") else {
            return;
        };
        assert_eq!(
            usage("@bob", &state, tomorrow),
            "Usage today for @bob:\n- messages: 0/10\n- text: max 100 chars\n- photo: 0/5"
        );
    }
}
