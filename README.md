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
   | `TG_GROUPS` | Groups to handle: one per line, `id;@admin,@admin;timezone`. Timezone is an IANA name (e.g. `Europe/Moscow`) and optional, defaulting to the server's local timezone |
   | `HTTPS_PROXY` | Optional proxy for Telegram API requests: `http://host:port` or `socks5://host:port` |
   | `RUST_LOG` | Optional log level: `info` (default), `debug`, `trace` |

### docker-compose.yml

```yaml
services:
  tg-user-restrictions-bot:
    image: ghcr.io/dmitryscaletta/tg-user-restrictions-bot:latest
    restart: unless-stopped
    environment:
      BOT_TOKEN: <token>
      STORAGE: /data.json # for Redis: redis://host:6379
      HTTPS_PROXY: ${HTTPS_PROXY:-}
      RUST_LOG: ${RUST_LOG:-info}
      TG_GROUPS: |
        -1001234567890;@alice,@bob;Europe/Moscow
    volumes:
      - ./data.json:/data.json
```

## Commands

Commands work from Admins in a Group. Commands that change restrictions reply with the Target's full restriction list. Bot responses are sent silently; the Target may be mentioned by `@handle`. Assumes Admins never restrict other Admins.

Target a Member by:

- **`@username`** — if the bot has seen the member's message
- **mention** the member in the command — works for members without a username, when the mention is sent as an inline mention
- **reply** to the member's message — works for members without a username (use this if the bot doesn't know the handle yet)

Value for these commands: no value = fully restricted, positive number = max per day (`chars-limit` = max chars for `text`), `off`/`disable` = clear.

| Command | What it does |
| --- | --- |
| `/restrict-all [target] [off\|disable]` | Fully restrict every kind; `off` clears every restriction |
| `/restrict-messages [target] [limit]` | Every message, whatever its kind |
| `/restrict-text [target] [chars-limit]` | Message text and captions, length in characters |
| `/restrict-photo [target] [limit]` | Photos |
| `/restrict-video [target] [limit]` | Videos |
| `/restrict-circles [target] [limit]` | Video notes |
| `/restrict-audio [target] [limit]` | Audio files |
| `/restrict-files [target] [limit]` | Documents |
| `/restrict-polls [target] [limit]` | Polls |
| `/restrict-stickers [target] [limit]` | Stickers |
| `/restrict-gifs [target] [limit]` | Animations |
| `/restrict-voice [target] [limit]` | Voice notes |
| `/restrict-usage [target]` | Today's usage for kinds with a daily limit:<br>`messages: 3/10`<br>`photo: 2/5`<br>Full blocks are not shown |
| `/restrict [target]` | Batch: several restrictions in one message (see below) |

Locations and contacts are not restricted.

### Batch

First line `/restrict [target]`, then one kind per line:

```
/restrict @bob
all
messages 10
text 150
photo 5
```

- `all` sets every kind to fully restricted; following lines override individual kinds.
- `all off` clears everything.
- Lines are applied in order; only the last state matters.

## Behaviour

- **Messages** — every allowed message consumes one message count; each media message counts as one item (1 photo = 1 message); a poll counts as one item
- **Rejection** — a message breaking any restriction is deleted and consumes nothing
- **Edits** — re-checked for text length only; an edit breaking a restriction deletes the message; edits never consume usage
- **No refill** — deleting messages or editing them down never returns usage
- **Daily reset** — usage resets at 00:00 in the group's timezone; restrictions themselves persist
- **Telegram permissions** — fully restricted kinds are also enforced through Telegram permissions (mute etc.) where Telegram supports it; lifted restrictions and the daily reset restore them. Assumes Admins are never restricted
