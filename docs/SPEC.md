<!-- Don't repeat logic in multiple places -->
<!-- Don't put concrete values that may change -->
<!-- Don't write a lot of technical details -->
<!-- Use list items, no long sentences -->

# SPEC

## Overview

- Telegram bot that restricts Members' actions in Groups
- **Top priority: deliberately simple, no overcomplication** — choose the simplest working design over abstractions
- Handles multiple Groups

## Glossary

- **Group** — chat listed in `TG_GROUPS`
- **Admin** — handle listed for that Group in `TG_GROUPS`, a Telegram group admin, or the Group's own anonymous identity (a message from the Group itself)
- **Member** — non-admin user in a Group
- **Kind** — restricted category: `messages`, `text`, `photo`, `video`, `circles`, `audio`, `files`, `polls`, `stickers`, `gifs`, `voice`; `all` is a special Kind covering everything
- **Restriction** — per Member, per Kind: none | Limit N per day | fully restricted
- **Limit** — the N of a Restriction; `0` means unlimited (same as none)
- **Usage** — Member's accepted counts today, per Kind
- **Rejected** — message deleted for breaking a Restriction
- **Rollover** — daily reset of all Usage at 00:00 in `TIMEZONE`
- **Target** — Member a command applies to
- **Feedback** — bot's reply to an Admin command
- **Handle** — cached `@username` → Member id mapping

## Scope

- Only Groups are handled; channels, private chats and unlisted groups are ignored
- Only messages from Members are checked; Admins and bots are exempt
- Only listed Kinds are restricted; locations and contacts are ignored
- `circles` = video notes, `audio` = audio files, `files` = documents, `gifs` = animations
- The bot must be a Group admin able to delete messages and restrict Members

## Restriction rules

- Each Kind is independent: none, Limit N per day, or fully restricted
- `all` fully restricted = Member can do nothing; limiting/clearing `all` limits/clears every Kind
- Every accepted message consumes one `messages` count, whatever its Kind
- Media consume per item; a poll counts as one item
- `text` applies to message text or caption; measured in chars including spaces and newlines
- A message passes only if every applicable Restriction allows it; otherwise it is Rejected
- A Rejected message consumes nothing at all
- Usage never decreases: edits and user-deleted messages do not refill it
- Edits are re-checked: a text change checks the new length, added media is counted
- An edit that breaks a Restriction Rejects the message and consumes nothing new; an edit within limits consumes only the delta

## Rollover

- Usage resets daily at 00:00 in `TIMEZONE` (default: server local timezone)
- Restrictions survive Rollover
- Rollover runs as a scheduled task, and on startup if one was missed while down
- Telegram permissions the bot took are re-granted on Rollover

## Telegram permissions

- Fully restricted Kinds are mirrored to Telegram permissions, where one maps:
  - `messages`, `all` → cannot send messages
  - `photo`, `video`, `circles`, `audio`, `files`, `polls`, `voice` → their matching permission off
  - `stickers`, `gifs` → `can_send_other_messages` off only when both are fully restricted
- `text`, Limits and individual `stickers`/`gifs` have no Telegram permission — enforced by Rejection only
- Lifting a Restriction re-grants the permissions the bot took

## Persistence

- Backend chosen by `STORAGE`: `redis://...` → Redis, anything else → JSON file path
- Same shape for both: key per Group + Member, small JSON value
- Value holds only active Restrictions and Usage; unset Kinds are stripped
- JSON file: one file for all Groups and Members, rewritten atomically on change
- On storage failure: log and let the message through — never Reject because of storage
- Redis failures are retried before giving up; file failures are not retried

## Admin commands

- Work only from Admins in a Group
- Target: `@handle` (resolved via Handle; unknown → error Feedback, ask to reply instead) or reply to the Target's message (works for Members without handles)
- Prefix `/restrict-`; value `off` or `disable` clears that Restriction, a number sets the Limit, no value = fully restricted
- Feedback after every command: success or error, plus the Target's full Restriction list
- Commands documented in README.md

Commands:

- `/restrict-all [target] [off|disable]` — fully restrict everything; `off` clears every Restriction
- `/restrict-<kind> [target] [value]` — set one Restriction
- Batch, one Kind per line:

  ```
  /restrict [target]
  <kind> [value]
  ...
  ```

  `all` takes no value: fully restricted; `all off` clears everything

## Config

- `BOT_TOKEN`
- `STORAGE` — `redis://...` for Redis, or a path for a JSON file
- `TIMEZONE` — IANA name; default server local timezone
- `TG_GROUPS` — `id=@admin,@admin;id=@admin`; keys are the only handled Groups, values are their Admins

## Crates

- teloxide
- tracing, tracing-subscriber
- thiserror
- serde, serde_json
- a Redis client
