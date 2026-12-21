use strum::IntoEnumIterator;

use crate::model::{Kind, MemberState, Restriction};

#[derive(Debug, Clone, Copy)]
pub enum SetValue {
    /// No value given: fully restricted.
    Full,
    /// `off` or `disable`: remove the restriction.
    Clear,
    /// A positive number: limit per day.
    Limit(u32),
}

#[derive(Debug, Clone, Copy)]
pub enum Op {
    /// `all`: every Kind fully restricted.
    AllFull,
    /// `all off` / `all disable`: clear every Restriction.
    AllClear,
    Set(Kind, SetValue),
}

#[derive(Debug)]
pub enum Action {
    Apply(Vec<Op>),
    Usage,
}

#[derive(Debug)]
pub struct Parsed {
    /// `@handle` target, without `@`, lowercase. None = target comes from the replied message.
    pub target: Option<String>,
    pub action: Action,
}

/// Removes the text span of a Telegram entity (positions are UTF-16 code units).
pub fn strip_utf16_span(text: &str, offset: usize, length: usize) -> String {
    let end = offset.saturating_add(length);
    let mut position = 0usize;
    let mut out = String::new();
    for ch in text.chars() {
        let next = position.saturating_add(ch.len_utf16());
        if !(position >= offset && next <= end) {
            out.push(ch);
        }
        position = next;
    }
    out
}

pub fn is_restrict_command(text: &str) -> bool {
    let Some(token) = text.split_whitespace().next() else {
        return false;
    };
    if !token.starts_with('/') {
        return false;
    }
    let name = token.strip_prefix('/').unwrap_or(token);
    let name = name.split('@').next().unwrap_or(name);
    name == "restrict" || name == "restrict-all" || name.starts_with("restrict-")
}

pub fn parse(text: &str) -> Result<Parsed, String> {
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let Some(header) = lines.next() else {
        return Err("empty command".to_string());
    };
    let mut tokens = header.split_whitespace();
    let Some(command_token) = tokens.next() else {
        return Err("empty command".to_string());
    };
    let command = strip_mention(command_token);
    let args: Vec<&str> = tokens.collect();

    let (target, action) = if command == "/restrict" {
        let (target, extra) = target_only(&args)?;
        if extra.is_some() {
            return Err("unexpected argument after /restrict".to_string());
        }
        let mut ops = Vec::new();
        for line in lines {
            let mut parts = line.split_whitespace();
            let Some(kind_name) = parts.next() else {
                continue;
            };
            let value_token = parts.next();
            if parts.next().is_some() {
                return Err(format!("too many arguments on line: {line}"));
            }
            let op = if kind_name.eq_ignore_ascii_case("all") {
                parse_all_value(value_token)?
            } else {
                let kind = parse_kind(kind_name)?;
                Op::Set(kind, parse_value(value_token)?)
            };
            ops.push(op);
        }
        if ops.is_empty() {
            return Err("no restrictions given".to_string());
        }
        (target, Action::Apply(ops))
    } else if command == "/restrict-all" {
        let (target, value_token) = target_and_value(&args)?;
        (target, Action::Apply(vec![parse_all_value(value_token)?]))
    } else if command == "/restrict-usage" {
        let (target, extra) = target_only(&args)?;
        if extra.is_some() {
            return Err("unexpected argument after /restrict-usage".to_string());
        }
        (target, Action::Usage)
    } else if let Some(kind_name) = command.strip_prefix("/restrict-") {
        let kind = parse_kind(kind_name)?;
        let (target, value_token) = target_and_value(&args)?;
        (
            target,
            Action::Apply(vec![Op::Set(kind, parse_value(value_token)?)]),
        )
    } else {
        return Err(format!("unknown command: {command}"));
    };

    Ok(Parsed { target, action })
}

fn strip_mention(token: &str) -> &str {
    token.split('@').next().unwrap_or(token)
}

fn parse_kind(name: &str) -> Result<Kind, String> {
    Kind::from_name(name).ok_or_else(|| {
        let kinds: Vec<&str> = Kind::iter().map(Kind::name).collect();
        format!("unknown kind: {name}. Kinds: {}", kinds.join(", "))
    })
}

fn parse_value(token: Option<&str>) -> Result<SetValue, String> {
    let Some(token) = token else {
        return Ok(SetValue::Full);
    };
    if is_clear(token) {
        return Ok(SetValue::Clear);
    }
    let number: u32 = token
        .parse()
        .map_err(|_err| format!("invalid value: {token} (expected a positive number, off or disable)"))?;
    if number == 0 {
        return Err("invalid value: 0 (expected a positive number, off or disable)".to_string());
    }
    Ok(SetValue::Limit(number))
}

fn parse_all_value(token: Option<&str>) -> Result<Op, String> {
    let Some(token) = token else {
        return Ok(Op::AllFull);
    };
    if is_clear(token) {
        return Ok(Op::AllClear);
    }
    if token.parse::<u32>().is_ok() {
        return Err("all can only be blocked or turned off".to_string());
    }
    Err(format!("invalid value: {token} (expected off or disable)"))
}

fn is_clear(token: &str) -> bool {
    token.eq_ignore_ascii_case("off") || token.eq_ignore_ascii_case("disable")
}

fn target_only<'a>(args: &[&'a str]) -> Result<(Option<String>, Option<&'a str>), String> {
    let mut iter = args.iter().copied();
    let first = iter.next();
    let mut target = None;
    let mut rest = first;
    if let Some(token) = first
        && let Some(name) = token.strip_prefix('@')
    {
        if name.is_empty() {
            return Err("empty target handle".to_string());
        }
        target = Some(name.to_ascii_lowercase());
        rest = iter.next();
    }
    if iter.next().is_some() {
        return Err("too many arguments".to_string());
    }
    Ok((target, rest))
}

fn target_and_value<'a>(args: &[&'a str]) -> Result<(Option<String>, Option<&'a str>), String> {
    let (target, value) = target_only(args)?;
    Ok((target, value))
}

pub fn apply(state: &mut MemberState, ops: &[Op]) {
    for op in ops {
        match op {
            Op::AllFull => {
                for kind in Kind::iter() {
                    state.restrictions.insert(kind, Restriction::Full);
                }
            }
            Op::AllClear => state.restrictions.clear(),
            Op::Set(kind, SetValue::Clear) => {
                state.restrictions.remove(kind);
            }
            Op::Set(kind, SetValue::Full) => {
                state.restrictions.insert(*kind, Restriction::Full);
            }
            Op::Set(kind, SetValue::Limit(max)) => {
                state.restrictions.insert(*kind, Restriction::Limit(*max));
            }
        }
    }
}

pub fn format_usage(state: &MemberState, label: &str, today: &str) -> String {
    let usage_current = state.day.as_deref() == Some(today);
    let mut lines: Vec<String> = Vec::new();
    for (kind, restriction) in &state.restrictions {
        let Restriction::Limit(max) = restriction else {
            continue;
        };
        if *kind == Kind::Text {
            continue;
        }
        let used = if usage_current {
            state.usage.get(kind).copied().unwrap_or(0)
        } else {
            0
        };
        lines.push(format!("- {}: {used}/{max}", kind.name()));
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

pub fn format_restrictions(state: &MemberState, label: &str) -> String {
    if state.restrictions.is_empty() {
        return format!("Restrictions for {label}: none");
    }
    let mut out = format!("Restrictions for {label}:");
    for (kind, restriction) in &state.restrictions {
        let description = match restriction {
            Restriction::Full => "blocked".to_string(),
            Restriction::Limit(max) if *kind == Kind::Text => format!("max {max} chars"),
            Restriction::Limit(max) => format!("max {max} per day"),
        };
        out.push_str(&format!("\n- {}: {description}", kind.name()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> Option<Parsed> {
        parse(text).ok()
    }

    fn error(text: &str) -> bool {
        parse(text).is_err()
    }

    fn ops(parsed: &Parsed) -> &[Op] {
        match &parsed.action {
            Action::Apply(ops) => ops,
            Action::Usage => &[],
        }
    }

    #[test]
    fn detects_commands() {
        assert!(is_restrict_command("/restrict-photo @bob 5"));
        assert!(is_restrict_command("/restrict-all"));
        assert!(is_restrict_command("/restrict@mybot\ntext 5"));
        assert!(!is_restrict_command("hello /restrict-text"));
        assert!(!is_restrict_command("/restrictions"));
    }

    #[test]
    fn single_line_kind_with_target_and_value() {
        let Some(p) = parsed("/restrict-photo @bob 5") else {
            return;
        };
        assert_eq!(p.target.as_deref(), Some("bob"));
        assert!(matches!(
            ops(&p),
            [Op::Set(Kind::Photo, SetValue::Limit(5))]
        ));
    }

    #[test]
    fn value_forms() {
        let Some(full) = parsed("/restrict-text") else { return; };
        assert!(matches!(ops(&full), [Op::Set(Kind::Text, SetValue::Full)]));

        assert!(error("/restrict-text 0"));

        let Some(off) = parsed("/restrict-audio off") else { return; };
        assert!(matches!(ops(&off), [Op::Set(Kind::Audio, SetValue::Clear)]));

        let Some(disable) = parsed("/restrict-photo disable") else { return; };
        assert!(matches!(ops(&disable), [Op::Set(Kind::Photo, SetValue::Clear)]));
    }

    #[test]
    fn restrict_all_forms() {
        let Some(block) = parsed("/restrict-all @bob") else { return; };
        assert_eq!(block.target.as_deref(), Some("bob"));
        assert!(matches!(ops(&block), [Op::AllFull]));

        let Some(clear) = parsed("/restrict-all off") else { return; };
        assert!(matches!(ops(&clear), [Op::AllClear]));

        assert!(error("/restrict-all 5"));
    }

    #[test]
    fn batch_multiline() {
        let Some(p) = parsed("/restrict @bob\nall\nmessages\nmessages 10\ntext 5\nphoto off\naudio disable") else {
            return;
        };
        assert_eq!(p.target.as_deref(), Some("bob"));
        assert_eq!(ops(&p).len(), 6);
        let mut state = MemberState::default();
        apply(&mut state, ops(&p));
        assert_eq!(state.restrictions.get(&Kind::Messages), Some(&Restriction::Limit(10)));
        assert_eq!(state.restrictions.get(&Kind::Text), Some(&Restriction::Limit(5)));
        assert_eq!(state.restrictions.get(&Kind::Photo), None);
        assert_eq!(state.restrictions.get(&Kind::Audio), None);
        assert_eq!(state.restrictions.get(&Kind::Video), Some(&Restriction::Full));
        assert_eq!(state.restrictions.get(&Kind::Stickers), Some(&Restriction::Full));
    }

    #[test]
    fn batch_all_off_clears_everything() {
        let Some(p) = parsed("/restrict\ntext 5\nall off\nphoto 2") else { return; };
        let mut state = MemberState::default();
        apply(&mut state, &[Op::Set(Kind::Text, SetValue::Limit(5))]);
        apply(&mut state, ops(&p));
        assert_eq!(state.restrictions.get(&Kind::Text), None);
        assert_eq!(state.restrictions.get(&Kind::Photo), Some(&Restriction::Limit(2)));
    }

    #[test]
    fn invalid_inputs() {
        assert!(error("/restrict"));
        assert!(error("/restrict unknown 5"));
        assert!(error("/restrict-text abc"));
        assert!(error("/restrict-text 5 extra"));
        assert!(error("/restrict all 5"));
        assert!(error("/other"));
    }

    #[test]
    fn feedback_lists_restrictions() {
        let mut state = MemberState::default();
        assert_eq!(format_restrictions(&state, "@bob"), "Restrictions for @bob: none");
        apply(
            &mut state,
            &[
                Op::Set(Kind::Photo, SetValue::Limit(5)),
                Op::Set(Kind::Text, SetValue::Limit(150)),
                Op::Set(Kind::Video, SetValue::Full),
            ],
        );
        let text = format_restrictions(&state, "@bob");
        assert!(text.contains("- photo: max 5 per day"));
        assert!(text.contains("- text: max 150 chars"));
        assert!(text.contains("- video: blocked"));
    }

    #[test]
    fn strips_mention_span_before_parsing() {
        let text = "/restrict-photo John Doe 5";
        let cleaned = strip_utf16_span(text, 16, 8);
        assert_eq!(cleaned, "/restrict-photo  5");
        let Some(p) = parsed(&cleaned) else { return; };
        assert_eq!(p.target, None);
        assert!(matches!(ops(&p), [Op::Set(Kind::Photo, SetValue::Limit(5))]));

        let batch = "/restrict John Doe\ntext 5";
        let cleaned = strip_utf16_span(batch, 10, 8);
        let Some(p) = parsed(&cleaned) else { return; };
        assert_eq!(p.target, None);
        assert!(matches!(ops(&p), [Op::Set(Kind::Text, SetValue::Limit(5))]));
    }

    #[test]
    fn parse_usage_command() {
        let Some(p) = parsed("/restrict-usage @bob") else { return; };
        assert_eq!(p.target.as_deref(), Some("bob"));
        assert!(matches!(p.action, Action::Usage));

        let Some(p) = parsed("/restrict-usage") else { return; };
        assert_eq!(p.target, None);
        assert!(matches!(p.action, Action::Usage));

        assert!(error("/restrict-usage @bob 5"));
    }

    #[test]
    fn usage_lists_limit_kinds_only() {
        let mut state = MemberState::default();
        assert_eq!(format_usage(&state, "@bob", "2026-12-21"), "Usage today for @bob: none");
        apply(
            &mut state,
            &[
                Op::Set(Kind::Messages, SetValue::Limit(10)),
                Op::Set(Kind::Photo, SetValue::Limit(5)),
                Op::Set(Kind::Video, SetValue::Full),
                Op::Set(Kind::Text, SetValue::Limit(100)),
            ],
        );
        state.day = Some("2026-12-21".to_string());
        state.usage.insert(Kind::Messages, 3);
        state.usage.insert(Kind::Photo, 2);
        let text = format_usage(&state, "@bob", "2026-12-21");
        assert_eq!(text, "Usage today for @bob:\n- messages: 3/10\n- photo: 2/5");
        // stale day reads as zero usage
        assert_eq!(
            format_usage(&state, "@bob", "2026-12-22"),
            "Usage today for @bob:\n- messages: 0/10\n- photo: 0/5"
        );
    }

    #[test]
    fn json_strips_unset_kinds() {
        let mut state = MemberState::default();
        apply(&mut state, &[Op::Set(Kind::Photo, SetValue::Limit(5))]);
        let json = serde_json::to_string(&state).unwrap_or_default();
        assert!(json.contains("\"photo\":{\"limit\":5}"));
        assert!(!json.contains("text"));
        assert!(!json.contains("messages"));
    }
}
