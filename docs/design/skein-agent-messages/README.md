# Agent messages mockup

## What this is

A static mockup of the Messages tab: a right-pane tab where an agent leaves
messages for the user. One HTML file, no app code, no network.

`docs/agent-messages-design.md` is authoritative. The mockup only
illustrates it. All message content is made up.

Open `agent-messages-mockup.html` in a browser or the Skein design harness.
The button at the top switches between dark and light (or add `#light` to
the address).
The fold arrows and the earlier-versions links are clickable: a click on
"N earlier versions" shows the older texts inside the card, a second click
hides them.

## The pictures

All show the same room. Every message has a key, there is one card per key,
and the card posted or updated most recently is on top.

First a small figure, "Before you open the tab": only the tab strip, with
Review active and a count of 3 on Messages. Then three frames:

1. You open the tab: the count is gone, and the three new cards of the five
   have a dot.
2. You come back later: no dots, and three cards are folded by the user to
   their header lines.
3. An update arrives while you are on the tab: the agent posted again under
   one key. That card moves to the top, is open, has a dot and has one more
   earlier version. The tab shows no count.

The dot and count rule is the version to try first and may change after use
(D26 in the design doc).

The keys in the mockup are one agent setup's choice. Skein gives no key a
meaning.

## Models not chosen

- A thread only: a corrected summary piles up as a second card.
- A pinned section plus a thread: chosen first from an earlier mockup, then
  dropped by the project owner on 2026-12-31. "Pinned" promised a fixed place
  while cards moved, and keyed and unkeyed messages were two things to learn.
- A fixed place per key: the newest update would not be on top.
