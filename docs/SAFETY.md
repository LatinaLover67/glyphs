# Safety and privacy

## Stopping it

| Trigger | Effect |
|---|---|
| Any mouse movement of yours over 10 px, or scrolling | The current action is cut short. The agent waits until your hand has been still for 0.45 s. If you scrolled, or an action was cut off, it looks again |
| A click or key press outside the panel | Input locks until you press *Hand back* (or for 5 seconds, if you choose that in Settings) |
| Esc twice within half a second | The task ends |
| Stop, or the shortcut | The task ends |
| The input process stops answering | It is killed, not waited for |

The lock sits in the process that sends the input, so it does not depend on the interface or the model responding.

## What needs your OK

| Kind | Examples | Can be switched off |
|---|---|---|
| Purchases | Buy, pay, subscribe, place order | No |
| Card details | Typing a card number | No |
| Sending | Send, post, submit, Enter in a chat app | Yes |
| Sharing | Share, invite, upload | Yes |
| Deleting | Delete, uninstall, format, empty the bin, typing over a whole text | Yes |
| System | Install, accept terms, any terminal command, shutting down | Yes |

Typing into a password field is refused, always. So is Alt+F4 when no window is open, because Windows then offers to shut down.

The check runs on what is really about to happen: the control under the pointer, the app in front, the text. The model also declares consequences, but its word can only make the check stricter. Everything the agent does appears as a labelled cursor on screen and as a line in the panel.

**Glyphs acts while Claude is still writing.** Every single move goes through the same check before it is made, and nothing after a refused or waiting one is carried out.

**Glyphs may press a button that Claude has not seen yet,** such as "Next" on a page that is still loading. It has to be the only one with exactly that name, and be visible and ready. Buttons that send, buy or delete ask you first, like everywhere else.

Opening an app, a website, a folder or a settings page needs no OK. The model can only open plain addresses: one with a query, a fragment or an unusual length is refused, so it cannot carry anything from your screen away in a link. Searches are opened only from your own words.

### Where this can fail

- **Labels are matched in English.** With apps in other languages, or buttons that show only an icon, approval depends on the model declaring the consequence.
- **Typing over part of a text is not noticed.** Glyphs asks when the agent selected everything with the keyboard or a *Select all* command. It does not see a part marked with the mouse.
- **Unusual wording can slip through.** A "Let's go" button that places an order looks harmless to a word list.
- **Models can be tricked.** Text on a web page can try to instruct the agent. It is told to ignore that, and consequences still need your OK, but no model resists this perfectly.

Watch it when it works near money, private messages or anything you cannot undo.

## What leaves your computer

**Claude does the thinking**, so this goes to Anthropic while a task runs, and only then:

- what you asked for, as text, and what was said earlier in the same conversation
- what you taught Glyphs that fits the request
- the files and pictures you gave it in this conversation, again with every new request
- one picture of the screen around the window in use after each step, with private apps blacked out
- what happened to its last actions, such as "the click was refused"

Whatever else is visible in that window is in the picture. Close or black out what Anthropic should not see. How Anthropic treats it follows from the settings of your Claude account, which you find at claude.ai under Settings, Privacy.

Glyphs does this through Claude Code, Anthropic's own program, unchanged. It is started without any tools, so it cannot read files or run commands on this computer; it can only answer. It saves no chats. You sign in on Anthropic's page in your browser. The sign-in is kept by that program in `%LOCALAPPDATA%\Glyphs\claude\account`; Glyphs never reads it. *Disconnect* signs out and deletes it. An API key that happens to be set on this computer is kept away from it, so nothing is billed there.

**Recordings of your voice never leave this computer.** The model that writes down what you say runs here, as a program of its own that listens only on the computer's internal address, with a password that is new for every start. What it wrote down goes to Anthropic only when it was a request, and one that needs thinking. The voice that reads the answers is made the same way, on this computer.

Besides Claude, Glyphs goes online for these only:

| What | When | Where |
|---|---|---|
| Downloading Claude Code | Once, when you press *Connect* | registry.npmjs.org. Checked against a fixed fingerprint before it is used |
| Finding the models of your plan | At the start, and once a day | Anthropic, through Claude Code. For this one greeting its usage statistics are not switched off, because it fetches the list only then. It runs in an empty folder and is told nothing about you or your requests |
| Downloading voice | Once, when you press *Download voice*. If an update of Glyphs brings another speech model, that one comes by itself | huggingface.co and github.com. Every file is checked against a fixed fingerprint before it is used |
| Downloading the natural voice | Once, by itself, when voice is set up and answers are spoken with it | huggingface.co. Checked the same way |
| Pages you ask for | "Open Google Docs", "search YouTube for cats" | Your own browser opens them. Words to look for go into the search bar of the website, or into the address for a search of the whole web |

Between tasks nobody sees your screen. While you hold the key to talk, have just called it, or write a request, Glyphs already opens the picture of the screen, so that its first look takes no time. That picture stays in the memory of this computer, no still is taken from it, and it is closed again when the panel is closed, or after half a minute without a task. The blur behind the panel is not a capture: Windows draws it, and Glyphs cannot read it. Coloured corners mark the screen being watched, and the microphone button is filled while it records.

**Glyphs only gets the files you hand it.** It cannot look for others, and it does not learn where they lie. They are read inside the panel's page, which is locked away from the rest of the computer, because a file can come from anywhere. They are kept in memory until you start a new conversation or quit. The history, if it is on, notes only their names. What a file says is treated as information; but as with web pages, no model resists every trick, and consequences still need your OK.

**While the panel is on the screen, the microphone is open only while you hold the key to talk**, or between two presses of the microphone button. It closes by itself after two minutes, in case something lies on the keyboard.

**In the system tray it is open all the time, to hear "Hey Glyphs".** Windows shows its microphone sign then. The first two seconds of what is said nearby are written down on this computer, compared with the phrase and forgotten. Nothing of it is shown, stored or sent. After a call it also takes what you say within the next five seconds, and the panel shows that it listens. If the chosen microphone gives perfect silence, another one that is plugged in listens in its place. *Come when I say "Hey Glyphs, wake up"* under Settings, Voice, switches this off, and then the microphone is closed in the tray as well.

**Glyphs asks Windows whether that one key is down.** For 0.4 seconds after it was pressed it also looks whether another key is pressed, to tell a shortcut from talking. It keeps nothing of this.

**Updates** come from one GitHub repository that is built into the app, over an encrypted connection. A download is only run if it has the published size and SHA-256 fingerprint. The fingerprint comes from the same place, and releases are not signed with a key of their own, so whoever can publish in that repository can run a program on every computer with Glyphs. Protect that account with two-factor sign-in, and let nobody else publish there. Nothing is installed while a task runs. *Update automatically* in Settings switches it off.

**The installer** does not go online itself. The app does it when you press *Connect* or *Next* on the page for the key, and each page says beforehand what is downloaded and how much. You sign in on Anthropic's page in your browser; the installer never sees the login. It installs for you alone, without administrator rights. Uninstalling leaves your settings unless you ask it to remove them, too.

**Whoever holds the key or says the phrase can give it orders.** Glyphs does not recognise whose voice it is, and hears others in the room as well. A video that says the phrase would call it, too. Approvals still need a click.

**What you taught it** is stored in plain text in `settings.json` on this computer. Do not teach it passwords.

**What it remembers.** For a task that worked, `routines.json` on this computer keeps your request, which buttons and keys it took, and what was typed, but only when those were your own words. It is plain text. Requests with a password, code, card or a long number in them are not kept, and neither is what Claude wrote. Asked with other names, it does the same steps with those, but only when each name has one clear place, exactly one file or button fits, and nothing about it has consequences. Otherwise Claude looks first. Steps that send, delete, buy, share, install or need your OK are never done from memory. You find the list under Settings, Teach, where you can forget one, all, or switch it off.

**Reminders and timed tasks** are kept in plain text in `timers.json` on this computer until they are over or you remove them. A timed task goes to Claude like any other request, at its time. You may not be there then, so everything that sends, shares, buys, deletes, installs or changes something important waits for your OK, also when you allowed it for good. It waits while the screen is locked, and after ten minutes it is not done anymore.

**Undoing is a task like any other.** Glyphs keeps a list of the steps of the last five tasks in its memory, never on the disk, and forgets it with the conversation. Where a step has an exact opposite, such as the volume, it does that. Otherwise Claude gets the list and takes the steps back by hand, with the same checks and approvals. It can miss something, so look at the result. What was sent or bought cannot be undone, and Glyphs says so itself instead of leaving that to Claude.

**Private apps.** Windows of the apps listed under Settings, Privacy are painted black before the model gets the picture, and their contents are not read. Password managers are listed from the start. Matching is by app name or window title, so check it with your own apps.

**History.** Off. If you turn it on, it is stored unencrypted on this computer and deleted after the time you pick. Screenshots are a separate switch. One thing is noted even with the history off: when a model does not answer, `errors.txt` in the history folder gets the time and the error, and nothing you said or showed. It keeps the last 100, and *Delete all* under Settings, Privacy removes it.

**Recordings.** The panel, cursor and drawings are hidden from screen recorders and calls, and from the agent. You can change that. Newer macOS capture methods may ignore this protection.

**On a Mac** the panel, cursor and drawings are hidden from the agent in the same way. After an update Glyphs gives its own permissions back, so that macOS asks you anew. It never changes those of other apps, and cannot grant itself any.

**On Linux** there is no such protection from other programs: screen recorders see Glyphs. The agent does not, because its picture is put together without the windows of Glyphs. X11 itself lets every program of yours see the screen and the keys; Glyphs does not change that.

**With Wayland** the desktop decides. GNOME and KDE ask you before Glyphs sees the screen or moves the mouse, and show a sign while it does. It keeps a note (`desktop-access.json`) so that you are not asked each time; Settings, Privacy deletes it. The permission is handed back 8 seconds after the last use. Sway, Hyprland and others give this to every program in your session, without asking. The desktop tells Glyphs that you did something, but not which key it was, so any key and any movement takes control away from it. While it types, it stops several times a second to listen; one very short press can still fall in between, a second one or the mouse does not. Where a desktop would not even tell that, Glyphs does not act at all. GNOME and KDE only let it press the keys of your own keyboard. Words with other letters go through the clipboard, which gets back what was on it right after. The optional extension for GNOME answers only to a program that has the key Glyphs made for it on this computer, and only tells about windows and brings them to the front.

## What it will not do

- Work around permission prompts, administrator dialogs, sign-in screens or CAPTCHAs.
- Control windows that run as administrator. Windows blocks it, and Glyphs does not ask to be elevated.
- Get around Wayland. It uses what the desktop offers to every program, or asks through the desktop's own question. Where there is neither, it says so and only opens things.
- Accept a spoken "yes" for an approval. A misheard word must not send an email.
