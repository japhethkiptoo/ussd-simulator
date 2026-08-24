# USSD Simulator — User Guide

A guide for testing USSD menus in your browser. No installation, no phone, no airtime.

---

## What this is

It's a pretend phone. You write out what your USSD menu should say, then click
through it exactly as a customer would — dial, pick options, see each screen. When
you're done you can download a record of the whole session to attach to a bug
report or a sign-off.

Two ways to use it. Most of the time you're clicking through a menu *you* wrote,
with nothing else involved — good for designing a menu before it's built and for
showing people how it should behave. It can also dial a **real service**, if your
team has set that up for you; see *Dialling a real service* below.

---

## Opening it

Go to the address your team gave you (something like `http://ussd-sim.internal`).

Nothing to install. It works on a phone too — the phone screen appears first when
the window is narrow.

You'll see a small example menu already loaded, so you can click **Dial** straight
away and get a feel for it.

---

## The screen

Three areas, left to right:

| Area | What it's for |
|---|---|
| **Left** | Session details, your settings, and the menu you're writing |
| **Middle** | The phone — where you dial, read screens, and type selections |
| **Right** | Event log — every step, in order, with the exact data sent |

At the top right there's an **Errors** button with a count. It turns red when
something has gone wrong.

---

## Your first session

1. Click **Dial**.
2. The first screen appears on the phone.
3. Type a number (e.g. `1`) in the box and press **Enter**, or click **Send**.
4. The next screen appears. Keep going.
5. The session ends when you reach a screen that finishes, or when you click
   **Terminate**.

To start over, click **Dial** again — that begins a fresh session with a new
session key.

---

## Writing your own menu

The **Flow** box on the left is where you describe your menu. It's checked as you
type, and problems appear underneath it.

Here's a complete example — copy this over what's in the box and try it:

```yaml
entry: main
nodes:
  main:
    text: "CON Welcome to My Service\n1. Check balance\n2. Exit"
    options:
      "1": balance
      "2": bye

  balance:
    text: "CON Your balance is KES 1,200\n0. Back"
    options:
      "0": main

  bye:
    text: "END Thank you for using My Service."
```

Reading that:

- **`entry`** — the name of the first screen shown when someone dials.
- **`nodes`** — your list of screens. `main`, `balance`, and `bye` are names you
  choose; they're only used to link screens together.
- **`text`** — what the customer sees.
- **`options`** — what they can type, and which screen comes next. `"1": balance`
  means "if they type 1, go to the balance screen."

Two rules that matter:

- **Every screen's text must start with `CON ` or `END `.**
  `CON` means the menu continues and waits for input.
  `END` means the session is over. This mirrors how real USSD works.
- **`\n` starts a new line.** Keep the text inside quotes when you use it.

A screen with `END` doesn't need `options` — nothing comes after it.

### If Dial is greyed out

The menu has a problem that would break a real session. Look at the messages under
the Flow box:

| Message | Meaning |
|---|---|
| *points at undefined node 'x'* | An option leads to a screen that doesn't exist — check spelling |
| *Entry node 'x' is not defined* | The `entry` name doesn't match any screen |
| *does not start with 'CON ' or 'END '* | A screen is missing its prefix |
| Anything about indentation or mapping | The YAML layout is off — usually spacing |

Messages in **amber are warnings** — worth a look, but you can still dial. For
example, *"No path from the entry node reaches this node"* means you've written a
screen nobody can actually get to.

---

## Saving your work

Your menus are saved **in this browser**, on this computer. They're not shared with
anyone automatically, and they won't appear if you open the app on a different
machine.

| Button | What it does |
|---|---|
| **Save** | Stores your changes under the current name |
| **New** | Starts a fresh menu from a small template |
| **Delete** | Removes the selected menu |
| **Export YAML** | Downloads it as a file — use this to share it |
| **Import YAML** | Loads a file someone sent you |

To hand a menu to a colleague or a developer, use **Export YAML** and send them the
file. The same file works with the terminal version of the tool, so a developer can
run it against the real service.

---

## Saving a session for a bug report

After clicking through a session, two buttons under the phone become available:

- **Download .txt** — a readable transcript. This is the one to attach to a ticket
  or send to a QA lead.
- **Download .jsonl** — the same session as structured data, for developers.

Both are named after the session key (e.g. `SIM-20260805-0000-a3f91c.txt`), so they
match up with what a developer sees in their own logs.

---

## Dialling a real service

Under **Target gateway**, set **Adapter** to whatever your developers tell you
(`africas_talking`, `custom_post`, or `custom_get`), put their URL in **URL**, and
Dial. Screens now come from the real service, and each turn in the event log shows
how long it took and the HTTP status that came back.

While a request is out, the badge on the phone shows `•••` and the buttons are
locked — a real service takes a moment, unlike a mock menu.

Two things to know:

- **You need a URL from your team, and it has to be one this page is allowed to
  call.** Browsers refuse to call most other servers for security reasons, so your
  developers may give you a short path like `/gw/ussd` instead of a full address.
  That is normal and it is the version that works.
- **If a request fails, the error panel explains the likely reason.** "Could not
  reach…" usually means the address is wrong, the service is down, or the browser
  blocked the call — worth pasting to whoever gave you the URL. "Timed out after…"
  means the service took longer than **Timeout (s)** allows.

---

## Things that surprise people

**A wrong selection ends the session.** If you type an option that isn't on the
menu, the session stops and the error is recorded. Click **Dial** to start again.
This is how the underlying engine behaves — it's not a fault in your menu.

**Sessions expire.** Real USSD sessions time out if you take too long, and this
copies that. **Timeout in** counts down on the left; at zero it shows *expired* and
your next selection will report the timeout. Change **Timeout (s)** if you want
longer while you're working.

**Target gateway is what makes it call a real service.** Leave Adapter on `mock`
and everything stays inside your browser. Change it and Dial goes out to the URL
there — see below.

**Refreshing the page loses the current session.** Your saved menus stay, but an
in-progress session doesn't survive a reload. Download the transcript first if you
need it.

---

## Quick reference

| I want to… | Do this |
|---|---|
| Start a session | **Dial** |
| Pick a menu option | Type it, press **Enter** |
| Stop early | **Terminate** |
| Start over | **Dial** again |
| See what went wrong | **Errors** button, top right |
| Keep my changes | **Save** |
| Share a menu | **Export YAML** |
| Attach a session to a ticket | **Download .txt** |

---

## If the page won't load

If you see a red box mentioning WebAssembly, the app didn't start — that's a server
setup problem, not something you can fix. Send whoever runs the server the text in
the box; it names the likely cause.
