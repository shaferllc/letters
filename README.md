# Letters

A small, native mail app for Gmail and iCloud on the Mac. Personal project, version 0.2.

- Several accounts, in one list or one at a time. Your own domain and work addresses work too, when Gmail
  or iCloud runs their mail.
- Setup that works out who runs an address and shows where to get its app password. It can take the
  addresses, not the passwords, from Spark.
- Conversations from your inboxes, kept on your Mac so they open at once and work offline.
- Everyone with mail in your inbox, most first. Pick one and archive the lot.
- **Always Archive** for a sender, per account, so their new mail skips the inbox while Letters is open.
  Right-click the account to stop.
- Undo for every archive. Letters has no way to delete mail or send it.
- Messages show as plain text, so tracking pictures never load.
- An MCP server, so Claude can list, read, archive and put back mail.

Replying, writing, pictures and folders other than the inbox aren't here yet. The arrow button opens a
conversation in Gmail for those, or iCloud Mail's inbox, since iCloud has no link to one conversation.

Built the way [Tables](https://github.com/taylorotwell/tables) is, in Rust with
[Rune](https://github.com/anomalyco/rune). No code is copied from Tables, which has no licence file.

## Build it

```bash
scripts/mac-app.sh          # makes dist/Letters.app
cargo test                  # runs against a pretend Gmail and iCloud
```

## Accounts

Each account needs an app password of its own, which setup walks through:

- **Gmail:** [App passwords](https://myaccount.google.com/apppasswords), with 2-Step Verification on. A
  company can turn these off for work accounts.
- **iCloud:** [Apple Account](https://account.apple.com), Sign-In and Security, App-Specific Passwords. An
  address at your own domain is tried as it is. If Apple refuses it, setup asks for the @icloud.com address on
  the same account. Changing your Apple
  Account password cancels these, so Letters will ask for a new one.

Passwords go in the Keychain. Mail is kept unencrypted in `~/Library/Application Support/app.letters`, in a
folder other users of the Mac can't open. Right-click an account to sign in again or remove it.

### How archiving works on iCloud

iCloud has no command for moving mail. Letters copies a message to Archive, and removes the one in the inbox
only once iCloud says exactly which messages it copied. If it doesn't say, the inbox is left alone.

## Keys

| Key | Does |
| --- | --- |
| J, K or arrows | Next, previous conversation |
| E or Delete | Archive |
| Z | Undo archive |
| U | Mark as unread |
| O | Open on the web |
| / | Search |

## Connect Claude

```bash
claude mcp add --scope user letters -- /Applications/Letters.app/Contents/MacOS/Letters mcp
```

## Where things are

| File | What it does |
| --- | --- |
| `src/imap.rs` | The connection to a mail server |
| `src/provider.rs` | What differs between Gmail and iCloud |
| `src/sync.rs` | Each account's background thread, which keeps both sides the same |
| `src/message.rs` | Reads messages and turns HTML into text |
| `src/store.rs` | The SQLite database |
| `src/app.rs` | State, and everything you can do |
| `src/setup.rs`, `src/welcome.rs` | Adding an account |
| `src/ui.rs`, `src/theme.rs` | The window |
| `src/agent.rs`, `src/mcp.rs` | What agents can do, and how they connect |
