# tg-user-restrictions-bot

Telegram bot that restricts what Members can send in Groups: daily limits per content kind, or a full block.

## Setup

1. Create a bot with [@BotFather](https://t.me/BotFather).
2. Add the bot to your Group and make it an **admin** with rights to:
   - delete messages
   - restrict members
   - read messages (or disable privacy mode / make it admin so it sees all messages)
3. Choose storage: Redis, or just a JSON file path.
4. Set environment variables:

   | Variable | Description |
   | --- | --- |
   | `BOT_TOKEN` | Bot token from BotFather |
   | `STORAGE` | `redis://host:port` for Redis, or a file path (e.g. `./data.json`) for a simple JSON file |
   | `TIMEZONE` | IANA timezone for the daily reset, e.g. `Europe/Moscow`. Defaults to the server's local timezone |
   | `TG_GROUPS` | Groups to handle and their Admins: `id=@admin,@admin;id=@admin` |

   Example:

   ```
   TG_GROUPS="-1001234567890=@alice,@bob;-1009876543210=@carol"
   ```

   Only the listed Groups are handled. A Group's Admins are the handles listed for it **plus** Telegram group admins and the Group's own anonymous identity.

## Commands

Commands work from Admins in a Group and reply with the Target's full restriction list.

Target a Member by:

- **`@username`** — if the bot has seen the member before
- **reply** to the member's message — works for members without a username (use this if the bot doesn't know the handle yet)

### Single restriction

```
/restrict-<kind> [target] [value]
```

- **no value** — fully restricted (not allowed at all)
- **number** — allowed at most N times per day (`0` = unlimited)
- **`off` or `disable`** — remove the restriction

Example:

```
/restrict-photo @bob 5      # bob may send 5 photos per day
/restrict-text @bob 150     # bob's text and captions max 150 chars
/restrict-text @bob         # bob can't send text or captions at all
/restrict-text @bob off     # remove bob's text restriction
```

Or reply to bob's message:

```
/restrict-photo 5
```

### Fully restrict everything

```
/restrict-all [target] [off|disable]
```

- `/restrict-all @bob` — bob can do nothing
- `/restrict-all @bob off` — clear every restriction on bob

### Batch (several restrictions in one message)

First line `/restrict [target]`, then one kind per line:

```
/restrict @bob
messages 10
text off
photo 0
all
```

- `all` takes no value (fully restricted); `all off` clears everything
- Lines are applied in order; only the last state matters

## Kinds

| Kind | Covers |
| --- | --- |
| `messages` | every message, whatever its kind |
| `text` | message text and captions, length in characters |
| `photo` | photos |
| `video` | videos |
| `circles` | video notes |
| `audio` | audio files |
| `files` | documents |
| `polls` | polls |
| `stickers` | stickers |
| `gifs` | animations |
| `voice` | voice notes |
| `all` | everything above |

Locations and contacts are not restricted.

## Behaviour

- **Messages** — every allowed message consumes one message count; media count per item; a poll counts as one item
- **Rejection** — a message breaking any restriction is deleted and consumes nothing
- **Edits** — re-checked; an edit breaking a restriction deletes the message, an edit within limits consumes only what it added
- **No refill** — deleting messages or editing them down never returns usage
- **Daily reset** — usage resets at 00:00 in `TIMEZONE`; restrictions themselves persist
- **Telegram permissions** — fully restricted kinds are also enforced through Telegram permissions (mute etc.) where Telegram supports it; lifted restrictions and the daily reset restore them
