#!/usr/bin/env python3
"""Brings the Letters board in Manifest in line with ROADMAP.md: what's shipped is Done, what's
planned is there under its release. Nothing on the board is deleted or renamed.

  scripts/manifest.py          says what it would change
  scripts/manifest.py --write  changes it"""
import json, pathlib, re, subprocess, sys

BOARD, APP = "Letters", "/Applications/Manifest.app/Contents/MacOS/Manifest"
# Ideas that were on the board first, under names of their own, by how the roadmap's line starts.
KNOWN = {
    "Timeline view": "Follow a conversation as a timeline", "Reader view": "Reader view for newsletters", "Magazine": "Newsletter magazine",
    "Translate, on": "Translate a message", "Read aloud": "Read aloud", "Two messages side": "Side-by-side messages", "Two-minute sweep": "Two-minute sweep",
    "Inbox by effort": "Inbox by effort", "Undo a whole": "Undo a whole day", "Duplicate finder": "Duplicate finder", "Storage view": "Storage view",
    "Unsubscribe report": "Unsubscribe report", "Reply by filling": "Reply by filling in blanks", "Send when they": "Send when they usually read",
    "Emoji as you type": "Emoji and GIF picker", "Mark up a pasted": "Paste a screenshot and mark it up", "Large files": "Large files as links", "Birthdays": "Birthdays and dates from mail",
    "Offer three": "Offer three times", "Focus hours": "Focus hours", "Trip folder": "Trip folder", "Refunds owed": "Refunds owed", "Return windows": "Return windows",
    "Tax folder": "Tax folder at year end", "Warranty": "Warranty finder", "Open the failing": "Open the failing repo in Claude Code", "Deliverability": "Deliverability tester",
    "Webhook": "Webhook on a rule", "Shortcuts and AppleScript": "Shortcuts and AppleScript actions", "Alias maker": "Alias maker", "Breach alerts": "Breach alerts",
    "iPhone and iPad": "iPhone app", "Outlook and Microsoft": "Outlook, Exchange and any IMAP service", "Shared inboxes": "Shared inboxes, comments and assignments",
}


def calls(all):
    hello = [{"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": {"name": "letters", "version": "1"}}},
             {"jsonrpc": "2.0", "method": "notifications/initialized"}]
    asks = [{"jsonrpc": "2.0", "id": i + 2, "method": "tools/call", "params": {"name": n, "arguments": a}} for i, (n, a) in enumerate(all)]
    said = subprocess.run([APP, "--mcp"], input="\n".join(map(json.dumps, hello + asks)) + "\n", capture_output=True, text=True, timeout=300)
    out = {}
    for line in said.stdout.splitlines():
        try:
            x = json.loads(line)
        except ValueError:
            continue
        out[x.get("id")] = x
    for i, (n, a) in enumerate(all):
        r = out.get(i + 2)
        if not r or "error" in r or r["result"].get("isError"):
            sys.exit(f"Manifest refused {n} {json.dumps(a)[:200]}: {json.dumps(r)[:300]}")
    return [json.loads(out[i + 2]["result"]["content"][0]["text"]) if n.startswith("get_") else None for i, (n, _) in enumerate(all)]


road, stage = [], None
for line in (pathlib.Path(__file__).parent.parent / "ROADMAP.md").read_text().splitlines():
    if line.startswith("## "):
        stage = line[3:].strip()
    elif m := re.match(r"- \[(.)\] (.+)", line):
        road.append((stage, m[2].strip(), m[1] == "x"))

board = calls([("get_board", {"board": BOARD})])[0]
here = {i["name"].lower(): i for g in board["groups"] for i in g["items"]}
version = lambda s: s.replace(":", "") if re.match(r"\d", s) else None
first = lambda w: re.sub(r"[.:].*", "", w) if ": " in w else w
edits, new, seen = [], [], set()
for stage, what, done in road:
    name = next((n for k, n in KNOWN.items() if what.startswith(k)), first(what))
    if name.lower() in seen:
        name = what
    seen.add(name.lower())
    it, v = here.get(name.lower()), version(stage)
    if it is None:
        item = {"name": name, "group": "Done" if done else "Roadmap", "values": {"Project": "Letters", **({"Status": "Done"} if done else {})}}
        if ": " in what:
            item["description"] = what
        if v:
            item["version"] = v
        new.append(item)
        continue
    is_done = it["values"].get("Status") == "Done"
    e = {}
    if done and not is_done:
        e = {"group": "Done", "values": {"Status": "Done"}}
    if v and it.get("version") != v:
        e["version"] = v
    if e:
        edits.append({"board": BOARD, "item": it["id"], **e})

print(f"{len(road)} on the roadmap, {sum(d for *_, d in road)} done. {len(here)} on the board.")
print(f"{sum('group' in e for e in edits)} to mark done, {len(new)} to add ({sum(n['group'] == 'Done' for n in new)} already done).")
if "--write" in sys.argv:
    asks = []
    versions = list(dict.fromkeys(version(s) for s, *_ in road if version(s)))
    asks.append(("set_roadmap", {"project": "Letters", "versions": [{"name": v, "goal": v.split(" ", 1)[1]} for v in versions]}))
    if not any(g["name"] == "Roadmap" for g in board["groups"]) and any(n["group"] == "Roadmap" for n in new):
        asks.append(("create_group", {"board": BOARD, "name": "Roadmap"}))
    asks += [("add_items", {"board": BOARD, "items": new[i:i + 40]}) for i in range(0, len(new), 40)]
    asks += [("update_item", e) for e in edits]
    calls(asks)
    print("Written.")
