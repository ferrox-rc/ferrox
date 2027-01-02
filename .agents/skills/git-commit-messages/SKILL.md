---
name: git-commit-messages
description: Use when writing any git commit message — enforces Conventional Commits format with a mandatory WHY body, human voice, markdown formatting, source references, and work item links.
---

# Git Commit Messages

## Core Philosophy

**Git is a diary, a debugger, and a teammate.** Write every commit as if you're explaining the change to a colleague who will be debugging this code at 2am six months from now. That means explaining *why*, not restating the diff.

> "Treat Git as if it is a team member, and you are telling them why you made the changes."

The diff already shows *what* changed. The commit message explains *why it needed to change*, what problem it solved, what you tried that didn't work, and what you learned.

---

## Format

```
[#issue] <type>(<optional scope>): <subject>

<body — required, explains WHY>

Refs: <links, spec sections, docs>
Co-Authored-By: ...
```

### Type labels

`feat` · `fix` · `refactor` · `test` · `docs` · `chore` · `perf`

### Subject line rules

- Imperative mood: "add X", not "added X"
- No trailing period
- If there's a work item, prefix with `#number`: `#1234 feat: add setChannel`
- Describes **what** — the body explains **why**

---

## The Body — Required, No Exceptions

**There is no length limit.** Write as much as the change deserves. A one-liner body is almost always insufficient.

### Write WHY, not WHAT

The body is not a bullet list of the diff. It answers:

- Why was this change necessary?
- What problem or constraint forced this approach?
- What did you try that didn't work?
- What would break if this change were reverted?

**Be human.** Include frustrations and epiphanies — they are debugging aids.

> "Be human. Include your frustrations and your epiphanies."

### Use Markdown

Format the body for readability:

- `**bold**` for key decisions or terms
- `` `backticks` `` for symbol names, constants, file paths, commands
- `>` blockquotes for spec text, error messages, or quotes you're responding to
- `##` headings if the body covers multiple distinct motivations

### Cite sources

If the change was informed by a spec, datasheet, Stack Overflow answer, issue, PR, or external doc — include the link or reference:

```
The ESP32-C3's GPIO matrix requires explicit TX and RX pin assignments even
for half-duplex buses. Using a single shared constant caused the UART driver
to silently misconfigure the loopback path.

Refs: ESP32-C3 TRM §17.3 — https://...
```

For performance changes, include before/after data.

---

## Red Flags — Rewrite the Body

| What you wrote | Problem |
|----------------|---------|
| "Add `setChannel` to SmartAudio" | That's the subject line again |
| "Split `PIN_SRXL2` into TX and RX" | Describes the diff, not why it was wrong |
| Bullet list with no explanatory prose | A changelog, not a message |
| No mention of what would break without this | Future reader has no context |
| "This commit adds/fixes/refactors…" | The commit knows what it is — start with WHY |
| Perfectly professional, zero personality | Missing the frustrations and epiphanies that make history useful |

**If every sentence in your body could be produced by `git diff --stat`, delete it and start over.**

**"This commit…" is always wrong.** The reader knows it's a commit. Open with context, not ceremony.

---

## Example

```
#42 fix: use separate TX/RX pin constants for SmartAudio UART

**The problem:** `sendFrame` was reporting zero echo bytes discarded on every
call, which made it impossible to tell whether the VTX had received anything.
After an embarrassing amount of time with a logic analyzer, it turned out the
UART loopback path was misconfigured from the start.

The ESP32-C3's GPIO matrix requires explicit, separate TX and RX pin numbers
even on a half-duplex bus. The original `PIN_SMARTAUDIO = GPIO3` constant was
being passed as both TX and RX, which silently broke the echo-discard logic in
`sendFrame`. Splitting into `PIN_SMARTAUDIO_TX` and `PIN_SMARTAUDIO_RX` fixes
the loopback and makes the half-duplex wiring intent explicit in code.

This pattern was already established for SRXL2 (`PIN_SRXL2_TX` / `PIN_SRXL2_RX`)
— SmartAudio should have followed it from day one.

Refs: ESP32-C3 Technical Reference Manual §17.3 (GPIO Matrix)

Co-Authored-By: Claude Sonnet 4.6 <noreply@anthropic.com>
```

---

## Commit Scope

- Commit small, self-contained changes frequently
- There is no such thing as too many commits — only too few
- Do **not** squash history; preserve the messy, real record of how work evolved