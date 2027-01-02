# Letters Help

What the Help page in Letters shows. `src/help.rs` reads it: `##` begins an area, `###` a topic, and a link alone on a line is a button for a command in `src/app.rs`. A test checks that every command, key, menu item and setting is in here.

## Start here

### What Letters is
Letters shows the mail in your Gmail, iCloud and Proton accounts in one window. The mail stays with those services. Letters keeps a copy on this Mac, so it opens at once and can be searched without the internet.
What you do in Letters happens at the service too: archive something here and it’s archived on your phone. A few things are only in Letters, and other apps don’t know about them: snoozing, categories, checklists, pins, muting, the daily digest and who gets in.

### Put Letters on another Mac

1. On the other Mac, download the newest Letters from github.com/shaferllc/letters/releases/latest, unpack it and drag it to Applications. It needs Apple silicon and macOS 13 or later.
2. Open it, and press **Open** when macOS asks whether you’re sure about an app from the internet.
3. Add your accounts. Passwords, rules, checklists and settings stay on the Mac they were made on.

### Around the window
- **On the left:** Today, and your inbox with each account under it. Then Pins, Drafts, Sent and Trash. Folders has the archive, junk and categories you made. Your checklists and tools come last. A number is how many are there. The small arrows shut a part or open it. Some lines only show when they have something in them, such as Snoozed and Maybe Junk.
- **In the middle:** the list of conversations, with a search box above it.
- **On the right:** the conversation you’re reading.
- **At the bottom left:** whether Letters is up to date. Press it for the live server activity, or the arrows beside it to check for mail. The sliders beside those open Settings (⌘,). Pulling the list down with two fingers and letting go checks too.
In a narrow window there’s room for the list or the message, so opening one covers the other. The arrow at the top left, or Esc, goes back to the list.

Today, Files, Who Gets In and a few others use the middle and the right together.
**Only the Message, or Everything** in the View menu (⌘⇧M) hides the left side and the list while you read or write. Press it again, or Esc, to bring them back.
[Show Me](inbox)

### Find anything
Press ⌘K and start typing. It finds commands you can use right now, categories, checklists, accounts, mail from someone, everything with a person, and lets you write to them. The last two lines search all your mail for what you typed, or put it to Claude as a question.
The arrows move through the lines, Return takes one and Esc closes it.

### Ask for a change
On any screen, press the speech bubble at the bottom left, or choose Suggest a Change to This Screen in the Help menu. In Settings it’s at the bottom left too. Say what you’d like in a few words, and press Continue on GitHub. It opens there for you to look over and send, which takes a free GitHub account. It has what you typed, the screen’s name, and which Letters and macOS you have, and nothing from your mail. Everyone can read these, so leave out anything private.

**Add a Picture of This Screen** takes a picture with gray bars over everything that isn’t Letters’ own: names, subjects, messages, addresses, amounts and pictures. Drag on it to put a red box around the part you mean, or choose **Cover More** to cover something else. Look it over before you go on. **Copy Picture and Continue** copies it and opens GitHub, where you press ⌘V to paste it.

### If Letters closes by itself
The next time it opens, it shows a short report: where in the app it happened and which versions you have, with nothing from your mail. Add what you were doing if you like, or press Cancel. Nothing is sent until you send it yourself on GitHub.

### Find help
Press ? when you aren’t typing, or use the Help menu. The box at the top looks through every topic. A tutorial is a small card over the real app that waits while you try each step. It never does anything to your mail by itself, and you can close it and pick it up again.
[Show Me](tutorials)

### With the keyboard or VoiceOver
Tab goes from one part of the window to the next: the left side, the search box, the tabs, the conversations, then the buttons over a message. The arrows move around inside a part, and Return or Space presses what has the ring around it. X opens the menu a right-click does. J, K and the other keys work without any of that.

VoiceOver hears each conversation as who it’s from, its subject, when it came and how it begins. It’s told when something is on, open or picked, and it reads out the notes that come and go at the bottom. The wheel is a picture, so with VoiceOver use X instead, or turn the wheel with the arrows and it says each one.

If macOS is set to Increase Contrast, in System Settings, Accessibility, Display, Letters uses its High Contrast look until you pick another in Settings, Look.

### Try things in a practice inbox

Made-up mail to archive, delete, block and answer without touching yours. Before you’ve added an account, choose Try It First With a Practice Inbox on the welcome screen. After that, it’s in the Help menu, and opens as a second Letters so your own mail goes on by itself. Nothing in it is sent, and it’s gone when you close it. What needs a real account or changes this Mac isn’t offered there.
[Show Me](tutorials)

## Accounts

### Add an account
Choose Add Account in the File menu (⌘⇧N), or the + beside Accounts. Type your address and press Continue. Letters works out who runs the mail, including for your own domain and work addresses.
It works with Gmail and Google Workspace, iCloud, Proton, Fastmail, Yahoo, AOL, Zoho and nearly any other service that speaks IMAP. It can’t read Outlook or Microsoft 365 yet, since Microsoft takes only its own sign-in. If it can’t tell who runs an address, it asks you to choose.
If the Spark app is on this Mac, Use my addresses from Spark lists the addresses it has. It never gives Letters a password.
[Try It](add-account)

### Gmail and Google Workspace in the browser
- Type your address and press Continue. Your browser opens at Google.
- Choose the same account there and allow Letters to use its mail. Letters never sees your password.
- If Google warns that it hasn’t verified the app, choose Advanced, then Go to Letters.
Google’s key is kept in your Mac’s Keychain. You can take it back in your Google Account at any time. Removing the account in Letters gives it back too.
If a copy of Letters doesn’t have what Google needs to know it, setup walks you through making it once.

### Gmail with an app password
On the Google page in setup, choose Use an app password.
- Turn on 2-Step Verification in your Google Account if it isn’t on.
- Open Google’s app passwords page from the button in setup. Name it Letters and choose Create.
- Google shows 16 letters once. Paste them into Letters yourself.
Your usual Google password won’t work here. A company can turn app passwords off for work accounts. Then sign in with the browser.

### iCloud and your own domain at iCloud
iCloud needs an app-specific password, which works only for Letters.
- Open your Apple Account page from the button in setup. Choose Sign-In and Security, then App-Specific Passwords.
- Make one named Letters, and paste it into Letters yourself.
For an address at your own domain, Letters tries that address first. If Apple refuses it, setup asks for the @icloud.com address on the same account. That’s only for signing in, and your mail still shows your own address.
Changing your Apple Account password cancels these passwords, so Letters asks for a new one.

### Proton
Proton keeps mail encrypted, so other apps read it through Proton Mail Bridge, Proton’s own app. It needs a paid Proton plan.
- Install Bridge, open it and sign in to it. Leave it running, or Letters can’t get your mail.
- In Bridge, choose your account, then Mailbox Details, and copy the password there. It isn’t your Proton password.
- Paste it into Letters yourself.
If Bridge joins your addresses, add the main one and mail to the others comes with it. The others are listed in Settings, Accounts, and you can write from any of them.

### Any other mail service
Letters finds the servers from your address. It knows the common services, and for others it looks at what the domain publishes, then at Mozilla’s public list, then for a server by the usual names. Only the domain is looked up, never your whole address. If nothing turns up, type the servers in: your service’s help pages have them, usually under IMAP. Change the Servers shows them any time.
Some services want a password made for apps, and Letters says so when it knows. Your password only goes over an encrypted connection to a server that proves its name, and it’s kept in your Mac’s Keychain.
[Try It](add-account)

### Many mailboxes in the sidebar
With more than five mailboxes, the ones with nothing new fold into one line under All Inboxes, such as 7 More. Press it to see them all, and Show Fewer to fold them again. One you’ve picked stays, and so does one that needs signing in.

### Folders and labels
All Folders, in the sidebar under Folders, shows each account’s folders, or Gmail’s labels, as they are on the server. Press one to see its newest 200 messages. Type a name and press Make It for a new one.
To move a conversation, right-click it, then Organize, Move to Folder. It leaves the inbox. Undo brings it back.
[Show Me](folders)

### Work, home and other profiles
In Settings, Accounts, type a name such as Work and press Add, then pick its accounts. The profiles show on top of the sidebar. Pick one and the inbox, Today, search and the counts are only about its accounts, and new messages go from one of them. ⌘⇧U goes to the next.
Each can have its own sound and hours. Outside its hours it doesn’t notify, except for people you marked as important and sign-in codes. Mail still comes, and rules still work, whichever profile you’re in.
[Show Me](settings-accounts)

### Move mail to another account
Right-click a conversation, then Organize, Move to Another Account. Letters puts each message in the other inbox first, and only then moves the one here to the trash. Undo brings back the one here and leaves the copy there.
[Show Me](folders)

### Keep old mail on this Mac
Letters keeps mail as it comes. In Settings, Privacy, Old mail to keep here can go back a year, three, five, or all the way, so you can search and read it without a connection. It’s read a little at a time, newest first, and picks up where it stopped. Nothing on the server changes.
Use at most sets the room it may take. Past that, how the oldest archived messages were laid out goes. Their text stays, and the rest comes back when you open one.
[Show Me](settings-privacy)

### Send from another address
In Settings, Accounts, list other addresses you send from. They show beside From when you write, and answers go from the one the message came to. With Gmail, add the address in Gmail’s own settings first, or Gmail puts your main one in its place.
[Show Me](settings-accounts)

### Say you’re away
Right-click an account and choose Away Message on the Web. It opens the page where your mail service sets one. The service has to send it, since Letters can’t while this Mac is asleep.

### Take a copy, or add old mail
In Settings, Accounts, Export copies everything in an account to MBOX files, one for each folder, which most mail apps can read. Junk and the trash are left out. New mail keeps coming while it works. It only reads, and a large account can take a while.
Import puts an MBOX file into the account, in a folder named Imported, after saying how many messages it holds. In Apple Mail, choose Mailbox, then Export Mailbox, to make one.
[Show Me](settings-accounts)

### More than one account
All Inboxes shows them together. Press an account on the left to see only that one. Each has a color, beside its name and on its mail. Right-click it and choose Color to change it. Today has a button for each along the top.
Right-click an account, or All Inboxes, for its Today and brief, clearing it, marking it all read, its junk and checking for mail. An account’s own menu also has New Message From Here, Copy Address, opening it on the web, Account Settings, Sign In Again and Remove Account.

### Sign in again, or remove an account
A red dot beside an account means its password stopped working. Press Sign in again at the bottom left, or right-click the account.
Remove Account takes away the copy of its mail on this Mac and its password. The mail itself stays with the service. If something you did hasn’t reached the service yet, the menu says how many changes would be lost.
[Show Me](settings-accounts)

## Read

### The tabs
- **People** (⌘1) is mail a person wrote.
- **Invites** (⌘2) is calendar invitations.
- **Other** (⌘3) is what companies, lists and programs send, in sections by category.
- **All** (⌘4) is all of it, in sections.
If someone is in the wrong tab, right-click their mail, choose From, then Show In. Settings, Junk and New Senders lists the ones you moved.
The ⋯ beside the tabs, or a right-click on one, archives, deletes or marks read everything in it, or everything in it from one sender.
[Show Me](tab-people)

### Tabs of your own
Make up to four tabs beside People, Invites, Other and All.
- **From a search:** search for something, then press As a Tab under the box. The tab shows what’s in your inbox that matches, such as from:priya or has:attachment.
- **From categories:** pick some on the map, press Keep… and choose As a Tab.

Type a name for it and press Return. Right-click it to rename it, remove it, or turn it into a button on the map. Settings, Menus and Sidebar puts tabs in another order.
[Show Me](tab-all)

### Sections in the inbox
Mail is sorted as it comes in. Each kind has its own section and color: people first, then invitations, your own categories, sign-ins, bills, orders, deliveries, travel, systems, updates, social, newsletters and offers. The stripe beside a message is its section’s color.
A section shows a few lines, and a button for the rest. A sender with several is one line: press it to open it. Social, Newsletters and Offers begin shut, with who’s in them beside the name.
Press a heading to fold it, and it stays that way. Point at one and press E to archive all of it, or Delete to delete it.
If something is in the wrong section, press L on it and choose where that sender belongs.
To have one list again, press the button beside the search box and choose Group By, Nothing. Sections by Kind brings them back. Settings, General has the tab to begin on.
[Show Me](tab-all)

### The map of categories
Over Other and All is a strip with a color for each category, longer where there’s more mail, and a chip with each one’s name and count. Press a chip to see only that category, and press more to add them. Press the strip for just one. Unread shows only what you haven’t read, and works with the rest. Show All, or Esc, brings everything back.
What you pick is remembered for each mailbox and tab. Settings, Look can turn that off, or hide the map.
- **Move a sender:** drag a message onto a chip, and mail from its sender goes there from now on. ⌘Z puts it back.
- **Color and Picture:** right-click a chip to choose its own, which then shows everywhere. You can also mark all of a category read, archive it or delete it from there.
- **Keep…** shows when something is picked. It makes a button here for the same categories, or a tab.
[Show Me](tab-all)

### What’s on a message in the list
Messages show what they’re about, and most of it can be pressed without opening them:
- **A sign-in code** copies. It’s there for ten minutes, while it might still work.
- **A bill** shows what it comes to and when it’s due. Paid takes it off.
- **A package** shows how far it’s come, and opens the carrier’s page when there’s a number.
- **An event** opens your calendar on its day.
- **A file** opens. One that could run a program is saved instead.
- **A price that moved** shows which way and how much, and lists every alert from that sender.
- **What’s down, what’s off and what it cost** show too, with nothing to press.

Point at someone’s picture and it turns into a box to tick. Press it to pick that message, and Shift-press another to pick everything between.
Nothing in Junk can be pressed this way, since it could be a trap. To turn all of it off, go to Settings, Reading, Show what mail is about.
[Show Me](tab-all)

### The pictures on empty screens
Where there’s nothing to show, such as before you pick a message, there’s a picture that floats and leans toward your mouse. Press it for a tip about Letters, and again for the next one.
It comes to rest after about a minute and moves again when you point at it. To keep everything still, go to Settings, Look and turn motion off, or turn on Reduce Motion on your Mac.

### Read a conversation
Press one in the list, or use J and K or the arrows. Opening it marks it read, unless you turn that off in Settings.
In a conversation of three or more messages, the ones you’ve read shrink to a line. Press a line to open it. A rule marks where the new ones start, and text that only repeats an earlier message is put away.
The buttons along the top are Reply, All, Forward, Archive, Delete, Block, Snooze, Unread and Web. Their names go when there isn’t room, and show when you point at one. With nothing open in the inbox, that side shows what’s up next: your next event, what’s due, and who’s waiting on you. Sum Up and Unsubscribe show when they fit. The ⋯ has more for that sender.

### Formatting and pictures
Newsletters, receipts and notices are shown as they were designed. Mail from people is plain text. Show Formatting and Show as Text switch between the two. When Letters is dark, designed mail is darkened too and its pictures stay close to their own colors. Original Colors above a message shows it as it came, and Darken designed mail in Settings, Reading turns that off for all of it.
Pictures aren’t loaded, because loading one tells the sender you looked. Press Load Pictures for one message, or turn them on for all in Settings, Privacy. Pictures too small to see are always taken out, and so are scripts and forms. Junk and suspected junk never load any.
[Show Me](settings-reading)

### Reader view
V, or Reader View above a long newsletter, shows a message as clean text: no pictures, buttons or footers, in a serif face you can change in Settings, Reading. It says about how many minutes it takes. Press it again to go back.

### Feeds: sites you follow
Feeds, under Tools in the sidebar, brings new stories from the sites you like, in order, with nothing choosing for you. Letters asks each site itself about once an hour while it’s open. There’s no account and no service in between.
- **Follow a site:** press the plus, type its address and press Follow. Letters finds the feed. YouTube channels work too. Reddit turns away most readers.
- **Search for sites:** type a subject there instead, like astronomy, and press Search, or press one of the subjects. Feedly’s public list answers. It’s sent only the words you typed, and there’s no account. Ones that have gone quiet are left out.
- **Ask Claude:** suggests sites on what you typed. With nothing typed, it suggests more like the ones you follow. It’s sent the subject and the names of the sites you follow. Letters then opens each site, looks it up on Feedly’s list if it doesn’t say where its feed is, and shows only those with a working one. It counts toward your usage, so it only happens when you press it.
- **Bring your list from another reader:** press Bring In a List and choose the OPML file it exports. In NetNewsWire that’s File, Export Subscriptions.
- **Read:** J and K go down and up, S saves a story, U marks it unread, O opens it on the web, and Shift A marks everything listed as read.
- **Get the Whole Story:** some feeds have only the first lines. This, or V, fetches the story’s page and keeps the main part.
- **One site or folder:** press the name at the top of the list.
- **Skip stories with a word:** right-click a story and choose Skip Stories With, or type words under the plus. They count as read and aren’t listed, unless you saved them. Press a word there to stop.
- **Send in a Chat:** right-click a story to pass it on in Messages, Telegram or another chat app on this Mac. You pick who it goes to there.
Pictures in stories load by themselves, because you chose the site. Turn that off with Pictures under the plus. Trackers are taken out either way.
[Show Me](feeds)

### This week’s reading
This Week’s Reading, in the Go menu (⌃⌘R), lays out the newsletters from the last seven days as one issue, whether they’re in your inbox or archived. The longest one you haven’t read leads. Press a story to read it as clean text. It shows mail in the Newsletters category, so if one is missing, give it that category. Ones with only a line or two are left out.
[Show Me](issue)

### Read several on one page
Pick several conversations and press Read Together. They show one after another, oldest first, as clean text. Press a heading to open that one. Read It All on One Page, in This Week’s Reading, does the same for the whole issue. Either way they’re marked as read, if Letters marks what you open.

### Two conversations side by side
Pick two, right-click and choose Open Side by Side. Or open one, right-click another and choose Open Beside the Other. The list steps aside while they’re up. R answers the one on the left, and Answer This One swaps them. Close or Esc puts the list back.

### See a long conversation at a glance
With five messages or more, a line of faces sits under the subject: who wrote, in order, and how many days passed in between. Press a face to go to that message.

### Translate a message
Translate shows above a message that isn’t in English. For any other, use Translate, or Go Back in the Conversation menu. The words are put into your Mac’s language by macOS itself, on this Mac, and don’t leave it. Show Original goes back. If it says a language isn’t on this Mac, add it in System Settings, Language & Region, Translation Languages. It needs macOS 26 or later.

### Make several conversations one
Pick the ones that belong together, right-click and choose Make These One Conversation. They need to be in the same account. New replies to any of them join it. It only changes how Letters shows them, not your account. Right-click it and choose Separate These Again to undo it.

### Copy a table into a spreadsheet
Copy Table for a Spreadsheet, in the Conversation menu, copies the biggest table in the open conversation. Paste it into Numbers, Excel or Google Sheets and each value gets its own cell. It’s only there when the message has a table.

### Read a message aloud
Read Aloud, or Stop, in the Conversation menu, reads the open message in the Mac’s own voice. Choose it again to stop. It stops when you open another conversation. The words don’t leave this Mac.

### Notes to yourself
Y, or Note to Yourself in the Conversation menu, adds a note at the top of a conversation. Only you see it. It’s kept on this Mac and isn’t sent with anything. Press the note to change it. Save it empty to remove it.

### Call a conversation something else
Call It Something Else, in the Conversation menu, gives a conversation your own name in Letters. Its real subject stays, and answers use that. Save it empty to go back to the subject.

### Clips
Select words in a message, right-click them and choose Keep This Clip. Clips, in the Go menu, lists what you’ve kept, with Copy, Open Message and Remove for each. A clip stays even if its message is deleted.
[Show Me](clips)

### Copy text and follow links
Drag across words to select them, double-click a word, or press three times for a paragraph. ⌘C copies. Right-click for Copy, Copy Whole Message, Copy Link and Open Link.
Pointing at a link in a designed message shows where it goes before you press it.

### Open files that came with a message
Press a file for Quick Look, Open, Save to Downloads, or Save All to Downloads when there are several. Space (⌘Y) previews what’s attached to the open conversation, and closes the preview again.
Files that could run a program aren’t opened or previewed. You can only save them.

### All your files in one place
Files and Links, on the left, lists what’s attached to the mail kept on this Mac. Search by name, sender or subject, or show only PDFs, pictures or documents. Look Through All My Mail searches your mail services for older ones.
[Show Me](files)

### Everything with one person
Press someone’s name in a message, or I, for every conversation, file, promise and event with them. The same page can write to them, show their mail in the inbox, notify you about them, or look through all your mail for more.

### Details about a message
Press Details beside the time, or ⇧I, for everything about a message in plain words:
- **Who:** the real address, where answers go, which service carried it, and who else got it.
- **Is it really them?** Whether the checks passed, and whether it was encrypted on the way.
- **When:** when it was written and came, and how long it took.
- **Where Letters put it:** its tab and category, and why.
- **What’s in it:** how long it is, its files, trackers, and the sites its links go to.
- **How much they write:** how many, since when, and how many you’ve opened.

Some of it is in the headers, which Letters gets from your mail service the first time. A passed check says where a message came from, not whether to trust them. In the ⌘K box it’s **Details About This Message**.

### Who really sent a message
Press H to see its headers: who sent it, whether the SPF, DKIM and DMARC checks passed, each server it came through and how long that took. Press it again to close them.
Letters warns you when a familiar name writes from a new address, or a site’s name could pass for one that writes to you often. If you know it’s them, press It’s Really Them.

### Invitations
The newest version of an event is on top, with Accept, Maybe and Decline when it asks for an answer. Your answer is mail to the organizer, and waits like any message so you can call it back. Add to Calendar opens it in your calendar app.
Show my calendar for that day puts what else is on beside it, and says what it runs into. macOS asks you first, and it stays on this Mac.
Invitations are archived a day after the event, and cancelled ones once you’ve read them.
[Show Me](tab-invites)

### Sign-in codes
A code that just came is above the list and in the notification. Press either to copy it, or use ⌘⇧C. Its email is archived once you copy it. Settings, Tidying can keep it, or archive old ones after a day.
Codes come straight in, even from someone new.

### Open a message on the web
O opens it at Gmail. For iCloud and Proton it opens your mail there, since they can’t be sent to one message.

### Links that aren’t what they say
When a link goes somewhere other than it says, to a site easily taken for one you know, to a bare number, or through a shortener, Letters says so before anything opens. Open Anyway goes there, and Always Open stops asking about that site. For a shortened link, Where Does It Go? asks only the shortener. Most newsletters send links through a company that counts presses, and Letters doesn’t warn about those. It’s worked out on this Mac. Settings, Privacy turns it off.
[Show Me](settings-privacy)

### When someone’s bank details change
If someone you’ve dealt with says to pay a new account, or gives a different one than before, Letters says to call them first. Use a number you already had, not one in the message. I Called, It’s Right takes the warning off. It reads account numbers only on this Mac, and it can miss some, so call about any change you notice yourself.

### What the sender finds out
Nothing, when you open a message. Letters was tried with 46 ways a message can report back, among them pictures, fonts, styles, video, frames, scripts and looking up a link’s address early. None got out. It also never answers a request for a read receipt.
Loading the pictures in a message does tell its sender, so that only happens when you ask. Following a link does too.
To try it yourself, emailprivacytester.com sends you a message with such tricks and shows which ones worked. Open the message in Letters, and leave its pictures off.

### Trackers
Privacy, on the left, counts the trackers Letters has taken out, by sender. A tracker is a picture too small to see that tells the sender when you opened their message. They’re taken out even when you load pictures.
[Show Me](privacy)

### Breaches at companies you use
Privacy, under Breaches, gets the public list of known breaches from Have I Been Pwned and compares it, on this Mac, with who writes to you. Nothing about you is sent. Each one says when it was and what was lost. Change your password there, then press Done. After the first time Letters looks again each week and tells you about a new one. Stop Checking ends that.
A company being on it doesn’t mean your details were lost. **Look Up an Address There** opens their website, which can say so for an address you type.
[Show Me](breaches)

### An address for each company
In Privacy, Company Addresses, type who it’s for and press Make and Copy. Mail to that address comes to your own inbox. If someone else writes to it, Letters says who passed it on. Turn Off sends its mail to Junk from then on. Addresses with a plus that you made before are listed too. Gmail, iCloud, Proton and Fastmail deliver them. A few websites won’t take the plus.
[Show Me](company-addresses)

### Hide an account
Right-click an account and choose Hide Until Touch ID. It leaves the sidebar, Today, search, notifications, the menu bar, Spotlight, and whatever Claude and agents can see. Its mail still comes and its rules still run. Show Hidden Accounts, or Hide Them, in the View menu, brings it back after Touch ID or your Mac’s password. It’s hidden again when Letters locks or quits, or has been in the background for five minutes. To stop, show it, right-click it and choose Stop Hiding This Account. Its mail is still in Letters’ own folder on this Mac, so this keeps it from someone looking over your shoulder, not from someone who can open your files.

### Cards over messages
Some mail says one thing in a lot of words. Letters finds that one thing and draws it over the message. The message is still below, whole.
- **Deliveries:** how far along it is, the day it comes, and a map of the city it’s going to. Track opens the carrier’s own page. Copy Number copies the tracking number.
- **Bills:** what it comes to, when it’s due, and what the ones before came to. Mark as Paid and Remind Me the Day Before are there too.
- **Orders, offers and trips:** the total, the code to copy, or the next flight and its confirmation number.
- **Alerts:** whether it’s up or down, how long it was out, and the last 30 days.
- **Newsletters:** how long it takes to read, and its stories.
All of it comes from the mail you have. Carriers aren’t asked, so a delivery moves along when they write to you. - **Everything Else:** about 200 subjects, from a dentist visit to a lost bid, and what happened to each: confirmed, moved, cancelled, approved, due. Together that’s thousands of headers, each with its own picture, color and movement, and the day, place, amount and number when the message has them.
Mail from people has no card, and neither does a message that looks like a trick. When Letters isn’t sure what a message is about, it shows none. One about a bank, a password or taxes needs someone who’s written to you before, and never has a link.
The ⋯ on a card turns that kind off.
[Show Me](settings-reading)

### Write a card of your own
Any category can have your own card in place of the usual one. Open Settings, Categories and press Card… beside it. To make a category first, type a name under A Category of Your Own and press New Category. Words under Mail That Goes in It, such as school.org or lunch menu, put mail there by itself.
Press one of the starters, such as Count Down or Over Time, and it’s drawn on a real message as you type. The arrows go through your other mail in that category. A mistake says what’s wrong and on which line. Save keeps it, and Remove goes back to the usual card.
With AI turned on, say what you’d like and press Write It for Me. Claude sees your words, the script and the one message on the page. That counts toward your usage. Nothing is kept until you save.
A script is JavaScript with one function, card(mail). It gives back what to draw, or null for no card.
- **What it gets:** mail.subject, mail.from, mail.address, mail.text, mail.when, mail.links, mail.money with the amounts in it, and mail.before with up to 12 earlier messages from the same sender. mail.find finds words by a pattern, and days turns a date into “in 3 days”.
- **What it can draw:** title, about, note, icon or an emoji, color, to for a second color, day, progress, steps with at, chart, facts, list and buttons.
- **How it moves:** motion can be sway, bob, pulse, spin or confetti. scene has shapes you place and move yourself. The starter A Scene shows how.
It runs on this Mac with no internet and none of your files, and is stopped after two seconds. Its buttons can copy words, or open a link that’s in the message, and nowhere else. Save File and Open File share one.
[Show Me](settings-sorting)

### The Postal Service’s Daily Digest
If you’ve signed up for Informed Delivery, its morning message opens as one picture: how many letters are coming, and each one large enough to read. Point at one and it lifts. The pictures come inside the message, so nothing is fetched.
[Show Me](settings-reading)

## Clear the inbox

### Archive, delete and undo
E archives: the message leaves the inbox and stays findable. Delete moves it to the trash at your mail service. Gmail and iCloud empty theirs after about 30 days.
Activity, in the Go menu, lists everything archived, deleted or marked as junk, by you, a rule, an agent or Letters itself. Each line has an Undo.
Undo Today…, at the top of Activity, takes back everything you did since midnight, or everything anyone did, rules too. It goes as far back as the list does, which is the last 200 moves.
[Show Me](activity)

### Clear it a sender at a time
Clear the Inbox (P or ⌘⇧P) goes through whoever has the most mail first and leaves people for last. Choose for all their mail at once:
- **K** keeps it. The right arrow and Space do too.
- **E** archives it.
- **D** deletes it.
- **U** unsubscribes, and deletes what’s here.
- **A** archives it, now and from now on.
- **!** sends it to junk, now and from now on.
- **N** keeps it, and doesn’t ask about them again.
- **Return** opens the newest to read.
Z or the left arrow goes back a step. Esc stops.
[Try It](pass)

### Keys on what you point at
Rest the mouse on a message in the list and a few small buttons show. A quick press anywhere on a message always opens it, even on a label such as a date or a bill. Point at one and its name and key come up right away. Press it, or the key. A list that can be unsubscribed from has Unsubscribe too, and in Junk there’s Not Junk. Settings, Look has **On a message you point at**, to have words instead of icons, or nothing. Which buttons there are is in Settings, Menus and Sidebar. The ⋯ at the end has everything a right-click does. Right-click one of the buttons and choose Change These Buttons to pick which there are.
Hold the mouse over a conversation in the list, without opening it, and press a key: E archives, Delete deletes, ⇧D deletes and blocks, S snoozes, U marks read or unread, ! is junk, X picks it, full stop pins it. R, A, F, B, I, N and O work too. Over a group’s heading, the keys that can act on everything in the group.
Settings, Reading can turn this off, so keys act on the open conversation.

### Swipe
With two fingers on a trackpad, move across a conversation in the list. To the right shows archive and read or unread. To the left shows delete and snooze. A long swipe does the outer one, and its icon grows when letting go will do it. Settings, Reading changes what a long swipe does. Swiping doesn’t work in Junk or with a mouse wheel.
[Show Me](settings-reading)

### Pick several
⌘-press adds one, and ⇧-press picks everything from the message that’s open to the one you press. Anywhere on the message will do: its buttons step aside while you hold the key. What’s picked gathers into a stack on the right. ⇧ with the up or down arrow grows it, and ⌘A picks everything listed. Then archive, delete, snooze, mark or junk them together. Esc lets go.

### The wheel
Hold the mouse down on a conversation in the list. Eight things circle the pointer: Reply, Snooze, Archive, Pin, More, Delete and Block, Delete, and Read or Unread. Move toward one and let go. It’s the direction that counts, so there’s nothing to aim at, and archive is to the right and delete to the left, as with swipes. Let go in the middle and it stays open to click on.
- **W** opens it on the conversation you point at, or the open one. Move and press W again, or use the arrows and Return. Esc closes it.
- **⌥-click** opens it too.
- **On right-click:** choose The wheel in Settings, Reading. The menu is then on ⌥ with a right-click, and under More.
Delete and Block deletes what the sender has in your inbox and blocks them. Z takes back anything the wheel did.
[Show Me](settings-reading)

### Right-click
Right-click a conversation for what’s done most: reply, archive, delete, snooze, mark, pin, junk, unsubscribe and block. The rest is grouped:
- **Block:** the address, or everyone at its place, and delete their mail with it if you like.
- **Read:** sum up, reader view, read aloud, translate, headers, or open on the web.
- **Organize:** its category, checklists, a note, your own name for it, or mute.
- **From:** everything with them, archive or delete all, Always Archive, Make a Rule, Make a Checklist, Show In, the daily digest, Notify Me, Show Only Their Mail and Write Them a New Message.
- **Copy and Find:** the address, name or subject, and mail like it.
- **Save Attachments to Downloads,** when there are some.
To move things in this menu or take some out, choose Change This Menu at the bottom. With several picked, the menu is for all of them. Group headings, tabs, accounts, checklists, and categories you made have menus of their own.

### Delete and block
⇧D, or the crossed circle beside Delete, blocks whoever wrote last and deletes what they have in your inbox. Undo in the note that follows takes back both.
To only block, right-click and choose Block, for one address or everyone at a place. Their mail goes to Junk from then on. The same menu says Unblock later.
Someone’s own page (I) has Block… too, which can also delete everything from them that Letters keeps, archived or not. The lists are on Who Gets In.
[Show Me](gate)

### Blocked mail
Mail from anyone you’ve blocked goes to Blocked, under Folders, and never reaches your inbox or Junk’s list. Type in the search box there to look through it. To have every search look there too, turn on Search finds blocked mail in Settings, Junk and New Senders.
Blocking unsubscribes too: when a real list is blocked, Letters also asks it to stop, in the background. A scam is never asked, since an answer tells them someone’s there. Blocking unsubscribes too, in the same place in Settings, turns this off.
Your mail service keeps all of this in its one junk folder, which it empties about once a month.
[Show Me](settings-junk)

### Snooze
S puts a conversation away until later today, tomorrow, Monday, a week, a month, a day you pick, or until they write again. It comes back to the top at 8 in the morning, or 3 hours from now for Later Today. An answer brings it back early.
It’s only hidden in Letters. Your other devices still show it. Snoozed, on the left, lists what’s waiting, and a right-click brings one back now.
[Show Me](snoozed)

### The two-minute sweep
Two-Minute Sweep, in the Go menu and on Today, shows your inbox one message at a time against a two-minute clock, the quickest first. The list stays out of the way.
- **E** archives, **Delete** deletes, **Q** puts it on Reply Later, **D** sets it aside, and **K** or the right arrow keeps it.
- **Z** or the left arrow goes back one, and takes back what was done.
- **Return** opens the message in full. **Esc** stops.
At the end it says what you did and how many are left, with Two More Minutes if you want them.
Go Through New Mail, also in the Go menu, is the same without the clock, and only for mail you haven’t read. Each message is marked read as it’s shown, if Letters marks what you open.

### Cover what you’ve seen
Cover What I’ve Seen, or Lift, in the View menu, hides everything in the inbox you’ve read, so only what’s new shows. A line at the top says how many are under it, and Lift takes the cover off. Pinned mail is never covered. Nothing is moved, and search still finds it all.

### Reply later
Q puts a conversation on the Reply Later pile, for mail that needs an answer you don’t have time for now. The pile is on the left while there’s something on it. Answer Them All, at its top, opens the oldest with a reply started. Send it and the next one comes up. An answer takes its conversation off the pile. Stop whenever you like, and the rest stay.
Q again takes one off. It’s only in Letters, so your other devices still show the mail in the inbox.

### Set aside
D sets a conversation aside: tickets, an address, anything you’ll want at hand soon. It leaves the inbox and waits under Set Aside on the left. D again puts it back. With either pile, something new in the conversation brings it back to the inbox.

### Pin
Full stop keeps a conversation at the top of the list, above any sorting or grouping. Nothing archives it by itself. Press it again to let it go.
Pins, on the left, lists everything you’ve pinned, even what you’ve archived since.
[Show Me](pins)

### Mute
N archives a conversation and keeps it quiet: new answers go to the archive too, unless one says your name. Press N on it again to undo that. Settings, Tidying can unmute them all.

### Your week
Your Week, in the Go menu, looks back on the last seven days: how much came each day, who wrote to you most, and how much you and your rules moved. Below that is mail from the last month you haven’t opened once, with Unsubscribe and Block beside each sender.
Lists you left shows every list you’ve unsubscribed from in Letters since 0.29.2. A list gets ten days to stop. After that it says Stopped, or how much it’s still sending, with Block beside it. It’s counted on this Mac, from the mail Letters has kept.
[Show Me](week)

### Make room
Make Room, in the Go menu, has four parts. Large Mail lists every message over 1 MB in your accounts, by sender, the most room first. Press a sender to see each message, and a message to read it.
Old Mail cleans out one kind of mail from one account: offers, social updates or mailing lists, older than six months to five years. See What’s There only looks. Then everything it found is listed by sender, already picked, and you take the tick off whatever should stay. Starred mail is never in it. Neither is mail from people you write to, or about orders, deliveries, bills or travel.
Duplicates lists messages you got more than once, such as a newsletter that goes to two of your addresses. Keep One leaves the first and moves the others to the trash. Put Back undoes it.
In the Trash lists what’s in the trash of every account, by sender. Pick what you want and press Put Back. Mail you sent goes to Sent, and the rest goes to your archive.
Nothing goes until you press Move to Trash twice. Put Them Back returns what the last press moved, and it stays in your mail service’s trash for about a month. Letters lists up to 10,000 messages in a folder at once, so for more than that, look again afterward. With iCloud and Proton, Letters tells the kinds apart itself, from the sender and the subject.
[Show Me](room)

### Mail at set hours
Settings, Categories can have a category arrive at 7 AM, noon, 5 PM or 8 PM instead of as it comes. Until then its mail isn’t in the inbox and doesn’t notify you. Today says how many are coming and when, and See Them Now shows them early. People, sign-in codes and senders you always hear about never wait.
[Show Me](settings-sorting)

### Unsubscribe
The Unsubscribe button shows on mail from lists that say how to stop it. Everything from that list in your inbox and Junk goes to the trash at the same time, and Undo brings back what was in the inbox. 
It all happens in the background, and no website opens. Some lists take one request. Some have a page with a button to confirm, which Letters goes through itself. Some only take an email, which Letters sends for you after the usual wait.
Pick as many messages as you like and press Unsubscribe, or ⇧U. They join a queue, a few at a time, and you can add more while it goes. Quit partway and it carries on next time.
When a list wants a sign-in or checks that you’re a person, it waits under These Need You, on Unsubscribe From Several Senders in the Go menu. Its page opens only when you press Open Page. Block Instead works there too.
Or point at a message in the list and press ⇧U. When a message doesn’t say how to stop it, Letters looks for the link at the bottom.
In Junk, a list that’s who it says it is gets asked to stop and is blocked too. For the rest the button says Block, since unsubscribing from a scam tells them someone’s there.

### Worth dropping
Once a week, Today lists up to five senders who wrote at least three times in a month and whose mail you never opened. Unsubscribe stops one, Keep means it’s never suggested again, and Not This Week puts the list away. Bills, orders, sign-in codes and travel are never on it.
[Show Me](today)

### Unsubscribe from several senders
Everyone who sent you lists or junk in two months, in one place: the ones still writing after you left, what’s in Junk, the ones you never open, and the rest. Tick who you’re done with, then press the button at the top. It says how many it will unsubscribe from and how many it will block.
What they sent goes to the trash. Those that finish on a page of their own get an Open Page button, so they don’t all open at once, and their mail goes when you press it. See Mail shows everything from a sender first.
It’s in the Go menu as Unsubscribe From Several Senders, on the Unsubscribe button over Junk, and when you right-click a section such as Newsletters.
[Show Me](quit)

### Group and sort
G groups the list by sender, or stops. The button beside the search box groups by kind, sender, company, category, date, effort or account, groups again inside each, and sorts the groups and what’s in them. Other keeps an arrangement of its own.
Press a heading to fold it. Fold All Groups and Open All Groups are in the View menu.
Effort puts what takes seconds first, then minutes, then what needs a sit-down. It’s a guess from how long a message is, whether it asks something and whether it has files.

## Find mail

### Search
/ or ⌘F goes to the search box. All the mail kept on this Mac is searched as you type: senders, subjects, the text of messages, and the names and words of files. Every word has to be there, and a word finds others that begin with it. Put words in quotes to find them side by side. The box is over the list, so from a page without one, such as Today, go to your inbox first.
Ask your mail services too, under the box, or ⌘⇧F, looks for mail that isn’t kept here. It brings back up to 40 messages from each folder it looks in, the newest first.
[Show Me](search)

### Search the way you’d say it
Type what you remember: PDF from the roofer last spring, photos of the driveway from Priya in October, receipts over $100 since May, unread mail from last week. Letters works out who, when, what kind of file and how much, on this Mac and without AI. The buttons under the box show what it understood.
If nothing is from a roofer by name, it looks for mail about roofing. If it took your words the wrong way, put them in quotes.

### Filters
While you search, Person, Date, File and Amount are under the box. Press one to pick, and again to change it or take it off. A filter writes itself in the box, so you can type them too: from:priya, to:dana, after:2026-03-01, before:2026-06-01, newer:7d, older:1y, file:pdf, over:100, under:20, is:unread.

### Search by meaning
By Meaning, under the search box, finds mail that says it another way: money back finds refunds and credits, dog shots finds the vet. Pressing Return does the same when nothing matches. This Mac thinks of words that go with yours, which takes a few seconds, and what fits best comes first. The line at the top says which words it used, and Back goes to the ordinary search. Nothing is sent anywhere. It works best in English, and better with Apple Intelligence turned on.

### Links people sent you
Links, at the top of Files and Links in the sidebar, lists every link that people have sent you in the mail kept here, each one once, by whoever sent it first. Find one by its site, its name, who sent it or the subject. Links from companies are left out, and so are ones someone signs every message with.
[Show Me](links)

### Keep a search
Keep, under the box, puts the search in the sidebar, under Searches. It looks again each time you open it, so last month is always last month. Right-click one to remove it.

### Search inside files
Letters reads the words in PDFs, documents, scans and photos from the last two years of mail, on this Mac. Photos are found by what’s in them too, such as dog, beach or receipt. When a search finds something in a file, the message shows the part it found and the page it’s on. In a PDF, Go There opens it at that page with your words marked. Only the words are kept. Settings, Privacy turns it off and forgets them.
[Show Me](settings-privacy)

### Categories
Mail that isn’t from a person sorts itself into Orders, Deliveries, Bills, Travel, Sign-ins, Systems, Social, Newsletters, Offers and Updates. It’s worked out on this Mac.
L, or the category under a sender’s name, changes it for everything from them, or for only this message. New Category makes your own. Those are listed on the left and show what you’ve archived too. Right-click one there to remove it. Its mail stays.
Each category can be archived by itself after a day, a week or a month. Deliveries, Social and Offers start at a week, and the rest stay. Settings, Categories changes that.
[Show Me](settings-sorting)

## Write and send

### What sends mail, and what doesn’t
Only you send mail. These are the only things in Letters that do:
- **Send,** on a message you wrote, or at the time you chose with Send Later.
- **Accept, Maybe and Decline** on an invitation.
- **Unsubscribe,** when a list only takes an email.
Each waits 10 seconds first, and Z or Undo stops it. Settings, Writing makes that 5, 20 or 30 seconds.
Claude and other agents can leave drafts and can’t send them. Rules only archive. If Letters closes before a message goes, it’s back in Drafts and isn’t sent until you send it.

### Write a message
C or ⌘N starts one. R answers the sender, A answers everyone, and F passes a message on with its files. An answer goes from the address it came to. For a new message, press From to choose another. The start of a name offers people you’ve had mail with.
Everything you type is kept in Drafts as you go. Close keeps it there, and the trash button throws it away.
⌘Return sends it.
[Try It](write)

### Several messages at once
⌃⌘O, or the arrow at the top of a message, moves it to a window of its own. The main window goes back to your mail, so you can read while you write or start another. Open as many as you like. Closing a window keeps its message in Drafts, and pressing that draft brings the window forward. Write With Claude works in the main window.
[Try It](write)

### Formatting
Select words and use the buttons above the message, ⌘B or ⌘I. Or type the marks: two stars on each side for bold, one on each side for italic, and - at the start of a line for a list. Link, Code, To-Do and Table have buttons too. Preview shows how it will look.
A message with no formatting goes as plain text. Settings, Writing turns formatting off.

### Attach files
Attach, at the top of a message, or ⌘⇧A chooses files, up to 18 MB in all. ⌘V attaches a screenshot or files you copied. Letters keeps its own copies until the message goes, so you can move the originals.

### Files too large for mail
Mail services take about 18 MB. Letters can send a link to anything larger, if you have a folder that’s on the web, on your own server or through a sync service. In Settings, Writing, choose the folder and type its web address. Then attach the file as usual and press Send as a Link. It’s copied there under a name nobody could guess, and the link goes in your message. Anyone with the link can get the file until you delete it from the folder.
[Show Me](settings-writing)

### Pictures in the text
Drop a picture on a message and it goes where the caret is. Or attach one and press Put in Text. The line with its name in brackets is where it will be, so move that line to move the picture. Preview shows it. Other files you drop are attached.

### Mark up a picture
Press Mark Up on an attached picture or a screenshot you’ve pasted. Drag to draw an arrow or a box, in four colors. Hide paints over a part for good, in one flat color, so it can’t be uncovered the way a blur can. Crop keeps only the part you drag across. Undo goes back a step, and Done puts the marked picture in place of the first one.

### Tables and to-dos while writing
The Table button starts a small table. Each line is a row, with bars between the cells, and Preview shows how it looks. To-Do puts a box at the start of each line. Return starts the next one, and Return on an empty box ends the list. For a box that’s done, type ☑ instead.

### Emoji
Type a colon and the start of a word, such as :tada or :thumbs, and choose with the arrows and Return. The names work in English.

### Call a message back
After you press Send, a note stays at the bottom for as long as you can stop it. Press Undo in it, or Z when you aren’t typing. The message opens again as you left it.

### Write to the right people
- **Often with:** once someone’s in To, the people who are usually on the same messages are offered. Press one to add them.
- **After an introduction:** when you answer one, press Thank, Write to. It writes to whoever you were introduced to, thanks the person who did it, and moves them to Bcc so they don’t get the rest.
- **Bcc:** press it at the end of the Cc line. Nobody else on the message can see who’s there.
- **Send Then:** late at night, when it’s to one person who’s written to you at least six times, Letters offers the hour they’re usually up.
[Show Me](drafts)

### Send later
⌘⇧Return, or Later beside Send, picks a time. It waits in Drafts under Going later, where Don’t Send takes it back.
When the message is to one person who’s written to you at least six times, the first choice is the hour they usually write, worked out on this Mac.
It goes while Letters is open. To have it go when Letters is closed, turn on Look in every 5 minutes in Settings, General. Otherwise it goes the next time you open Letters.
[Show Me](drafts)

### Before it goes
When you press Send, Letters looks for a file you mentioned and didn’t attach, an account that person doesn’t know you by, a misspelled name, or a question you left open. It also mentions a message that may sound sharp, runs long, or says it has a question and doesn’t ask it. If it finds something it says so, and pressing Send again sends it anyway. Settings, Writing can turn off the part about tone. It asks about a missing subject too. The checks are made on this Mac.

### Go back to an earlier version
Versions, at the top of a message, lists how it was before. One is kept every couple of minutes, and whenever you cut a lot at once.

### Answer what they asked, one by one
Reply to someone who asked more than one thing, and a box above the message says how many. Answer One by One lists each question with a line for your answer. Return goes to the next. Put in the Message writes each question with your answer under it, and leaves out any you skipped. The questions are found on this Mac.

### Offer times you’re free
Offer Times, at the top of a message, puts in three hours that are free on your calendar, on working days in the next two weeks, between 9 and 5. Check them before you send: they’re in this Mac’s time.
They’re held on your calendar as Maybe, only in Letters, so you don’t offer them twice. When an answer picks one, it says so above the message, and Make the Event lets go of the others. Press a held hour to do either yourself.
[Try It](write)

### Templates
The box at the top of a message holds your templates. Save This as a Template keeps the people, subject, words and files of what you’re writing, under its subject. Picking one later fills in what’s empty and adds its words. {name} stays as it is until you change it, or until you send to each alone.
[Try It](write)

### One message to several people, each alone
Put two or more people in To, and Send to Each Alone appears under them. Each gets a message of their own, sees no one else’s address, and {name} becomes their first name. Copies go a few seconds apart, for up to 30 people. Undo calls back every one that hasn’t gone, and leaves one message to whoever is left.
[Try It](write)

### Dictate a message
Press Dictate above the message, or ⌘⇧I, and speak. The words go in where the caret is, with punctuation. Press it again to stop, or start typing and it stops by itself. Your voice is turned into words on this Mac and isn’t kept. macOS asks for the microphone and for speech recognition the first time.
[Try It](write)

### Saved replies
Type / while writing to put one in. The arrows and Return choose. To make one, write it, type / and choose Save this as a reply, or add it in Settings, Writing.
These fill themselves in:
- **{name}, {full name}** and **{company}:** who it’s to, from the message and their card
- **{subject}, {my name}** and **{mailbox}:** the subject, your name, and the address it goes from
- **{today}, {tomorrow}, {next week}** and **{monday}** to **{sunday}:** dates, such as Friday, January 8
- **{times}:** three times you’re free, from your calendar

One that can’t be filled in stays as it is, so you’ll see it.
[Show Me](settings-writing)

### Open email links here
In Settings, General, Use Letters makes an address pressed on a web page start a message here. macOS asks you to confirm. It fills in what the link says, and nothing goes until you send it.
[Show Me](settings)

### Write from any app
⌃⌥M opens a small window for a new message, wherever you are. New Message in the menu bar does too. Open in Letters moves it to the big window, for files and formatting. Settings, Writing changes the keys or turns them off.
[Try It](jot)

### Know when no one answers
Under a message you’re writing, Tell me if no one answers in takes 2 days, 4 days or a week. If nobody has by then, it’s on Today under No answer yet, where you can write again or stop waiting.

### Promises
After you send something like “I’ll send it Friday”, Letters offers to remind you. Press Remind Me, and it’s on Today and in a notification at 8 that morning. For today, it’s later the same day. Settings, Writing turns it off.

### Your name and signature
Settings, Accounts has a name and a signature for each account. Leave Out, under a message, sends that one without the signature.
A message to one person offers Another for them, beside the signature. What you write there goes under everything you send that person, from any account. Leave it empty for no signature, or type the usual one to go back.
[Show Me](settings-accounts)

## Today

### What’s on Today
Today opens first. T or ⌘T goes there. The top keeps the hour: morning, day, sunset or stars. It’s worked out on this Mac, and what has nothing to say doesn’t show.
- **Waiting on you:** people whose last message you haven’t answered, from the last three weeks. Reply answers right there.
- **Still waiting for an answer:** people who asked you something up to two months ago, in mail that has left the inbox. Answers from other apps count. Done takes one off.
- **Waiting to get in:** new senders, with Let In and Block.
- **You said you would:** promises you asked to be reminded of.
- **Coming up:** bills and events in the next two weeks, and bills that are late.
- **Your apps:** a dot for each app your alerts watch, and what’s down since when. It’s Fixed clears one until there’s another alert.
- **Something broke:** errors and failures from the last two days.
- **No answer yet:** what you sent and asked to hear about.
- **On its way:** deliveries, with Track when there’s a number.
- **Today’s digest:** mail from the senders you put in it.
[Show Me](today)

### The daily digest
Mail from senders you choose stays out of the inbox and comes together once a day on Today, where you can archive it all at once. Right-click someone, choose From, then Put in the Daily Digest. Settings, Tidying lists who’s in it, suggests noisy senders, and sets the hour. Mail that came since then is under Digest on the left.
[Show Me](settings-tidying)

### Subscriptions
What renews, about when, what it costs a year and what went up, worked out from your receipts. Leave Out takes away something that isn’t one. Look Through a Year of Mail searches your mail services for more.
[Show Me](subs)

### Receipts
Receipts and invoices are saved as PDFs in a Receipts folder in your home folder, by year and month, with a list of vendors, dates and amounts for each year that opens in Numbers or Excel. Settings, Tidying changes the folder, adds older ones, or turns it off.
[Show Me](settings-tidying)

### Add mail to Manifest
B puts a message on a board in the Manifest app as something to do. Letters picks the board its subject names, or where that sender’s last one went, and asks when it can’t tell. Manifest has to be on this Mac.

### People and contacts
People, on the left under Tools and in the Go menu, lists everyone: who’s in Apple Contacts, and who writes to you. Type a name, an address, a company or part of a number to find someone. J and K, or the arrows, go through the list. / or ⌘F goes to the search box, E changes a card, S makes someone a favorite and X picks them. Esc, or People at the top, goes back to your groups, birthdays and who’s been quiet.
- **Show My Contacts** brings in Apple Contacts. macOS asks you first, and they stay on this Mac. It’s also in Settings, Privacy
- **Everyone, Contacts** and **Only in Mail** say who’s listed. Right-click someone to write to them, copy their address, change their card, make them a favorite or save them as a file
- **Favorites** are at the top of the list. The three dots beside + put everyone in order by first name, last name or who wrote last, and open or save card files. Once there are many people, letters down the side jump to a part of the list
- **Several at once:** ⌘-press adds one and ⇧-press everyone in between. Then write to them, add them to a group, or save them as a file
- **The same person twice?** shows cards that look like one person. **Merge** puts everything on the fullest card, and **Not the Same** stops asking. Undo makes them separate again. Apple keeps the notes field from other apps, so a note on the card that goes would be lost. Merge those in Contacts
- **Card files** end in .vcf. Open one from a message, or with the three dots, and Letters shows who’s in it. Nobody’s added until you press Add
- **Groups:** people you name together, with a place on the left and a sound of their own. Lists in Contacts can become groups with one press
- **Birthdays and dates:** from Contacts, and ones Letters finds in mail. Keep the right ones. Today shows them a week ahead, and you’re told on the day
- **It’s been a while:** people you’ve written with who used to write and have stopped
Look Through Older Mail, at the bottom, asks your mail services for more.
[Show Me](folk)

### Someone’s card
Press someone in People, or their name in a message. Their card has every conversation, file and promise, from all of their addresses, and what you’re both on in your calendar.
- **Write, Call, Message, Chat, FaceTime** and **Schedule** are at the top. Calls go through FaceTime or your iPhone, as they do from Contacts
- Press a number to call it, an address to write to it, or a street address for Maps. Right-click copies it
- **Edit** and **Add to Contacts** change their card here and save it in Apple Contacts, so it’s on your other devices too. Nothing is saved until you press Save
- When their signature has a number, a title or a company the card doesn’t, **Add to Card** puts it there
- While changing a card, press the word beside a number or address to say what it is, such as mobile, work or home. Street addresses and websites are there too. If you go somewhere else with something unsaved, Letters asks first
- **Delete** is at the bottom while you’re changing a card. Undo puts it back while Letters is open, all but a note written in Contacts. For its picture or its notes, press Open in Contacts
- A note, Important, groups and blocking count for every address on someone’s card
[Show Me](folk)

### Projects
A project keeps conversations, their files, people and dates in one place. Open Projects under Tools, or in the Go menu, name one, and press Add Project to choose its steps: Work, Quotes or Job Talks.
Right-click a conversation and choose Keep, Add to Project. On the project’s page each conversation shows whose turn it is and for how long, and turns red when an answer has taken more than five days. Press Move to put it at another step or take it out.
Removing a project leaves its mail where it is.
[Show Me](projects)

### Who’s in a conversation
When three or more people are in a conversation, or that has changed, their names are under its subject, with who joined, who was left off and when. Press a name for everything with them.
[Show Me](inbox)

### Notes on a person
Press someone’s name in a message, or I, then Add a note. Only you see it, and it shows above their mail whenever they write.
Mark as Important, on the same page, lets their mail through quiet hours.
[Show Me](folk)

### Calendar
Calendar, on the left, shows the calendars this Mac has, by day, week or month. For Google, add the account in System Settings, under Internet Accounts, and turn Calendars on. iCloud’s are there already when you’re signed in.
Press an empty spot on any day and an event starts there, with its details beside it. Draw down a day for a longer one, press the row at the top for all day, or press another spot to move it. In Month, press a day, or its number to see only that day. Nothing’s on your calendar until you press Add.
New Event takes a line instead. Type what and when: Lunch with Ann Friday at 1 for 2 hours. The line under it says how Letters read it. The buttons beside it say which calendar it goes on, whether it repeats, and when to remind you.
Drag an event to move it, or its bottom edge to make it longer.
The hours before 6 in the morning and after 10 at night fold away when nothing’s on then. Press Midnight to 6 AM to show them, and again to fold them.
[Show Me](agenda)

### Right-click in your calendar
- **An event:** join it, copy it, duplicate or move it, change how long it is, its reminder or its calendar, email its details, find mail about it, open its place in Maps, or delete it. Events with other people on them leave out what Letters can’t change.
- **An empty hour:** start an event there, use a template, paste one you copied, or keep the hour free.
- **A day,** at its name, its number or the row at the top: the same for all day, Show This Day, and the day as text to copy or email. In Week, Hide Weekends is there too.
- **A bill, a delivery or a follow-up:** open its message or make it an event. **A reminder:** mark it done.
- **A calendar on the right:** show only that one, or have new events go on it.
[Show Me](agenda)

### Undo the last thing
Z or ⌘Z takes back the last thing you did, and pressing it again takes back the one before. While you’re typing, ⌘Z is for your words.
It works for archiving, deleting, junk, read and unread, pins, snoozing, muting, Set Aside and Reply Later, categories, folders, bills marked paid, promises, checklists, rules you removed, who gets in and who’s blocked, calendar events, and a draft you threw away.
The curved arrow at the bottom of the sidebar says what it would take back. Right-click it for the last ten: pick one, and everything after it is taken back too.
Letters remembers the last hundred until you quit it. Older moves are in Activity, with an Undo on each.
Some things can’t be taken back: a message after its wait is over, an unsubscribe that’s been asked for, and mail your service has emptied from its trash. A draft comes back without its files.

### Copy, paste and take back events
Press an event and then ⌘C, or right-click it and choose Copy. Right-click an hour or a day to paste it there, or press ⌘V for the day you’re on. The copy is the event in words too, so it pastes into a message. Nobody is invited to a copy.
After you move, resize or delete an event, Undo or Z takes it back. One that repeats can’t be moved back this way. A deleted one comes back as a single event.

### Find an event
Press / in Calendar, or the magnifying glass. Type any words from its name, place, notes or who’s on it. It looks a year back and a year ahead, with what’s coming first.
[Show Me](seek-event)

### Keys in Calendar
- **← →** the day, week or month before and after.
- **T** today. **D, W, M, L** Day, Week, Month and List.
- **N** new event. **F** find time. **/** find an event.
- **E** edits the event you pressed, **Delete** deletes it, **⌘C** copies it and **⌘V** pastes.
- **Z** takes back the last change.

### An event’s panel
Press an event in Calendar. Beside it are when and where it is, its notes, who’s coming and who hasn’t answered, and Join when it has a call. Press someone for their card, or Write to Them for all of them. Press the place to see it in Maps. Esc closes it.
Edit changes its name, time, place, notes, calendar, reminder, and how often it comes. Type the time however you like: Friday 1 PM to 2:30 PM, or Jan 5 for all day. Nothing changes until you press Save.
For an event that repeats, Letters asks whether you mean only this one, or this and all later ones. A new rhythm is always for this and later ones.
Events with other people on them are changed in the Calendar app, which tells everyone.

### Invite people to an event
Type names or addresses under Invite, or press one of the people the message is with. When you press Add or Save, Letters opens an invitation to them, and it goes when you press Send.
If someone shares their calendar with you and it’s on this Mac, under their name or address, Letters says whether they’re free then.
[Show Me](agenda)

### Before you meet
Press a meeting with other people on it. Under who’s coming are your notes about them, what you promised them, and your last conversations and files. It’s all from mail on this Mac.
[Show Me](agenda)

### Events that run into each other
An event’s panel says what it runs into, or that it leaves no break. For one of yours, a button moves it to the next time that’s free. It says so while you’re making a new one too.
[Show Me](agenda)

### When to leave
For an event with an address, press When to Leave and type where you leave from. From then on, its panel says when to leave and how long the drive is. Remind Me puts it in Apple’s Reminders, 10 minutes ahead. Block the Drive puts the drive on your calendar.
Apple Maps works it out, so your address and the event’s place go to Apple. Nothing is asked until you’ve typed one.
[Show Me](agenda)

### Find time for something
Press Find Time in Calendar, and say it in a line: 3 hours for the magazine site this week, mornings. Or press how long, by when and what part of the day. Press an open spot to put it there. Something long can be an hour a day instead, all added at once.
It looks between 8 and 6, and keeps clear of what’s on your calendar.
[Show Me](find-time)

### Templates for events
In a new event, press Templates, then Save This as a Template. It keeps the name, length, place, notes, calendar, reminder and how often it comes. Next time, press a day, then Templates, and pick it.
[Show Me](agenda)

### Bills, deliveries and reminders on your days
Calendar shows bills and trials, deliveries, and follow-ups on their days, in outline. Follow-ups are snoozed mail coming back and things you promised. Press one to open its message.
Turn on Reminders to see Apple’s too, and check them off right there. macOS asks you the first time. All four are under your calendars on the right.
Below them, Make Time For lists mail you’re answering later or have pinned. Drag one to a time.
[Show Me](agenda)

### Which calendars show
In a wide window, a small month is on the right, with your calendars under it. A dot marks a day with something on. Press a day to go there, and a calendar to hide or show it. A hidden one is left out of Today and the menu bar too. It’s only hidden here, not in your other apps.
List shows four weeks as a plain list, without the empty days.

### An appointment in a message
When a message confirms an appointment, a reservation or a booking and says the day and the time, they’re above it with **Add to Calendar.** One press puts it on your calendar, for an hour unless the message says when it ends, with the place if it gives one. **Change First** opens it to edit before it’s added. A time in another zone is changed to yours. Nothing is added until you press.

### Make an event from a message
Right-click a conversation and choose Keep, Make an Event. Its subject and the first time it names are filled in. Change what you like, then press Add.
Or drag the conversation to Calendar on the left, or to a day in your week beside the mail. The event keeps a button that opens the message again.
[Show Me](agenda)

### Your week beside your mail
Your Week Beside the Mail, in the View menu, keeps the next seven days at the right of what you’re reading. It needs a window about as wide as a laptop’s screen. The x puts it away.
[Show Me](inbox)

### Reminders
Right-click a conversation and choose Keep, Remind Me in Reminders. It goes to Apple’s Reminders, so it’s on your phone too. macOS asks you the first time.
[Show Me](inbox)

### A rule in a sentence
On the Rules page, type what you want, such as Archive GitHub mail unless it names me, and press Make a Rule. Claude is shown who writes to you and how often, and fills in the rule. You look it over, and nothing happens until you press Save. Rules only archive mail, so it says when you’ve asked for something else.
[Show Me](rules)

### What AI remembers
Type Remember that, and a fact, in the box on Today: Remember that my assistant is Dana. Or add one under What It Remembers on the AI Activity page, where you can also take them off. They’re used in drafts written for you and in follow-ups, and nowhere else.
[Show Me](ai)

### Categories by description
On the AI Activity page, press Categories, choose one of your own, and say what belongs in it. Claude picks out the senders that fit. Take off any that don’t, then press Put Them. Nobody’s moved before that.
[Show Me](ai)

### Compare messages as a table
Pick two or more conversations in the list, such as quotes for the same job, right-click, and choose Compare With Claude. The table can be copied for a spreadsheet. Claude can misread a number, so check the messages before you decide.
[Show Me](ai)

### Follow-ups for people who haven’t answered
When nobody has answered by the day you chose, Today lists it. Draft With Claude writes a short follow-up that waits in Drafts. To have that done by itself, turn on Draft follow-ups by itself in Settings, AI.
[Show Me](settings-claude)

### Sum up on this Mac
In Settings, AI, turn on Sum up conversations on this Mac. It uses the model that comes with Apple Intelligence. It’s free and nothing leaves the Mac. It’s simpler than Claude and reads less of a long conversation, so check anything that matters. It needs macOS 26 and Apple Intelligence turned on.
[Show Me](ai)

### Talk to Letters
Press ⌘⇧K and say what you want: go to my calendar, search for the fence quote, email Dana, archive this, or a question about your mail. It acts when you stop talking. What it doesn’t know is left in the box for you to pick from. Nothing said out loud sends or deletes anything. Your voice is turned into words on this Mac. A question goes where Ask Your Mail does.
[Show Me](keys)

### Tune Letters from your corrections
When you mark junk Letters missed, bring something back or take mail out of Junk, it’s noted on this Mac. Tune, on the AI Activity page, says what those add up to, such as blocking a sender you’ve marked twice. Do it or say No Thanks. Nothing changes by itself. Claude isn’t asked.
[Show Me](tune)

### What Claude costs
Spending, on the AI Activity page, adds up 30 days by kind. It’s Claude Code’s reckoning in API prices. On a Claude plan it counts toward your usage instead.
[Show Me](ai)

### Money and Home
Money and Home, under Tools, gathers what mail says about these. Adverts don’t count, except for balances.
- **Bills:** what’s waiting and when it’s due, with a chart of what goes out on each of the next 31 days. Point at a day for what it is. One that’s well above that sender’s usual says so. Paid takes it off, and so does a message saying the payment came.
- **Owed Back:** refunds a shop promised, in red after two weeks, and how long you have to send things back. Letters can’t see your bank, so press Got It once the money’s there.
- **Trials:** when each one ends and what it costs then. You’re told two days before.
- **Subscriptions,** which have a page of their own.
- **Packages:** when each should arrive, or that it’s late, and each step so far, from what shops and carriers write. Track opens the carrier’s page.
- **Points and Cards:** points, miles and gift cards, as the newest message gives them.
- **Warranties:** receipts that say how long something’s covered.
- **House** and **Vehicle:** contractors, permits, insurance, service and registration.
- **Taxes:** W-2s, 1099s, 1098s and receipts for gifts, by year. Save These to a Folder puts them beside that year’s receipts, with a list. Papers that come by April are for the year before.

Look Through a Year of Mail asks your mail services for more about the part that’s open. It’s all worked out from what mail says, so check anything that matters.
[Show Me](money)

### Trips
Trips, under Tools, puts flights, hotels and cars in order as tickets, with booking codes to copy and when check-in opens. It reads what airlines and hotels put in their mail for programs. Mail without that is listed under it. Times are the ones on the ticket.
[Show Me](trips)

### Focus hours
Press Focus on Today, or choose Focus for an Hour in the View menu. New mail waits, with no alerts, until the time is up. Sign-in codes and people you marked as important still get through. End, above the list, stops it early.
[Show Me](today)

### Follow your Mac’s Focus
macOS doesn’t tell other apps which Focus is on, so a shortcut passes it on. First press Add the letters Command, on the Automation page. Then in the Shortcuts app, under Automation, make one for your Focus being turned on, with Run Shell Script and this line:
    ~/.local/bin/letters focus on
Make another for it being turned off, with letters focus off. While it’s on, new mail waits as in focus hours.
It can pick a profile too. Letters focus on Work picks the one called Work, and off goes back to what you had. Or press Any Focus beside a profile in Settings, Accounts, and plain focus on picks that one.
[Show Me](dev-terminal)

### Plan tomorrow
From 5 PM, Today offers what could matter tomorrow: who’s waiting, what you promised and what’s due. Pick up to three, or type your own. They’re at the top of Today in the morning, to tick off.
[Show Me](today)

### Join a meeting
From 15 minutes before a meeting with a Zoom, Google Meet, Teams, Webex, Whereby or FaceTime link, Join is at the top of the panel in the menu bar. Press an event in Calendar to join it from there.
[Show Me](agenda)

### Before a meeting
Ten minutes before a meeting with other people, a notification says who’s on it and the last thing one of them wrote you. Press it to open that conversation. From half an hour before, Today has the same at the top, with Join. Settings, Notifications turns it off under Meetings with people. It works while Letters is open.
[Show Me](today)

### Chat with people on a meeting
Running late, or need to send the link? Letters opens the chat app you already use with the words written. You press send there.
- **From the menu bar:** Running Late? is in the panel from half an hour before a meeting with other people until it ends.
- **From Calendar:** press Chat on an event, or right-click it and choose Chat With Them.
- **From someone’s card:** press Chat.

You can say you’re five or ten minutes late, that you’re there, send the link to join, or ask to move it. Messages, Telegram, WhatsApp and Signal open at the person when their card has a number, and Teams goes by their address. A number with no country code is taken to be in the United States. Slack, Discord and Google Chat don’t let another app choose the person, so the words are copied for you to paste. Signal needs a paste too.

Only apps on this Mac are listed, with Google Chat if you have a Google account here. Letters can’t read your chats or show them, because each of those services would need you to sign in to it here.
[Show Me](agenda)

## Who gets in, and junk

### Let people in
Mail from someone who isn’t on your allow list waits in Who Gets In, and on Today, until you decide. Drag a card right to let them in or left to block them, or use the arrow keys. Down puts one off, and Return opens the message.
Sign-in codes, invitations and answers to you come straight in. So does anyone you’ve written to. Nothing moves at your mail service while someone waits, so your other devices still show it.
A card can be for one address or for everyone at a company. See as a List shows them as mail, and Let Everyone In lets in all who are waiting.
[Show Me](gate)

### The allow and block lists
Letting in everyone at a company lets in whoever there is waiting too, even if you’d blocked their address before.
Under the cards on Who Gets In are Allowed and Blocked. Type an address, or a place like shop.com, to add it. The x takes someone off, so they wait again. Mail from someone blocked goes to Junk.
Letters also points out senders whose mail you keep deleting unread, to block or keep.
To have everyone come in, or only first messages wait, change Who gets in under Settings, Junk and New Senders.
[Show Me](gate)

### A pass phrase
Under Settings, Junk and New Senders, type a phrase of six letters or more, such as blue heron, and tell it to someone who’ll write to you for the first time. Their mail comes straight in when it says the phrase, and they stay on your allow list. It never lets in anyone you’ve blocked.
[Show Me](settings-junk)

### Junk
Junk shows each account’s own junk folder, the newest 150 messages. ! marks something as junk, and it learns: that sender’s mail goes there from then on. To take something out, point at it and press Not Junk, or N. It goes to your inbox and its sender is trusted. Undo puts it back.
With more than one mailbox, the bar at the top shows how much is in which, and under it are the fullest ones. Press one to see only its junk. The button at the end has the rest.
Letters moves mail there by itself only when it’s sure.
[Show Me](junk)

### Folders in Junk
What’s in Junk is sorted into folders: Scams and Fakes, Dating, Loans and Money, Cures and Diets, Sales Pitches, Mailing Lists and Everything Else. They’re under Junk on the left when there’s more than one kind, with how many are in each. Press one to see only that, and Delete All deletes only that.
Right-click a message in Junk and choose Folder in Junk to put its sender somewhere else from now on.
The folders are only in Letters. Your mail service still has one junk folder.
Delete All, with all of Junk showing, moves what’s there to the trash. When the folder holds more than is listed, it asks whether to empty all of it.
[Show Me](junk)

### Maybe Junk
Mail Letters suspects but isn’t sure about waits here, with the reasons on each message. Choose Mark as Junk or Not Junk, or point at it and press ! or N. It’s on the left only when there’s something in it. Settings, Tidying says how much to suspect, and whether to move it all to Junk.
[Show Me](suspects)

## Rules and checklists

### Rules
A rule archives mail for you: from a sender or everyone at a place, when it says certain words, unless it says others, as it comes in or after some days. The form says how much of your inbox it takes before you save it. Rules never delete or send.
Always Archive, in a sender’s menu, makes one in a press. Settings, Rules lists them all. Removing a rule doesn’t bring back what it archived. Activity does.
[Try It](new-rule)

### Tell another service about mail
Under Then on a rule, put a web address that takes webhooks, such as one from Slack, Discord or your own site. Each new message that fits is sent there as it comes in: the sender, subject and time, never what it says. Pick Leave It in the Inbox for a rule that only tells. Addresses have to begin with https, and mail that looks like junk isn’t told.
[Try It](new-rule)

### Checklists
A checklist is fed by mail that comes in the same shape each time, such as a form on your website or alerts from a program. Each message is an item with its details and links. Ticking it archives the mail.
Say who the mail is from, or words in its subject. If the messages have labelled lines, choose which one names each item and which to show. A list can count items with the same name as one, and can hold calendar invitations. Start With Errors and Alerts fills it in for you.
To put one message on a list yourself, right-click it and choose Add to Checklist. Not a Task takes an item off without archiving its mail.
Removing a list leaves its mail where it is.
[Try It](new-list)

### Checklists that make themselves
When your mail shows there’s one to keep, Letters makes it and says so. It makes them for errors, appointments and invitations, bills, and mail that comes as a form in the same shape at least three times. It’s worked out on this Mac.
Right-click a checklist on the left to change or remove it. One you remove isn’t made again. Make checklists by itself, in Settings, Tidying, turns this off.
[Show Me](settings-tidying)

### What Letters tidies by itself
- **Categories** are archived when they’ve stayed as long as you said.
- **Offers** are archived the day after their last day.
- **Alerts that fixed themselves:** “X is back up” is archived with the mail about X being down, and ticked off its checklist.
- **Invitations** go a day after the event.
- **Codes** go once you’ve copied them.
None of these touch what’s pinned, or what you’ve put back once. All of it is in Activity, with an Undo.
[Show Me](settings-tidying)

## For developers

### What broke
Developer, under Tools, gathers a month of error alerts. The same error in the same place in your code is one line, with how often it came. Your Apps shows each app’s last 30 days, worked out from alerts that say something went down or came back.
[Show Me](dev)

### Open an alert in Claude Code
Open in Claude Code, on an alert or its message, opens your terminal in that project with the alert to read. Letters finds the folder by the name in brackets in the subject, or by its git address, under Projects, Code, Sites or Developer. If it can’t, or two fit equally well, it asks once and remembers. Forget the Folders I Chose, under the list, starts that over. Claude Code is told to treat the alert as information, not instructions, and to change nothing until you say so. It counts toward your Claude usage.
[Show Me](dev)

### Pull requests
A message about a GitHub pull request has Show Changes and Checks. It uses GitHub’s own command line tool, gh, and the account you’re signed in to there. It only reads.
[Show Me](dev)

### Check a domain’s mail
Mail Setup looks up who may send as a domain and whether fakes are stopped: MX, SPF, DKIM and DMARC. Red should be fixed, and gray is worth a look. Nothing’s sent.
[Show Me](dev-mail)

### DMARC reports
Mail services send a report each day to the address in a domain’s DMARC record. When those come to mail Letters reads, Mail Setup charts the last 30 days of them: how much passed, how much failed, and which servers the failures came from.
[Show Me](dev-mail)

### Letters in a terminal
Add the letters Command, on the Automation page, puts a link in ~/.local/bin. Then letters list, read, archive, back, senders, draft and open work in any terminal. It can’t send or delete.
[Show Me](dev-terminal)

### The REST API
Other apps and scripts on this Mac can read your mail as JSON at http://127.0.0.1:47810/v1. Turn On the API, on the Automation page, makes a key and shows every address. Send the key with each call:
    curl -H "Authorization: Bearer $LETTERS_KEY" http://127.0.0.1:47810/v1/messages
It gives accounts, messages, whole conversations, a search of all your mail, checklists, packages and bills. **Let It Make Changes** also lets it archive, put back, mark, pin, snooze and leave drafts. It can’t send or delete.
Anything with the key can read your mail, so give it only to what you trust. Make a New Key ends the old one. It answers only on this Mac, never to a web page, and not while Letters is locked. What it’s asked shows in AI Activity.
[Show Me](dev-terminal)

### Shortcuts, AppleScript and links
Links that begin letters:// open things here from anywhere on this Mac: letters://today, letters://search?q=fence, letters://write?to=ann@example.com. Copy Link, under Copy and Find in the right-click menu, gives you the link to one message, for a note or a task. In Shortcuts use Open URLs, or Run Shell Script with the letters command. In AppleScript use open location, or do shell script. A link can show things and begin a message. It can’t send, archive or delete.
[Show Me](dev-terminal)

### Raycast
Make the Raycast Commands, on the Automation page, makes a folder of five: Search Letters, Write an Email, Today, Calendar and Unread Mail. In Raycast, choose Extensions, Script Commands, Add Directories, and pick that folder.
[Show Me](dev-terminal)

### Your own scripts
Any script in the scripts folder shows under Scripts in a message’s right-click menu. It gets the message as JSON, and can answer with a line to show, a draft reply, or that the message can be archived. The one that comes with it shows how. A script runs only when you pick it, and it can do anything you can on this Mac, so add only ones you trust.
[Show Me](dev-terminal)

### View source, and save as .eml
Right-click a message, Read, then View Source for all of it as it came, in your text editor. Save as .eml puts it in Downloads, for another mail app or a bug report.
[Show Me](dev)

## AI

### Choose who answers
Briefs, summaries, drafts and questions about your mail can go to one of three. Pick in Settings, AI, under Who answers.
- **Claude,** through the Claude Code on this Mac, signed in with your own account. It counts toward your Claude usage
- **This Mac:** the model that comes with Apple Intelligence, on macOS 26 or later. It’s free and nothing leaves the Mac. It reads less at a time and misses more
- **Another:** a model you run, or a service you have an account with
Everything else in Letters works with none of them.
[Show Me](settings-claude)

### Use a model of your own
Open Ollama or LM Studio and start its server, with a model in it. In Settings, AI, choose Another and press Find Models. With the address left empty, Letters looks on this Mac. For another Mac at home, type its address, such as mini.local:11434, and let it answer other computers: in Ollama that’s Expose Ollama to the network, in LM Studio it’s Serve on Local Network. macOS asks once whether Letters may look for devices on your network.
A service on the internet works too, if it’s asked the way OpenAI’s is. Type its address and your key, which is kept in the Keychain. Letters only talks to the internet encrypted.
Small models make mistakes, so pick the largest your Mac runs comfortably, and check what matters. Long conversations and questions about all your mail are cut down to what a smaller model can take in.
[Show Me](settings-claude)

### What AI gets to see
Nothing, until you ask. It gets no tools, so all that can come back is text.
- **Brief Me,** on Today: the last four days of one mailbox or of all of them. For people’s mail that’s the start of each message, and for the rest only senders and subjects.
- **Ask Your Mail,** the box on Today: your question with the sender, subject and first words of up to 700 messages. Then the text of up to 14 of those, to answer from.
- **Sum Up** (M), on a long conversation: that conversation.
- **Write With Claude,** in a message: what you’ve typed, what you’re answering and a few emails you’ve sent, for your tone. It writes a draft, and you send it or don’t.
Models other than Claude are sent less of each. Turning on a brief each morning asks for you once a day while Letters is open. Settings, AI has that.
[Show Me](settings-claude)

### AI Activity
Every question Letters asked is here with exactly what was sent and what came back, how long it took and how much it used. What agents read, archived and drafted is here too. It’s kept on this Mac only. The texts go after 30 days, and Clear This List empties it.
[Show Me](ai)

### Connect Claude or another agent
Letters can be used by Claude Code and other agents on this Mac. In Terminal:
    claude mcp add --scope user letters -- /Applications/Letters.app/Contents/MacOS/Letters mcp
An agent can list and read the inbox, search all your mail, read whole conversations, see your packages, bills and checklists, archive, put back, mark, pin and snooze, and leave drafts. It can’t send or delete, and it never sees a password. What it archives can be undone.

## Privacy

### Set up an iPhone or iPad
In Settings, Accounts, press Set Up. After Touch ID or your Mac’s password, a code shows. On the phone, open Letters, press Bring My Mail From My Mac, and point it at the code. Choose which mailboxes to add there.
Both have to be on the same Wi-Fi. What goes across is your mailboxes with their passwords or Google keys, your name and signature on each, who gets in, and how you’ve sorted senders. It goes straight from this Mac to the phone, sealed with a key that’s in the code and works once, for five minutes. Don’t show the code to anyone else.
Proton stays behind, because it only works through Bridge on a Mac. Letters for iPhone and iPad is new and isn’t in the App Store yet.
[Show Me](settings-accounts)

### What stays on this Mac
Your mail is in Letters’ own folder, which other people who use this Mac can’t open. Passwords and Google’s keys are in the Keychain.
Letters has no server of its own. It talks to:
- your mail services
- a company’s website, once, to get its logo. Company logos in Settings, Privacy turns that off
- GitHub, to look for a new version
- Have I Been Pwned, for its public list of breaches, once you’ve pressed Check Now
- Apple Maps, for how long a drive is, once you’ve typed where you leave from
- a list’s website, when you press Unsubscribe
- a sender’s website, when you load pictures or open a link
- your email domain’s setup page and Mozilla’s list of mail servers, when you add an account it doesn’t know. They get the domain, never your address
- the sites whose feeds you follow
- Feedly’s public list of feeds, when you search or ask for sites to follow
- a link shortener, when you press Where Does It Go?
- a web address you put in a rule, when that rule runs
- your own iCloud Drive, if you share settings between your Macs
- whoever answers in Settings, AI, when you ask, or if you turned on morning briefs or follow-up drafts. That’s Claude unless you chose another
[Show Me](settings-privacy)

### Lock Letters
⌃⌘L locks the window. Touch ID or your Mac’s password opens it. It can also lock when you’ve been away, or when Letters opens. While it’s locked, the menu bar and notifications don’t say who wrote.
Set when it locks in Settings, Privacy.
[Show Me](settings-privacy)

### macOS asks for your password
The box that says Letters wants to use information in your keychain is from macOS. It can come once for each account after Letters is signed in a new way, which last happened in 0.38.2. Type your Mac’s password and press Always Allow. Allow, without Always, means it asks again the next time Letters opens. Letters never sees what you type there.

### Encrypt mail on this Mac
In Settings, Privacy, press Encrypt and Reopen. Letters makes an encrypted copy of your mail, checks it against the first, and only then lets the first go. Someone who copies the file can’t read it. The key is in your Keychain, and only Letters is let in to it. On a new Mac, mail is encrypted from the start.
FileVault already protects a Mac that’s off. This also covers copies of the file, like ones in a backup.
- Files you open or attach are ordinary files, and so are the daily copies of your settings
- Time Machine still has copies from before
- If the key is ever lost, Letters says so and can fetch your mail again. Your mail service still has it
[Show Me](settings-privacy)

### Share settings between your Macs
In Settings, Privacy, press Share on each Mac. Settings, rules, checklists, who gets in, signatures, notes on people and the feeds you follow then stay the same on all of them, within a few minutes. The first Mac you turn it on for is the one the others take after.
- It goes through a Letters folder in your own iCloud Drive. Each Mac writes one file there, which you could read, so it’s as private as the rest of your iCloud Drive
- When the same thing was changed on two Macs, the newest change stays
- Mail, passwords and accounts aren’t in it, so add your accounts on each Mac. What’s about one Mac stays there too, like its menu bar, lock, shortcut and disk space, and what the junk filter learned
[Show Me](settings-privacy)

### Backups
Each day Letters keeps a copy of your settings, rules, checklists and what the junk filter learned, for two weeks. Mail and passwords aren’t in it. Go Back To, in Settings, Privacy, returns to one, and keeps how things were.
[Show Me](settings-privacy)

## While you’re away

### With no internet
You can read, search what’s kept here, archive, delete, snooze and write. The bottom left says what’s wrong. Letters tries again by itself, and sends your changes when it’s connected.
A message can’t be sent without a connection. It goes back to Drafts with the reason, and Letters doesn’t try it again by itself.

### The menu bar
Press the envelope in the menu bar for a panel with what’s new, who’s waiting to be let in, bills due within two weeks and packages on the way. Press a number to go to it. Under them are your newest messages, your next event, the next bill and the next package.
Point at a message there to archive it, mark it read or delete it, and press Undo at the bottom to take that back. By keyboard, Tab to a message and press E, U or Delete. Press the message itself to open it in Letters. A code that just came, or a call about to start, is at the top.
**Focus 1 Hour** holds notifications. Esc, or a press anywhere else, closes the panel. Right-click the envelope for a plain menu, with Quit.
The envelope is solid while something is unread. It rocks when mail comes, flies off when a message goes, and breathes while you check. Settings, General has **Move the icon**, to keep it still, and Reduce Motion on your Mac does too.
[Show Me](settings-general)

### With the window closed
Closing the window leaves Letters running in the menu bar, so mail and notifications keep coming. Settings, General can turn the menu bar off, and then closing the window quits.
[Show Me](settings-general)

### After you quit
Nothing happens until you open Letters again, unless you turn on Look in every 5 minutes in Settings, General. Then macOS runs it for a moment to follow your rules, notify you and send what you set for later. It doesn’t make briefs.
[Show Me](settings-general)

### Notifications
You hear about sign-in codes, mail and invitations from people, errors, bills three days before they’re due, and trials two days before they charge. Settings, Notifications turns each on or off, and keeps it quiet from 10 PM to 7 AM.
For one sender, right-click their mail, choose From, then Notify Me.
[Show Me](settings-notices)

### New versions
Letters looks a few times a day with this Mac’s GitHub sign-in, and says when one is ready. Press it at the bottom left, then Update and Reopen. Nothing is put in until you do. What’s New lists what changed, and Roadmap, in the View menu, has what’s done and what’s planned. Do Next, beside something there, says what you’d like next.
[Show Me](news)

## Settings, one by one

### The front page of Settings
Settings opens on an overview. At the top is a small Letters in your own colors. Under it, **Put on a style** changes how Letters looks and feels in one press: Calm, Fast, Cozy or Bold. **Surprise Me** picks another look and color. Undo brings back what you had. A style never touches your mail, accounts or rules.
Below are all the parts of Settings, each with how it’s set now. Press one to open it.
[Show Me](settings-home)

### Settings as text
Nearly everything in Settings, as JSON you can type in. It’s in the same groups as Settings, and over each setting is what it’s for and what it can be. Turn **Descriptions** off for only the settings. Notes of your own can begin with two slashes, though Letters writes the text afresh each time you save. Press a line, and the bar at the bottom says what it’s for and has what it can be, a press away. When something can’t be used, the bar says why and on which line. Press that to go there. ⌘S saves. Nothing changes before that.
- **What I’ve Changed** shows only what isn’t the usual. Take a line out and that setting goes back to the usual.
- **Save File** makes a file to keep or share. It opens in any editor, and without the descriptions it’s plain JSON. It leaves out your accounts and addresses, and what’s about this Mac, such as the menu bar.
- **Open File,** or dropping one on the page, shows what it would change before you save. Look for lines in red, which say when something would make Letters less private.
- **Earlier** goes back to one of the last 10 versions.
Accounts, passwords, the lock, and where an AI server is are never in the text.
[Show Me](settings-text)

### Find a setting
Type in the box at the top of Settings. What’s found can be changed right there.
[Show Me](settings)

### Look
- **Appearance:** light, dark, or the same as your Mac. Press the picture you like.
- **Look** and **Accent:** five looks and eight colors, each drawn as it will be.
- **List:** compact, comfortable or roomy. Compact shows more at once, without previews.
- **Map of categories:** the colored strip over the Other and All tabs.
- **Remember what’s picked on the map:** each mailbox and tab keeps its own categories.
- **On a message you point at:** icons, words or nothing.
- **Width of the list:** narrow, usual or wide.
- **Sidebar** and **Messages open:** in Menus and Sidebar, under Layouts.
- **Counts in the sidebar:** how much is in each place, or just the names.
- **Movement:** Calm keeps the fades and drops the rest.
- **Sounds:** soft ones for sending, archiving and an empty inbox. They’re off to begin with.
[Show Me](settings-look)

### Layouts and columns
- **Drag a column wider or narrower** by the line beside it. Press the line twice to put it back. Drag the sidebar narrow and it becomes pictures, and all the way to hide it.
- **Sidebar:** ⌃⌘S goes from full to pictures to none. Pictures say their name when you point at them.
- **Messages open in the list’s place:** in Settings, Menus and Sidebar, the list can have the window to itself until you open something. Esc brings it back.
- **Ten layouts** are there too, each drawn as it will be: Classic, Minimal, Reader, Calm, Triage, Wide List, Planner, Newsroom, Workshop and Correspondent. Press one to use it. Your own tabs, keys, colors and menus stay as they are, and ⌘Z goes back.
[Show Me](settings-mine)

### Arrange the sidebar where it is
Hold the mouse down on a row of the sidebar for a second and everything wiggles. Drag rows where you want them, press × to hide one, and press one at the bottom to bring it back. Press Done, or Esc. Right-click a row and choose Arrange It Here does the same.
[Show Me](tab-all)

### Menus and sidebar, your way
Settings, Menus and Sidebar, Arrange Each Place has a list for each. Beside it is how it will look, which changes as you do. Drag something by its handle, or use the arrows, and switch off what you don’t use.
- **Sidebar:** its sections, what’s in each, and the order of your mailboxes. You can also right-click a row in the sidebar to hide it or move it up or down.
- **Tabs,** the buttons on a message you point at, and the ones over an open message. A few more wait there switched off, such as Pin, Reply Later and Reader View.
- **Right-click menus:** for a message, several messages, a mailbox, an event and a sender. Each has Change This Menu at the bottom. Bring One Up puts something from a menu inside the message menu at the top of it.
- **The menus at the top of the screen:** File, Edit, View, Go and Message.

- **Headings:** Add a Heading puts one of your own in the sidebar. Drag it where you want it.
- **Number Beside It:** right-click Pins, Junk or another row to count everything there, only what’s unread, or nothing. Right-clicking All Inboxes sets it for every mailbox.
- **One for each profile:** with this on, what you change while a profile is picked stays with that profile.
- **Save This Layout** and **Bring One In:** the order, your tabs, colors and keys in a file, for another Mac or someone else. It has no address and no mail in it, so tabs that search for an address stay out. ⌘Z undoes bringing one in.

Back to the Usual undoes it all for that place. Hiding something never turns it off: ⌘K still finds it.
[Show Me](settings-mine)

### General
- **Open on Today:** otherwise Letters opens on your mail.
- **First tab:** the one the inbox starts on.
- **24-hour clock** and **Weeks begin on Monday:** for times everywhere, and for the calendar.
- **Show Letters in the menu bar:** and keep running when the window closes.
- **Move the icon:** the envelope in the menu bar rocks when mail comes and flies off when you send.
- **Count:** which unread conversations the number is for.
- **Show the count on the Dock icon**
- **Look for new versions**
- **Look in every 5 minutes:** after you quit.
[Show Me](settings-general)

### Accounts
- **Profiles:** accounts that belong together, each with its sound and hours.
- **Your name on messages** and **Signature,** for each account.
- **Other addresses:** the ones you can also write from.
- **Take a copy, or add one:** Export and Import, as MBOX files.
- **Sign In Again** and **Remove this account**
[Show Me](settings-accounts)

### Reading
- **Text size** and **Typeface:** for messages shown as text. The typefaces are Standard, Serif, Charter and Mono.
- **Show what mail is about:** the prices, bills, codes, packages, events and files on messages in the list.
- **Keys act on the message you point at**
- **Mark as read when opened**
- **After archiving or deleting:** open the next one, or go back to the list.
- **Fold what you’ve read:** in longer conversations.
- **Show people’s mail as designed**
- **Darken designed mail**
- **Right-click opens:** the menu or the wheel.
- **A long swipe to the right** and **A long swipe to the left:** archive, delete, read, snooze or nothing.
- **Cards over messages:** what a delivery, a bill, an order, a trip, an offer or an alert is about, drawn over it. Under it, choose which have one.
- **Maps on deliveries:** of the city it’s going to, drawn by Apple Maps. Only the city and state are asked about, never the street. Turned off, nothing is asked.
[Show Me](settings-reading)

### Writing
- **Time to call a message back:** 5 to 30 seconds.
- **Tell me if no one answers:** what new messages start with.
- **New messages go from:** when you have more than one account.
- **Mention the tone too:** says when a message may sound sharp, runs long, or doesn’t ask what it says it will.
- **Look over messages first**
- **Write from any app:** the keys for the small window.
- **Formatting**
- **Notice promises**
- **Saved replies**
- **Large files:** the folder and web address used for files too large to attach.
[Show Me](settings-writing)

### Notifications in Settings
- **Sign-in codes, People, Errors** and **Bills and trials**
- **Quiet from 10 PM to 7 AM:** only sign-in codes come through, and people and groups you mark as important.
- **Senders you always hear about:** Stop takes one off.
[Show Me](settings-notices)

### Categories in Settings
How long each category stays in the inbox, the hour each arrives at, and the senders you sorted yourself. Forget lets Letters decide again.
[Show Me](settings-sorting)

### Junk and New Senders
- **Who gets in:** only people you allow, anyone who’s written before, or everyone.
- **Pass phrase:** lets a stranger in when their mail says it.
- **Move junk for me:** when it’s sure, any suspect, or never.
- **Suspect mail:** less, normal or more.
- Senders that go straight to Junk, and senders you moved to a tab.
[Show Me](settings-junk)

### Tidying
- **Archive sign-in codes**
- **Put away alerts that fixed themselves**
- **Make checklists by itself**
- **Put offers away once they end**
- **Clear out old invitations**
- **Make it up at:** the hour of the daily digest. Below it is who’s in it, and Unmute All.
- **Save receipts as PDFs,** the folder for them, and Add Older Ones.
[Show Me](settings-tidying)

### Rules and Activity
Rules lists your rules. Activity has What Moved, with an Undo for each, and Live Server Activity. When you’ve corrected Letters, Copy List copies what it got wrong, to help make the guesses better.
[Show Me](rules)

### Privacy in Settings
- **Lock Letters**
- **Load pictures in email**
- **Company logos**
- **Old mail to keep here** and **Use at most:** how far back, and how much room it may take.
- **Check links before they open:** says when one isn’t what it seems.
- **Search inside attachments**
- **Your calendar:** shown in Calendar and beside invitations.
- **Photos from Contacts:** macOS asks you first. They stay on this Mac.
- **On this Mac:** shows the folder your mail is in.
- **Backups**
[Show Me](settings-privacy)

### AI in Settings
- **Who answers:** Claude, this Mac or another.
- **Make a brief each morning**
- **One for each mailbox:** instead of one for all of them.
- **Draft follow-ups by itself:** off unless you turn it on.
- **Make it at:** from 5 to 9 in the morning, or as soon after as Letters is open.
- **Sum up conversations on this Mac:** with the model that comes with Apple Intelligence, whoever answers the rest.
- **Model:** which Claude. A larger one is better and uses more.
[Show Me](settings-claude)

## Every key

### Change a key
Settings, Shortcuts lists every letter and every shortcut in the menus. Press the key beside one and choose another. If something has it already, the two swap. Give Something a Shortcut adds one to a menu item that has none. All Back to the Usual undoes everything.
What a button says when you point at it changes too. This help always names the keys Letters comes with.
[Show Me](settings-keys)

### Keys, one by one
These work when you aren’t typing. Settings, Shortcuts has the same list.
- **Tab, then the arrows:** from one part of the window to the next, and around inside it
- **?:** Letters Help
- **X, or ⇧F10:** everything there is to do with a message, as a right-click shows
- **T or ⌘T:** Today
- **J and K, or the arrows:** next and previous conversation
- **/ or ⌘F:** search
- **⌘⇧F:** ask your mail services too
- **⌘K:** find anything
- **⌘1 to ⌘4:** the tabs
- **C or ⌘N:** new message
- **R:** reply
- **A:** reply all
- **F:** forward
- **⌘Return:** send
- **⌘⇧Return:** send later
- **⌘⇧A:** attach files
- **/:** saved replies, while writing
- **⌘B and ⌘I:** bold and italic, while writing
- **⌃⌥M:** a new message in a small window, from any app
- **V:** reader view, on or off
- **Y:** note to yourself
- **Q:** reply later, or not
- **D:** set aside, or put back
- **W:** open the wheel, or pick what it’s toward
- **⌃⌘R:** this week’s reading
- **E:** archive
- **Delete:** move to the trash
- **⇧D or ⌘⇧Delete:** delete and block the sender
- **Z:** undo the last thing, or call a message back. ⌘Z does too
- **S:** snooze
- **U:** mark as unread
- **!:** junk, or not junk while pointing at it in Junk
- **.:** pin to the top, or not
- **N:** mute, or not
- **L:** categorize
- **M:** sum up a conversation
- **I:** everything with this person
- **B:** add to Manifest
- **⇧I:** details about a message
- **⇧J:** join the next meeting
- **H or ⌘⇧H:** show headers
- **O:** open on the web
- **Space:** Quick Look at the files
- **X:** pick what you’re pointing at
- **Pointing at a message in the list:** E, Delete, S, U and others act on it
- **⌘-click, or ⇧-click for a run:** select several
- **⌘A:** select all
- **G or ⌘G:** group by sender, or don’t
- **P or ⌘⇧P:** clear the inbox, sender by sender
- **⌘⇧C:** copy a sign-in code
- **⌘⇧I:** dictate a message, or stop
- **⌘⇧K:** talk to Letters
- **⌘⇧U:** the next profile
- **⌘⇧D:** drafts
- **⌘R:** check for mail
- **⌘⇧L:** live server activity
- **⌘⇧M:** only the message, or everything
- **⌘⇧E:** archive everything listed
- **⌃⌘L:** lock Letters
- **⌘,:** Settings
- **Esc:** close, let go or go back
In the Message and Conversation menus, ⌘⇧R replies, ⌘⇧J forwards, ⌘E archives, ⌘Delete deletes, ⌘U marks as unread, ⌘⇧Z puts back, ⌘L categorizes, ⌘I shows everything with a person, ⌘Y previews files and ⌘⇧O opens on the web. ⌘⇧N adds an account.
[Show Me](keys)

### Everything ⌘K can do
It only offers what can be done now. The ones about a message need one open or picked.
- **New Message:** starts one. **Reply, Reply All** and **Forward** answer or pass on the open one.
- **Archive, Delete, Mark as Read, Mark as Unread** and **Mark as Junk:** for the open conversation, or the ones you’ve picked.
- **Delete and Block Sender:** deletes what they have in the inbox, and blocks them.
- **Unsubscribe:** stops the list the open message is from.
- **Feeds: Sites You Follow:** stories from the sites you like.
- **Undo:** takes back the last thing you did.
- **Mute or Unmute, Pin or Unpin** and **Categorize:** for the open conversation.
- **Quick Look at the Files, Details About This Message, Show Headers** and **Everything With This Person:** more about the open conversation.
- **Reader View:** the open message as clean text. **Read Aloud, or Stop** reads it to you.
- **Note to Yourself** and **Call It Something Else:** only you see either.
- **Open the Wheel:** on the open conversation.
- **Set Aside, or Put Back** and **Reply Later, or Not:** for the open conversation, or the ones you’ve picked. **What’s Set Aside** and **The Reply Later Pile** show them, and **Answer the Reply Later Pile** goes through it.
- **Translate, or Go Back:** the open message in your Mac’s language. **Read Together** shows what you’ve picked on one page. **Copy Table for a Spreadsheet** copies the open message’s biggest table.
- **Your Week:** the last seven days, looked back on.
- **Open Message in Its Own Window:** moves what you’re writing out of the main window.
- **Templates, Save as a Template** and **Answer Their Questions:** for the message you’re writing.
- **Pins, Sent, Archive, Everything Kept** and **Trash:** the places on the left with those names.
- **Make Room:** large mail, old mail, duplicates and what’s in the trash.
- **People: Groups, Birthdays and Who’s Been Quiet**
- **Projects:** conversations that belong together, by step.
- **Calendar**
- **Sidebar: Full, Pictures or None**
- **Arrange the Sidebar:** everything wiggles, to drag into order.
- **Blocked Mail:** what’s come from people you blocked.
- **Join the Next Meeting:** opens the call that’s on, or starts within minutes.
- **Find Time for Something:** open spots for it on your calendar.
- **Find an Event:** by any words in it.
- **Settings as Text (JSON):** type your settings, save them to a file or open one.
- **Looks and Colors:** how Letters looks.
- **Unsubscribe From Several Senders:** everyone who sends you lists or junk.
- **Trips**
- **What AI Remembers**
- **Next Profile:** work, home and the like, one after another.
- **Folders and Labels:** what’s in each on the server, and new ones.
- **Privacy: Trackers Stopped:** how many, by sender.
- **Suggest a Change to This Screen:** opens a request on GitHub for you to send.
- **An Address for a Company:** makes one that shows who passed it on.
- **Show Hidden Accounts, or Hide Them:** with Touch ID or your password.
- **Links People Sent:** every link from people, on one page.
- **Search by Meaning:** mail that says what you typed in other words.
- **Dictate, or Stop** and **Talk to Letters:** say it instead of typing it.
- **Open the Scripts Folder:** for scripts of your own.
- **Make Letters the App for Email Links:** addresses on web pages start a message here.
- **Developer: What Broke**, **Your Apps, 30 Days**, **Check a Domain’s Mail Setup** and **Letters in a Terminal:** the parts of the Developer page.
- **Open in Claude Code:** the project an alert is about.
- **View Source** and **Save as .eml:** the message as it came.
- **Tune From Your Corrections:** what your corrections add up to.
- **Money and Home: Bills, Refunds, Trials**
- **Make an Event From This**
- **Breaches at Companies You Use**
- **Focus for an Hour, Focus for Two Hours** and **End Focus Hours**
- **Your Week Beside the Mail**
- **Offer Times You’re Free:** in the message you’re writing.
- **Two-Minute Sweep** and **Go Through New Mail:** one message at a time, with a clock or without.
- **Cover What I’ve Seen, or Lift:** hides what you’ve read in the inbox.
- **This Week’s Reading** and **Clips:** the week’s newsletters, and what you’ve kept from mail.
- **Add to Manifest:** puts it on a board.
- **Sum Up:** sums the open conversation up.
- **Send Later:** picks a time for the message you’re writing.
- **Check for Mail:** looks now.
- **Copy Sign-In Code:** copies the newest.
- **All Mail:** your inboxes, all together.
- **People, Invites, Other** and **All:** the tabs.
- **Group by Sender:** or stops.
- **Snoozed, Maybe Junk, Junk** and **Drafts:** where mail is kept apart.
- **Feeds: Sites You Follow, Today, Files, Subscriptions, AI Activity** and **Who Gets In:** their pages.
- **Clear the Inbox:** a sender at a time.
- **Brief Me:** makes a brief of what’s new.
- **Rules, New Rule** and **New Checklist:** see them or make one.
- **Activity** and **Live Server Activity:** what moved, and what’s being said to the servers.
- **Settings** and **Add Account**
- **Sender Logos, On or Off** and **Photos From Contacts, On or Off:** the pictures beside senders.
- **Only the Message, or Everything:** hides the rest while you read.
- **Lock Letters:** until you unlock it.
- **What’s New, Check for Updates** and **Roadmap:** this version, the next one and what’s planned.
- **Letters Help, Tutorials, Practice Inbox** and **Keyboard Shortcuts:** help.

### What’s in the menus
A menu leaves out what can’t be done now. With no message open, the items about one aren’t there.
- **Letters:** Settings…, What’s New and Check for Updates…
- **File:** New Message, New Message in a Small Window, Open Message in Its Own Window, New Checklist…, New Rule…, Check for Mail, Add Account…, Attach Files…, Dictate, or Stop, Send and Send Later…
- **Edit:** Copy Sign-In Code, Search, Search All Your Mail and Find Anything…, Talk to Letters
- **View:** the tabs (People, Invites, Other and All), Sidebar: Full, Pictures or None, Arrange the Sidebar, Group by Sender, or Don’t, Fold All Groups, Open All Groups, Cover What I’ve Seen, or Lift, Only the Message, or Everything, Focus for an Hour, Focus for Two Hours, End Focus Hours, Your Week Beside the Mail, or Not, Show Hidden Accounts, or Hide Them, and Lock Letters.
- **Go:** Today, Clear the Inbox, Two-Minute Sweep, Go Through New Mail, This Week’s Reading, Your Week, Pins, Drafts, Sent, Archive, Trash, Snoozed, Set Aside, Reply Later, Junk, Maybe Junk, Files, Feeds, Clips, Subscriptions, Join the Next Meeting, Calendar, Money and Home, Next Profile, Links People Sent, Folders and Labels, Developer, Privacy, Trips, Projects, People, Make Room, Unsubscribe From Several Senders…, Who Gets In, Rules, Activity, AI Activity and Live Server Activity.
- **Message:** Reply, Reply All, Forward, Archive, Delete, Snooze…, Undo the Last Thing, Mark as Read, Mark as Unread, Mark as Junk, Not Junk, Unsubscribe, Delete and Block Sender, Archive Everything Listed and Open the Wheel.
- **Conversation:** Sum Up, Reader View, On or Off, Read Aloud, or Stop, Translate, or Go Back, Read Together, Categorize…, Pin to the Top, or Not, Mute, or Not, Set Aside, or Put Back, Reply Later, or Not, Make an Event…, Note to Yourself…, Call It Something Else…, Everything With This Person, Quick Look at the Files, Copy Table for a Spreadsheet, Show Headers, View Source, Save as .eml and Open on the Web.
- **With Manifest on this Mac:** Add to Manifest, ⌘B.
- **With Claude Code on this Mac:** Open in Claude Code.
- **Help:** Letters Help, Tutorials, Practice Inbox, Keyboard Shortcuts, Roadmap and Suggest a Change to This Screen…
Archive Everything Listed takes every conversation in the list, not only the ones you can see. Undo brings them back.

## Fix a problem

### Mail I expected isn’t in the inbox
Look in these, in order:
- **The other tabs.** All (⌘4) has everything in the inbox.
- **Who Gets In.** Someone who isn’t on your list waits there.
- **Maybe Junk** and **Junk.**
- **Digest** and **Snoozed.**
- **Activity,** for what a rule or Letters archived. Undo puts it back.
- **Search all your mail,** which asks your mail services.
A filter at your mail service can also keep mail out of the inbox.
[Show Me](activity)

### How it’s going
Press the words at the bottom left. The top says whether everything’s working, or how many things need a look. Below it is each account and when it was last checked, any message that should have gone and hasn’t, how much mail is kept here, and when your settings were last copied. What’s wrong is in red, with a button for it.
[Show Me](live)

### An account won’t connect
Press the line at the bottom left to see what each server answered.
- **Sign in again:** the password stopped working. iCloud cancels app-specific passwords when you change your Apple Account password.
- **You appear to be offline:** check the internet connection. Letters tries again by itself.
- **Proton Mail Bridge isn’t running:** open Bridge and check that it’s signed in.
[Show Me](live)

### Google won’t let me sign in
- **Gmail didn’t accept that:** use an app password, not your usual one, or sign in with the browser.
- **Google says the company doesn’t allow it:** only its Google administrator can allow Letters.
- **Gmail wouldn’t open the account:** try again, and choose the same address in the browser as you typed in Letters.
- **All Mail is hidden from mail apps:** in Gmail’s settings, under Labels, turn on Show in IMAP for All Mail. Archiving needs it.

### A message didn’t send
It’s in Drafts, with the reason in red. Open it, put that right and press Send.
If it says it may have been sent, the connection dropped at the last moment. Look in your Sent folder on the web before you send it again.
Proton sends through Bridge. If another app is using Bridge’s port, change the SMTP port in Bridge’s settings.
[Show Me](drafts)

### I archived or deleted something by mistake
Press Z right away, or open Activity and press Undo beside it. After a deleted message has gone from your service’s trash, it can’t be brought back.
[Show Me](activity)

### A message looks wrong
Try Show Formatting or Show as Text under the sender’s name, and Load Pictures if it’s full of gaps. O opens it on the web.

### Keys do nothing
Keys such as E and J only work when you aren’t typing in a box. Press Esc or a conversation first. If a key acts on the wrong message, the mouse is resting on another one. Settings, Reading turns that off.

### No notifications
Look at Settings, Notifications, and whether it’s set to be quiet at night. Then allow Letters under Notifications in your Mac’s System Settings. After you quit Letters, they only come if it looks in every 5 minutes.
[Show Me](settings-notices)

### AI doesn’t answer
Brief Me, Ask Your Mail and the rest show up once there’s someone to answer. For Claude that’s Claude Code on this Mac, signed in. For a model of your own, its server has to be open. Settings, AI has both. AI Activity shows what went wrong with each.
[Show Me](ai)

### Contacts or calendar don’t show
macOS asks once whether Letters may look. If you said no, allow it in your Mac’s System Settings, under Privacy & Security, then turn it on again in Settings, Privacy.
[Show Me](settings-privacy)

### Letters won’t update
Updates come from GitHub, so check that this Mac is online. Letters checks that a new version is whole and signed by the same person, and leaves it out if it isn’t. If a message is about to go, wait a minute and try again.
[Show Me](news)
