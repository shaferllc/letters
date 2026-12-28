# Letters

A small, native mail app for Gmail on the Mac. Personal project, version 0.1.

- Conversations from your inbox, kept on your Mac so it opens at once and works offline.
- Everyone with mail in your inbox, most first. Pick one and archive the lot.
- **Always Archive** for a sender, so their new mail skips the inbox while Letters is open.
- Undo for every archive. Letters has no way to delete mail or send it.
- Messages show as plain text, so tracking pictures never load.
- An MCP server, so Claude can list, read, archive and put back mail.

Replying, writing, pictures and folders other than the inbox aren't here yet. The arrow button opens a
conversation in Gmail for those.

Built the way [Tables](https://github.com/taylorotwell/tables) is, in Rust with
[Rune](https://github.com/anomalyco/rune). No code is copied from Tables, which has no licence file.

## Build it

```bash
scripts/mac-app.sh          # makes dist/Letters.app
cargo test                  # runs against a pretend Gmail
```

## Sign in

Letters needs a Google [app password](https://myaccount.google.com/apppasswords), which needs 2-Step
Verification on the account. The password goes in the Keychain. Mail is kept unencrypted in
`~/Library/Application Support`, in a folder other users of the Mac can't open.

## Keys

| Key | Does |
| --- | --- |
| J, K or arrows | Next, previous conversation |
| E or Delete | Archive |
| Z | Undo archive |
| U | Mark as unread |
| O | Open in Gmail |
| / | Search |

## Connect Claude

```bash
claude mcp add --scope user letters -- /Applications/Letters.app/Contents/MacOS/Letters mcp
```

## Where things are

| File | What it does |
| --- | --- |
| `src/imap.rs` | The connection to Gmail |
| `src/sync.rs` | The background thread that keeps both sides the same |
| `src/message.rs` | Reads messages and turns HTML into text |
| `src/store.rs` | The SQLite database |
| `src/app.rs` | State, and everything you can do |
| `src/ui.rs`, `src/theme.rs` | The window |
| `src/agent.rs`, `src/mcp.rs` | What agents can do, and how they connect |
