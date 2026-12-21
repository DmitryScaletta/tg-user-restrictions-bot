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
- **Admin** — handle listed for that Group in `TG_GROUPS`, or the Group's own anonymous identity (a message from the Group itself)
- **Member** — non-admin user in a Group
- **Kind** — restricted category: `messages`, `text`, `photo`, `video`, `circles`, `audio`, `files`, `polls`, `stickers`, `gifs`, `voice`; `all` stands for every Kind at once (expanded, never stored)
- **Restriction** — per Member, per Kind: none | Limit N per day | fully restricted
- **Limit** — the positive N of a Restriction
- **Usage** — Member's accepted counts today, per Kind
- **Rejected** — message deleted for breaking a Restriction
- **Rollover** — daily reset of all Usage at 00:00 in the Group's timezone
- **Target** — Member a command applies to
- **Feedback** — bot's reply to an Admin command
- **Handle** — `@username` → Member id mapping
  - stored with the Member's Restrictions
  - cached in memory and loaded on startup
  - learned from messages
  - refreshed when the Member's state is saved

## Scope

- Only Groups are handled; channels, private chats and unlisted groups are ignored
- Only messages from Members are checked; Admins and bots are exempt
- Only listed Kinds are restricted; locations and contacts are ignored
- `circles` = video notes, `audio` = audio files, `files` = documents, `gifs` = animations
- The bot must be a Group admin able to delete messages and restrict Members

## Restriction rules

- Each Kind is independent: none, Limit N per day, or fully restricted
- `all` sets every Kind to fully restricted; `all off` clears every Kind; per-kind settings after `all` override it
- Every accepted message consumes one `messages` count, whatever its Kind
- Each media message counts as one item; a poll counts as one item
- Every message in an album is handled on its own (1 photo = 1 message)
- `text` applies to message text or caption; measured in chars including spaces and newlines
- A message passes only if every applicable Restriction allows it; otherwise it is Rejected
- A Rejected message consumes nothing at all
- Usage never decreases: edits and user-deleted messages do not refill it
- Edits are re-checked for text length only
- An edit that breaks a Restriction Rejects the message; edits never consume Usage

## Rollover

- Usage resets daily at 00:00 in the Group's timezone (default: server local timezone)
- Restrictions survive Rollover
- Rollover runs as a scheduled task, and on startup if one was missed while down
- Telegram permissions are re-synced with the persistent Restrictions on Rollover
- Assumes Admins are never restricted

## Telegram permissions

- A Kind allows no more when fully restricted, or when its Limit is reached (Usage used up)
- Such Kinds are mirrored to Telegram permissions, where one maps:
  - `messages` → cannot send messages
  - `photo`, `video`, `circles`, `audio`, `files`, `polls`, `voice` → their matching permission off
  - `stickers`, `gifs` → `can_send_other_messages` off only when neither allows more
- `text` and individual `stickers`/`gifs` have no Telegram permission — enforced by Rejection only
- Reaching a Limit re-syncs Telegram permissions right away; Rollover lifts it
- Lifting a Restriction re-grants the permissions the bot took

## Persistence

- Backend chosen by `STORAGE`: `redis://...` → Redis, anything else → JSON file path
- Same shape for both: key per Group + Member, small JSON value
- Value holds active Restrictions, Usage and the Member's last known Handle; unset Kinds are stripped
- JSON file: one file for all Groups and Members, rewritten on change
- On storage failure: log and let the message through — never Reject because of storage
- Redis failures are retried before giving up; file failures are not retried
- A Member without Restrictions is not stored
  - so new Members are only known once the bot sees their message (or via mention/reply)

## Admin commands

- Work only from Admins in a Group
- Assumes Admins never restrict other Admins; command messages skip Restriction checks
- Target: `@handle` (resolved via Handle; unknown → error Feedback, ask to reply instead), a mentioned user (`text_mention` entity), or reply to the Target's message (works for Members without handles)
- Prefix `/restrict-`; value `off` or `disable` clears that Restriction, a positive number sets the Limit, no value = fully restricted
- Feedback after every command that changes Restrictions: success or error, plus the Target's full Restriction list
- All bot responses are silent (no notification); the Target's `@handle` may be mentioned
- Commands documented in README.md

Commands:

- `/restrict-all [target] [off|disable]` — apply `all` to the Target
- `/restrict-<kind> [target] [limit]` — set one Restriction
- `/restrict-usage [target]` — show today's Usage for Kinds with a Limit as `used/limit` (e.g. `messages: 3/10`)
- Batch, one Kind per line:

  ```
  /restrict [target]
  <kind> [limit]
  ...
  ```

## Config

- See README.md
