# Letters

A small, native mail app for Gmail and iCloud on the Mac. Personal project, version 0.7.

- Several accounts, in one list or one at a time. Your own domain and work addresses work too, when Gmail
  or iCloud runs their mail.
- **People first:** mail from people on top, then newsletters and alerts with each sender on one line.
- **Reply and write.** A message waits 10 seconds before it goes, so you can call it back.
- **Rules** that archive by sender, by words, or after some days, for one account.
- **Checklists** made from mail that comes in the same shape each time, such as a website's forms or alerts. Each
  message is an item with its details and links, and ticking it archives the mail.
- **Snooze** a conversation until a time. It stays in the inbox on your other devices.
- **Unsubscribe** from lists that offer it, and archive what they sent.
- **Invitations:** every change to an event in one place, with Accept, Maybe and Decline.
- **Search** your inbox at once, or all your mail on Gmail and iCloud.
- New mail as it arrives, with notifications for the senders you choose.
- **Brief:** Claude reads what's new and says who is waiting, what's coming up and what could go.
- An MCP server, so Claude can read, archive, snooze and leave drafts.
- Messages show as plain text, so tracking pictures never load. Nothing deletes mail.

Not here yet: attachments in what you send, forwarding, and pictures.

## What sends mail

Only you do. Send, the three answers to an invitation, and unsubscribing from a list that only takes mail
each send one message, after 10 seconds in which Z or Undo stops it. If Letters closes before then, the
message goes back to Drafts. Agents can leave drafts and have no way to send them. If the connection drops as
a message is handed over, Letters says it may have gone and doesn't try again by itself.

## The brief

It gives the last four days of your inbox to the Claude Code on this Mac, with every tool turned off, so all
that can come back is text. It counts toward your Claude usage, and only runs when you ask or turn on the
morning one.

## While it's closed

Rules can go on working with Letters closed. Turn it on under Rules. macOS then runs Letters for a moment
every 5 minutes, through `~/Library/LaunchAgents/app.letters.background.plist`.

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
| C | New message |
| R, A | Reply, reply all |
| Command-Return | Send |
| Command-click, Shift-click | Select one more, or everything in between |
| Shift-Up, Shift-Down, Command-A | Select from the keyboard |
| E or Delete | Archive |
| S | Snooze |
| Z | Call back a message, or undo an archive |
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
| `src/tidy.rs`, `src/rules.rs` | Rules, snoozing and unsubscribing |
| `src/lists.rs` | Checklists |
| `src/compose.rs`, `src/smtp.rs` | Writing and sending |
| `src/event.rs` | Invitations |
| `src/background.rs` | The run while Letters is closed |
| `src/brief.rs` | The brief |
| `src/ui.rs`, `src/pages.rs`, `src/theme.rs` | The window |
| `src/agent.rs`, `src/mcp.rs` | What agents can do, and how they connect |
