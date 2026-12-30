# Letters

A small, native mail app for the Mac. It works with Gmail, iCloud, Proton and nearly any IMAP service, and your mail
stays on your Mac.

**[See every screen](https://claude.ai/artifact/X8gbcjtWr9KWxV66zVHV78)** · **[Download](https://github.com/shaferllc/letters/releases/latest)** · **[Ask for something](https://github.com/shaferllc/letters/issues/new)**

## Put it on a Mac

It takes a Mac with Apple silicon (M1 or later) and macOS 13 or later. There's no Windows, Linux or Intel version.

1. Download `Letters-….zip` from the [newest release](https://github.com/shaferllc/letters/releases/latest), and double-click it to unpack it.
2. Drag **Letters** to your **Applications** folder.
3. Open it. macOS says it can't check the app, because Apple hasn't notarized Letters yet. Close that message, and don't move the app to the Trash.
4. Open **System Settings**, then **Privacy & Security**. Scroll down to the line about Letters and press **Open Anyway**.
5. macOS asks once more. Press **Open**, with your Mac's password if it wants it. After this, Letters opens like any other app.
6. Add an account. Setup walks through each kind.

Only do this with a copy from the releases page above. If there's no Open Anyway button, try opening Letters once more and look
again. On a Mac that a company or school looks after, its administrator may have turned the button off, and that's theirs to change.

**Signing in to Google:** Google says it hasn't verified the app when you sign in through the browser. An app password, which setup
explains, avoids that.

**What works without anything else:** mail, search, sorting, rules and the calendar. The Claude features need
[Claude Code](https://claude.com/claude-code) signed in on that Mac, and Proton Mail needs Proton's Bridge app.

**A second Mac of your own:** do the same there and add your accounts again. Mail comes from your mail service. Passwords, rules, checklists
and settings stay on the Mac they were made on.

**Updates:** Letters looks for a new version every six hours and puts it in when you say so.

**Building it yourself:** see [Build it](#build-it). A copy you build doesn't get the warning.

A version that opens without the warning is on the [roadmap](ROADMAP.md).

## Ask for a change

Press the speech bubble at the bottom of the sidebar, on whichever screen you mean. It opens a GitHub issue for you to read and
send, with the screen's name and your versions of Letters and macOS. Nothing from your mail goes with it. Issues are public, so leave out
anything private.

## What it does

- Several accounts, in one list or one at a time. Your own domain and work addresses work too, when Gmail
  or iCloud runs their mail.
- **Today** opens first: who is waiting on you, bills and events coming up, what broke, what never got an answer and what is on its way. Ask Your Mail and the brief are on it too. With more than one account, pick one along the top for its own day and its own brief.
- **Slow to answer:** Today lists who asked something in the last two months and never heard back.
- **Offers that end** are archived the day after their last day.
- **Paste** a screenshot or copied files into a message, and go back to **earlier versions** of it with the hourglass.
- **Lock** with Touch ID or the Mac's password: when you've been away, at launch, or with ⌃⌘L.
- **Looks:** five of them with eight accent colors, light and dark, and movement you can turn down.
- **Only the message** (⇧⌘M) hides the sidebar and the list.
- **Roadmap** (Help menu) comes from `ROADMAP.md`, where each feature is marked done as it ships.
- **Delete and block** (⇧D) deletes what a sender has in the inbox and blocks them, and Undo takes both back.
- **Help and tutorials** (?) from `HELP.md`. Tests fail if a command or a key is missing from it.
- **Two-minute sweep:** one message at a time against a clock, or straight through what’s new.
- **Pictures:** mark them up with arrows, boxes, crop and a real cover-up, and put them in the text. Tables, to-dos and emoji too.
- **Writing help:** answer their questions one by one, templates with files, one message to several people with each getting their own, and a signature for one person.
- **Make Room** finds the largest mail by sender, cleans out old offers and lists with a preview first, and finds duplicates.
- **Your Week** looks back on what came, what’s never opened and which lists kept sending. Any category can arrive at set hours.
- **Piles:** Reply Later (Q), answered in one sitting, and Set Aside (D).
- **The wheel:** hold the mouse down on a message (or press W) and move toward what you want done.
- **Reading:** reader view (V), the week’s newsletters as one issue (⌃⌘R), clips, private notes (Y), your own names for conversations, and read aloud.
- **Summaries:** Sum Up (M) on a long conversation gives what it's about, what's settled and what's still open.
- **Pins:** full stop keeps a conversation on top, above any sorting or grouping, and nothing archives it by itself.
- **New senders wait** in New Senders and on Today until you let them in or block them. Codes, invitations, answers to you and anyone at a place you know come straight through. Nothing moves at the mail service, so other devices still show them. Settings, Junk and New Senders turns it off.
- **Before it goes,** Letters brings up a missing attachment, the wrong account, a misspelled name or a question left open. Pressing Send again sends it.
- **To Manifest** (B): a message becomes an item on the board its subject names, or where that sender's last one went. If neither is known, it asks.
- **Everything with one person** (I, or click a name): conversations, files, promises and events, with a private note that shows when they write.
- **Calendar:** a day, week or month of this Mac’s calendars. Type a line to add an event, drag to move it, join a meeting from the menu bar, and offer someone three times you’re free.
- **Claude, when asked:** a rule from a sentence, categories from a description, follow-up drafts, messages compared as a table, who does what in a long conversation, facts to draft by, and what each kind of use costs.
- **Developer:** errors gathered by where they broke, each app’s last 30 days, an alert opened in Claude Code in its project, pull requests with their changes and checks, a domain’s mail setup, webhooks on rules, message source, and a `letters` command for the terminal.
- **Profiles:** work, home and the like, each with its own accounts, sound and hours.
- **Any account:** Gmail, iCloud, Proton, Fastmail, Yahoo and nearly any IMAP service, with folders, labels, aliases, and copies in and out as MBOX.
- **Voice:** dictate a message or say what you want, turned into words on this Mac. Nothing said sends or deletes.
- **Reachable:** `letters://` links, email links from web pages, Spotlight, Raycast, Shortcuts, AppleScript and your own scripts.
- **Tune:** what your corrections add up to, changed only on a press.
- **Money and Home:** bills with what’s unusual, refunds owed, return windows, trials before they charge, packages, points, warranties, and papers for the house, the car and taxes.
- **Time:** events and invitations made from a message, your week beside your mail, trips put in order, reminders in Apple’s Reminders, focus hours, and three things picked for tomorrow.
- **Projects:** conversations, files, people and dates in one place, with each conversation at its own step, for quotes, job talks and other work. A conversation shows who joined and who was left off.
- **People:** groups with a view and a sound of their own, birthdays found in mail, who gets through quiet hours, and who’s been quiet. A pass phrase lets a stranger past Who Gets In.
- **Subscriptions** are read from receipts: what renews, about when, what it costs a year and what went up.
- **Categorize** (L, or the category under a sender's name): everything from a sender, or only one message. Your own categories are listed on the left and show archived mail too.
- **Your apps:** a dot for each app that alerts name, and what's down since when. Only senders that have said something came back count as monitors.
- **Daily digest:** chosen senders' mail comes together once a day, on Today.
- **Mute** (N): answers go to the archive unless they name you.
- **Quick Look** (Space) previews attachments with the Mac's own previewer. Files that could run aren't shown.
- **Look-alikes:** a familiar name from a new address, or a site that passes for one you know, gets a warning.
- **Reply from Today** under what someone wrote, with the same 10 seconds to call it back.
- **Alerts that fixed themselves** are put away: "X is back up" and the mail about X being down are archived together and ticked off their checklist. If it broke again since, the new alert stays.
- **Saved replies:** type / while writing. `{name}` becomes the first name of who it's to.
- **Promises:** after you send something like "I'll send it Friday", Letters offers to remind you that morning.
- **Receipts** are saved as PDFs in `~/Receipts` by year and month, with a CSV of vendor, date and amount for each year.
- **Privacy:** odd links explained before they open, a warning when someone’s bank details change, trackers counted by sender, an address for each company that shows who passed it on, and accounts hidden until Touch ID.
- **Links:** every link people have sent you, on one page.
- **Files:** every attachment in the mail kept here, searchable by name, sender and subject.
- **Clear the inbox** (P) goes through it a sender at a time: keep, archive, delete, unsubscribe, always archive, junk, or never ask again. Z goes back a step.
- **Tabs** for people, invites and everything else, which groups itself by category. Invitations that are over clear out a day later. Right-click a sender and choose Show In to move them.
- **Reply and write.** A message waits 10 seconds before it goes, so you can call it back.
- **Rules** that archive by sender, by words, or after some days, for one account.
- **Checklists make themselves** for errors, appointments, bills and forms, unless Settings says not to.
- **Checklists** made from mail that comes in the same shape each time, such as a website's forms or alerts. Each
  message is an item with its details and links, and ticking it archives the mail.
- **Snooze** a conversation until a time. It stays in the inbox on your other devices.
- **Unsubscribe** from lists that offer it, and archive what they sent.
- **Invitations:** every change to an event in one place, with Accept, Maybe and Decline.
- **Search** every year of mail kept here as you type, in plain words (“PDF from the roofer last spring”), with filters to click, searches to keep, and a search by meaning that runs on your Mac. ⌘⇧F asks your mail services too.
- New mail as it arrives, with notifications for people, errors, bills coming due and the senders you choose.
- **Swipes:** two fingers right to archive or mark, left to delete or snooze. A long swipe does the outer one.
- **Pictures of senders:** a company's logo, fetched once from its own website and kept, a photo from Contacts, or initials.
- **Clear** a whole tab, or everything from one sender, from the ⋯ beside the tabs.
- **Signatures** and **Send Later**.
- **Proton Mail** through Proton's Bridge app, which needs a paid plan.
- **Sign-in codes** are shown above the list and in the notification, ready to copy.
- **Copy** from any message, drawn ones too: drag across the words, double-click one, or right-click.
- **⌘K** finds any command, person or list.
- **Ask Your Mail:** Claude answers a question from the mail kept here, with the messages it came from.
- **Write With Claude:** a draft in your style from what you've typed, for you to change and send.
- **No Answer Yet:** says when nobody has answered something you sent.
- An MCP server, so Claude can read, archive, snooze and leave drafts.
- **Delete** moves mail to the trash on Gmail or iCloud, which empty it after about 30 days.
- **Headers** (H): who really sent a message, whether SPF, DKIM and DMARC passed, each server it came through and how long that took, and every header as it came.
- **Live server activity** (Command-Shift-L): what Letters is saying to each mail server, how long it took and what the server answered. It is kept in memory only, without passwords.
- **Corrections:** mail you bring back, junk it missed and categories you change are noted on this Mac, so the guesses can be improved.
- **Backups:** a copy each day of settings, rules, checklists and what the junk filter learned, kept two weeks. Mail and passwords are not in it.
- **Activity** lists everything archived, deleted or marked as junk, and who did it, with an undo for each.
- **Junk** shows each account's own junk folder. Mail Letters is sure about (8 points or more in `src/spam.rs`) and mail from senders you've called junk goes there by itself. What it only suspects waits in Maybe Junk with the reasons. Not Junk puts mail back and trusts its sender.
- **Categories** (Orders, Deliveries, Bills, Travel, Sign-ins, Systems, Social, Newsletters, Offers, Updates) fill themselves by rules on this Mac. Right-click to change a sender's. Each can be archived after a day, a week or a month. Deliveries, Social and Offers start at a week, the rest are kept.
- **Sign-in codes** are archived once copied.
- **The menu bar** shows how many conversations are unread, the newest of them, and the latest code. Closing the window leaves Letters running there.
- **Point and press**: with the mouse over a conversation in the list, E archives it, Delete deletes it, S snoozes it, U marks it, ! junks it and X picks it, without opening it.
- **Groups**: the button by the search box (or G) groups the list by sender, company, category, date or account, groups again inside each, leaves out headings for a single message, and sorts the groups and what's in them. Keys act on a whole group when pointing at its heading.
- **Settings** has a window of its own (Command-comma).
- **Pages** drawn as they were designed, with scripts off and pictures only when you ask.
- **Attachments** to open, save, send and forward.

## What sends mail

Only you do. Send, the three answers to an invitation, and unsubscribing from a list that only takes mail
each send one message, after 10 seconds in which Z or Undo stops it. If Letters closes before then, the
message goes back to Drafts. Agents can leave drafts and have no way to send or delete. If the connection drops as
a message is handed over, Letters says it may have gone and doesn't try again by itself.

## Pages

A separate helper draws a message with the Mac's own web engine and hands Letters a picture of it. Scripts,
forms and frames are taken out. Until you press Load Pictures nothing in the page can reach the internet, and
pictures too small to see, which only report that you looked, are always dropped.

## Claude

The brief, Ask Your Mail and Write With Claude all run the Claude Code on this Mac with every tool off, and only
when you ask. Each page says what it sends. The brief gives the last four days of one mailbox, or of them all, to the Claude Code on this Mac, with every tool turned off, so all
that can come back is text. It counts toward your Claude usage, and only runs when you ask or turn on the
morning one.

## While it's closed

Rules can go on working with Letters closed. Turn it on in Settings, under General. macOS then runs Letters for a moment
every 5 minutes, through `~/Library/LaunchAgents/app.letters.background.plist`.

Built the way [Tables](https://github.com/taylorotwell/tables) is, in Rust with
[Rune](https://github.com/anomalyco/rune). No code is copied from Tables, which has no licence file.

## Build it

```bash
scripts/mac-app.sh          # makes dist/Letters.app
cargo test                  # runs against a pretend Gmail and iCloud
```

## Releases

Add the version to `Cargo.toml` and `CHANGELOG.md`, commit, and run `scripts/release.sh`. It tests, builds, signs and puts
the app on GitHub. Letters looks there every six hours, checks the size, the checksum and the signature, and waits for you to
press Update and Reopen.

## Formatting, and what stays on this Mac

`src/md.rs` reads the marks in a message (a small part of Markdown) and makes the HTML half of it. A message
with none goes as plain text. The helper reads calendars (`LettersWeb day`) for the card beside an invitation,
and the words in attachments (`LettersWeb words`, with PDFKit and Vision) for searching. Only the words are
kept, in the `inside` table. ⌃⌥M opens the small window in `src/jot.rs` from any app.

## Who gets in

`src/gate.rs` keeps the allow and block lists (the `gate` table: an address, or `@` and a domain), and
`src/door.rs` works out whose mail waits. With the strict gate, which is the default, that's anyone not on the
allow list. It starts from who's in Sent (`Job::Wrote`) and learns from there. `src/deck.rs` draws the cards.

## AI activity

Every question Letters puts to Claude goes through `App::have_claude`, and every call from an agent through
`App::agent_asks` (`src/ai.rs`). Both write down what was asked, what about, and how it ended, and View, AI
Activity shows it. The last 1,000 are kept, on this Mac only, and their texts for 30 days.

## Accounts

A Google account can sign in through the browser, which is the only way for one whose company has
turned app passwords off. Google knows Letters by a desktop client in the Google Cloud project
`shafer-apps`. Its file is `google-client.json` in this folder, which git ignores and `scripts/mac-app.sh`
puts in the app. Without it, setup walks through making one and choosing the file. Letters asks for `https://mail.google.com/` and
nothing else, and keeps the client and the key in the Keychain (`src/google.rs`).

Otherwise each account needs an app password of its own, which setup walks through:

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
| Command-Shift-Return | Send later |
| Command-comma | Settings |
| M | Sum up the conversation |
| L | Categorize |
| N | Mute, or not |
| Space | Quick Look at the files |
| I | Everything with this person |
| B | Add to its board in Manifest |
| Full stop | Pin to the top, or not |
| T, P, H, G | Today, clear the inbox, headers, group by sender |
| Command-1 to 4 | People, invites, everything else, all |
| Command-K | Find anything |
| Command-click, Shift-click | Select one more, or everything in between |
| Shift-Up, Shift-Down, Command-A | Select from the keyboard |
| F | Forward |
| E | Archive |
| Delete | Move to the trash |
| S | Snooze |
| Z | Call back a message, or undo the last move |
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
| `src/provider.rs` | What differs between the mail services |
| `src/sync.rs` | Each account's background thread, which keeps both sides the same |
| `src/message.rs` | Reads messages and turns HTML into text |
| `src/store.rs` | The SQLite database |
| `src/app.rs` | State, and everything you can do |
| `src/setup.rs`, `src/welcome.rs` | Adding an account |
| `src/tidy.rs`, `src/rules.rs` | Rules, snoozing and unsubscribing |
| `src/lists.rs` | Checklists |
| `src/compose.rs`, `src/smtp.rs` | Writing and sending |
| `src/spam.rs`, `src/junk.rs` | The junk filter, and the junk folders |
| `src/sorts.rs` | Categories, and archiving by age |
| `src/prefs.rs`, `src/settings.rs` | What Settings keeps, and its window |
| `src/groups.rs`, `src/aim.rs` | Grouping and sorting the list, and keys on what's pointed at |
| `src/menubar.rs` | The menu bar item and Dock count |
| `src/today.rs`, `src/pass.rs`, `src/home.rs` | Today and clearing the inbox, and how they look |
| `src/closes.rs`, `src/promise.rs`, `src/snips.rs` | Alerts that fixed themselves, promises, saved replies |
| `src/receipts.rs`, `src/shelf.rs` | Receipts, and the list of files |
| `src/heads.rs`, `src/wire.rs` | Headers, and the live server activity |
| `src/misses.rs`, `src/backup.rs` | Corrections, and daily backups |
| `src/files.rs` | Attachments |
| `src/web.rs`, `helper/LettersWeb.swift` | Drawing pages |
| `src/event.rs` | Invitations |
| `src/background.rs` | The run while Letters is closed |
| `src/check.rs`, `src/door.rs`, `src/board.rs`, `src/person.rs`, `src/subs.rs` | Looking over a message, new senders, Manifest, people and subscriptions |
| `src/quiet.rs`, `src/health.rs`, `src/alike.rs`, `src/links.rs` | Muting and the digest, app status, look-alikes, links in text |
| `src/updates.rs`, `CHANGELOG.md` | New versions, and what changed |
| `src/brief.rs`, `src/claude.rs`, `src/gist.rs` | What Claude is asked, and how |
| `src/money.rs` | Bills and deliveries |
| `src/tabs.rs`, `src/slide.rs` | The tabs, and swipes |
| `src/invites.rs` | Which invitations are still to come |
| `src/notices.rs` | What gets a notification |
| `src/faces.rs` | Pictures of senders |
| `src/bridge.rs` | Finding Proton's Bridge app |
| `src/codes.rs` | Sign-in codes |
| `src/bar.rs` | The bar that finds anything |
| `src/ui.rs`, `src/pages.rs`, `src/theme.rs` | The window |
| `src/agent.rs`, `src/mcp.rs` | What agents can do, and how they connect |
