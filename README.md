# Glyphs

A desktop assistant that sees your screen and works alongside you. Talk or type. It looks at the screen, moves its own cursor, clicks, types, scrolls, switches apps, draws on the screen to show you things, and gives way the moment you touch the mouse.

It thinks with Claude, through your own Claude plan: no key and no extra cost. You only ever talk to Glyphs. Independent project, inspired by OpenAI's Skydive. Not affiliated with OpenAI or Anthropic.

## Start

| For | Download |
|---|---|
| Windows 11 | **[Glyphs.exe](https://github.com/LatinaLover67/glyphs/releases/latest/download/Glyphs.exe)** |
| macOS 13 or newer, Apple chip | **[Glyphs-mac-arm64.dmg](https://github.com/LatinaLover67/glyphs/releases/latest/download/Glyphs-mac-arm64.dmg)** |
| macOS 13 or newer, Intel chip, without voice | [Glyphs-mac-x64.dmg](https://github.com/LatinaLover67/glyphs/releases/latest/download/Glyphs-mac-x64.dmg) |
| Ubuntu, Debian, Linux Mint, Pop!_OS | **[x64](https://github.com/LatinaLover67/glyphs/releases/latest/download/Glyphs-linux-x64.deb)** · [ARM](https://github.com/LatinaLover67/glyphs/releases/latest/download/Glyphs-linux-arm64.deb) |
| Fedora, openSUSE | **[x64](https://github.com/LatinaLover67/glyphs/releases/latest/download/Glyphs-linux-x64.rpm)** · [ARM](https://github.com/LatinaLover67/glyphs/releases/latest/download/Glyphs-linux-arm64.rpm) |
| Arch, Manjaro, EndeavourOS | **[x64](https://github.com/LatinaLover67/glyphs/releases/latest/download/Glyphs-linux-x64.pkg.tar.zst)** |
| Other [Linux](#on-linux), one file | [x64](https://github.com/LatinaLover67/glyphs/releases/latest/download/Glyphs-linux-x64.AppImage) · [ARM](https://github.com/LatinaLover67/glyphs/releases/latest/download/Glyphs-linux-arm64.AppImage) |
| Other Linux, as a folder | [x64](https://github.com/LatinaLover67/glyphs/releases/latest/download/Glyphs-linux-x64.tar.gz) · [ARM](https://github.com/LatinaLover67/glyphs/releases/latest/download/Glyphs-linux-arm64.tar.gz) |

Or see the [website](https://getglyphs.vercel.app). You need your own Claude plan. Windows and macOS may warn you when you open it, because it is not code-signed yet: see the [code signing policy](#code-signing-policy).

It sets everything up with you, on Windows in the installer, on [macOS](#on-a-mac) and [Linux](#on-linux) when you open it for the first time:

1. **Your colour**, for the cursor and the light. Purple is chosen already.
2. **The key you hold to talk.** Click one or press it. *Next* also downloads what writes down your words on this computer, 504 MB, once. A natural voice for the answers follows by itself, 270 MB. *Without voice* leaves both out.
3. **Claude.** *Connect* fetches Claude Code once, 169 MB, and opens Anthropic's page, where you sign in with your Claude plan. The rest happens by itself, also finding the models your plan includes.

After that Glyphs is ready. What you skip can be done later in its settings.

### On Windows

Run `Glyphs.exe` and press *Install*. It needs no administrator rights, brings an older Glyphs up to date, and keeps your settings. If Claude is connected already, it asks nothing after an update; *Change setup* goes through the steps again. *Options* has the folder and a desktop shortcut.

If Glyphs is installed already, `Glyphs.exe` offers two things:

- **Repair** checks every file, replaces the broken ones and renews the shortcuts. Your settings stay.
- **Uninstall** takes Glyphs off the computer. Your settings stay unless you switch on *Remove my settings, too*. *Uninstall* in Settings, App, and the list of installed apps in Windows do the same.

### On a Mac

1. Open the `.dmg` and drag Glyphs to *Applications*.
2. Open it. macOS says that it cannot check it, because an Apple certificate costs money every year. Close that, go to System Settings, Privacy & Security, and press *Open Anyway* at the bottom. That is needed once for each version you download yourself.
3. Glyphs asks for three permissions: Accessibility to click and type, Screen Recording to see, Input Monitoring to notice when you take over. macOS adds the microphone when you first talk. You switch them on in System Settings, and Glyphs has to be opened again after Screen Recording.

**After each update macOS asks for these permissions again**, for the same reason. So on a Mac Glyphs does not update by itself: it shows the button, and you choose when.

*Uninstall* is in Settings, App. It moves Glyphs to the bin and asks whether your settings go, too.

### On Linux

It works with X11 and with Wayland.

| Desktop | What to expect |
|---|---|
| Any desktop with X11 | Nothing is asked |
| GNOME and KDE Plasma with Wayland | The desktop asks once whether Glyphs may see the screen and use the mouse and the keyboard. In GNOME switch on *Allow Remote Interaction*, too. Settings, Privacy takes it back |
| Sway, Hyprland, labwc, river, Wayfire and their relatives with Wayland | Nothing is asked |
| A desktop that offers none of this | Glyphs says so, and still opens websites and apps |

On Wayland, any key you press takes control at once, because the desktop does not say which key it was. While it types, a very short press can be missed; press again or move the mouse. For GNOME there is a small extension that tells Glyphs which windows are open; Glyphs offers it in Settings. Without it Glyphs goes by the picture alone and cannot read buttons by their names. On Sway and KDE an app that fills the whole screen covers the panel; questions still come to the front. On Sway and its relatives with an Xwayland older than 24.1, Glyphs explains in words instead of drawing on the screen. The clipboard history of KDE keeps words that Glyphs pastes.

- **Package:** open the file, or run `sudo apt install ./Glyphs-linux-x64.deb`, `sudo dnf install ./Glyphs-linux-x64.rpm`, `sudo zypper install --allow-unsigned-rpm ./Glyphs-linux-x64.rpm` or `sudo pacman -U Glyphs-linux-x64.pkg.tar.zst`. Updates come with the button beside the gear and ask for your password.
- **AppImage:** allow it to run (`chmod +x`), then open it. It updates itself. Ubuntu 23.10 and newer do not let it protect itself the way it needs, so take the package there.
- **Folder:** unpack the `.tar.gz` where you like and start `glyphs` in it. It updates itself, too.

The oldest Linux it was tried on is Ubuntu 22.04. Alpine and others built on musl are left out, because Electron does not run there. So are 32-bit computers.

The panel is solid instead of glass. *Uninstall* is in Settings, App.

## Updates

The installed Glyphs looks for a new version when it starts, every ten minutes, when you open the panel and when the computer wakes up. It fetches it at once, and a round button with an arrow appears beside the gear: one press installs it. Otherwise it installs itself while you are not using it: no task, no voice, Settings closed, and the panel closed or empty with nobody at the computer. After a conversation it waits ten minutes, because that ends with it. Glyphs is gone for a few seconds and comes back the way it was. If that does not work, the button turns grey and leads to Settings, App, which has *Update now* and says what went wrong. *Update automatically* switches it off there.

**To publish a new version:**

1. Run `npm run release`. It raises the version in `package.json`, runs the checks and builds the installer into `release\publish`, to try it.
2. Commit and push to `main`. GitHub sees the higher number, runs the same checks, builds the installer from that code and publishes the release (`.github/workflows/release.yml`).

Code pushed without a higher number updates nobody. In a copy of this repository, put its name into `package.json` first, as `"updates": "owner/repository"`: that is where the app looks.

**macOS and Linux** are described [above](#on-a-mac). GitHub builds their files in the same step, each on the system it is for.

**To build it yourself**, with [Node](https://nodejs.org) 24 or newer on Windows 11, these make `release\Glyphs.exe`:

```powershell
npm install
npm run package
npm run installer
```

`release\Glyphs-win32-x64\Glyphs.exe` runs as it is, too, without being installed. Then *Connect* is on the panel, and the voice under Settings, Voice.

Windows may show a SmartScreen warning because neither is code-signed. On a Mac or Linux it is `npm install` and `node scripts/pack.mjs`, which puts everything into `release/publish`.

**Begin with something small.** For example, "Open Google Docs in my browser" or "Turn on dark mode in Settings".

`Ctrl+Shift+Space`, on a Mac `Cmd+Shift+Space`, opens the panel. While a task runs, the same keys stop it.

The cross on the panel puts Glyphs in the system tray. **Say "Hey Glyphs, wake up"** and it comes back, and so it does with Ctrl+Shift+Space or a click on the tray icon. You can go on in the same breath: "Hey Glyphs, wake up. Open YouTube." Or wait until it is there: it then listens for five more seconds, and the wave moves when it hears you. It listens for this only while it is in the tray, and Windows shows its microphone sign then. The switch is under Settings, Voice. *Quit* is in the tray menu and under Settings, App.

**To talk, hold the key you chose**, in any app. Without a choice it is the right Ctrl key, on a Mac the right Option key. Say what you want, and let go when you are done. Everything in between counts, pauses and quiet words included, and the panel shows what it understood. A short touch of the key does nothing, and neither do shortcuts such as Ctrl and C. The microphone button does the same with two presses: one to begin, one when you are done.

Another key can be chosen under Settings, Voice. If a game or another app uses right Ctrl, take one of the F keys. While the panel is on the screen, the microphone is closed whenever you are not talking.

**If the chosen microphone gives nothing at all**, such as a wireless headset that is switched off, Glyphs listens with another one that is plugged in, and tells you so the next time you hold the key. It passes over the ones Windows lists as Bluetooth, because opening one would spoil the sound of your music.

Glyphs starts with Windows and waits in the system tray, so the phrase, the key to talk and the shortcut work right away. *Start with Windows* under Settings, App, turns that off.

The accent colour, a colour for its cursor, light or dark, and animations are under Settings, App. Animations are on even if Windows' own *Animation effects* are off; choose *Match the system* to follow Windows. The glass needs Windows 11 or macOS; without it the panel is solid.

## What it runs on

| Model | Job | Uses |
|---|---|---|
| Claude, by Anthropic: Opus with low effort at first, or any other model your plan includes | Looks at the screen and decides what to do | Your Claude plan, and about 100 MB of memory all the time |
| Kokoro, 82 million parameters | Reads the answers aloud, in English | The processor for a moment, and about 0.6 GB of memory until ten minutes after its last words |
| Cohere Transcribe 2.0 Nano | Writes down what you say, in 14 languages | The processor and about 0.6 GB of memory, all the time while it waits for "Hey Glyphs" |

- **An answer takes about a second**, and Glyphs begins to act while the rest of it is still arriving. It plans several steps ahead, looks at several places in one go, and presses what it expects next as soon as it appears. On the practice desktop most tasks took 2 to 5 seconds. What needs no thinking, such as "scroll down" or "close this window", is done at once. When the model and effort you chose keep you waiting, Glyphs says so once and offers a quicker choice.
- **Model and effort are yours to choose.** The model is next to the gear on the panel; all of them, older ones too, and the effort are under Settings, Claude. Opus with low effort is the start: here it answered sooner than Sonnet and Haiku, which think first. It also uses up your limit sooner than they do. More effort can help with tricky tasks. Fable shows up on Max, Ultra and Enterprise plans. On Pro it would be paid for with usage credits, so Glyphs leaves it out there. It also leaves it out on Team plans, where it cannot tell whether your seat includes it.
- **Your requests, the files you give it, and pictures of your screen go to Anthropic** while a task runs. See [docs/SAFETY.md](docs/SAFETY.md).
- **It counts towards the limit of your plan**, the same one you use in the Claude app. 33 short tasks with Sonnet took about 3% of the five-hour limit of a Pro plan; Opus takes more. At the limit Glyphs says until when, and stops thinking until then. What needs no thinking, such as opening a website, still works. It never starts use that costs extra.
- **It is meant for your own plan on your own computer.** Anthropic does not allow offering its sign-in in a product for other people.

**Claude cannot do the listening.** Its models take text and pictures, not sound. So the small speech model stays on this computer. While "Hey Glyphs" is on, it stays in the memory, so that it understands you at once even after hours. Otherwise, and on computers with less than 8 GB of memory, it leaves ten minutes after its last use.

**The answers are read by a natural voice.** It is made on this computer, too, and nothing of what it says goes anywhere. It begins after about a second. Settings, Voice has nine of them, and the one of Windows, which speaks at once but sounds like a machine. The natural ones know only English; an answer in another language is read by the one of Windows. *Speak aloud* there turns it off.

**No model on this computer watches the screen.** One that could was built in up to 0.9.0: it took about 4 seconds for each answer and failed at harder tasks, where Claude takes about 1.2.

## Giving it files and pictures

Drop them on the panel, paste them, or press the paper clip. They wait above the text field until you send them, with or without words: "sum this up", "what is wrong in this screenshot", "type the second paragraph into my document". A spoken request takes them along too.

- **Text:** .txt, .md, .csv, .json, code and any other plain text, and the words in Word, PowerPoint, Excel and OpenDocument files. Not the old .doc, .xls and .ppt.
- **Pictures:** JPG, PNG, WebP, GIF, BMP and AVIF. Not HEIC, the format of iPhone photos.
- **PDF:** up to 10 MB, and not when it is protected.

Up to 8 at a time, 25 MB each. Of a very long text, Claude gets the first 100,000 characters. Glyphs remembers what you gave it until you start a new conversation. The files themselves are never changed.

## Opening things

Glyphs opens these itself, without the model and without clicking around:

- websites: "open Google Docs in my browser", "go to github.com"
- something new: "open a new Google doc"
- searches: "search YouTube for lo-fi", "search Amazon for a red lamp", or just "search for a red lamp" when such a website is in front
- apps: "open Spotify and Notepad"
- folders and settings pages: "open my downloads", "open the sound settings"

Websites open in your default browser, where you are already signed in.

**On a website it uses the search bar of the website itself**: it clicks it, types your words and presses Enter, as you would. When it cannot find one, Claude looks for it. Only a search of the whole web, such as "google black tea", opens the results right away.

It also does these at once, in the window in front: scroll, go to the top or bottom, back, forward, reload, new tab, zoom, copy, paste, undo, select all, save, full screen, "put it on the left", close this window, show the desktop, next song, "press Ctrl+S", and `type "hello"`. In a browser also "find black tea on this page".

And without touching the mouse at all:

- "set the volume to 30", "mute"
- "turn on dark mode"
- "make a new folder called Trip on my desktop"
- "take a screenshot", "lock my computer"
- "what is 18 times 240", "what time is it"

## Reminders and timed tasks

- "Remind me at 5 to call Mom", "remind me tomorrow morning about the dentist"
- "Set a timer for 10 minutes", "set an alarm for 7 am", and "snooze" when it rings
- "Open my homework every weekday at 4", "turn on night light at 9 pm"
- "What reminders do I have?", "cancel the reminder to call Mom"

Glyphs says the exact time back, so you notice a misunderstanding. When the time comes, the panel appears and rings. The computer has to be on; Glyphs in the tray is enough. A reminder that was missed is shown as soon as the computer is back. A task that is more than ten minutes late is not done anymore, only mentioned. Before a timed task sends, buys, deletes or changes anything important, it asks you, even if you allowed that for good. All of them are under Settings, Teach.

## Taking it back

Say "undo that", "undo everything you just did", or press *Undo* under the answer. Glyphs takes back its whole last task, step by step, and says what cannot be taken back, such as a message that was sent. Plain "undo" does the same for two minutes after a task; later it is the undo of the app in front. It knows the last five tasks of the conversation.

## Teaching it

Tell it what you mean by your words, in the chat or under Settings, Teach:

- "When I say homework, open Google Classroom."
- "Remember that my notes are in Notepad."

It keeps what you teach on this computer and uses it from then on. This does not change Claude itself.

Tasks that worked are remembered as well. Ask for the same thing again and Glyphs begins at once, with the steps from last time. Other names work as well: after "rename report to summary", it can do "rename notes to ideas" at once. It checks that every button is there and in the same state, and asks Claude as soon as something is different. If it got one wrong, say "no, wrong". Sending, deleting, buying and the like are never done from memory. Under Settings, Teach you can see what it remembers, forget it, or switch this off.

## Staying in control

| You do this | It does this |
|---|---|
| Move the mouse | Waits until your hand is still, looks again, carries on |
| Click or type in another window | Locks its input at once and waits for *Hand back* |
| Press Esc twice, the shortcut, or Stop | Stops the task |
| Type or say something new | Drops what it was doing and follows the new direction |

Sending, buying, sharing, deleting, installing and running commands wait for you to press *Allow*. Purchases and card details always ask. It refuses to type into password fields. A spoken "yes" does not count as approval.

More in [docs/SAFETY.md](docs/SAFETY.md).

## What to know before relying on it

- **Real apps.** It was tried with fourteen small tasks in Calculator, File Explorer, Edge and Settings on one Windows 11 computer, and all of them came out right. Bigger tasks and other apps have had little testing.
- **Sight.** The model gets still pictures, one after each step. OpenAI describes Skydive as watching a continuous live feed. This app does not do that. It will miss things that appear and vanish between pictures.
- **macOS and Linux are new.** There it was only tried by machines: on fresh macOS 15 and macOS 26 computers at GitHub, and on Linux with X11 and with GNOME, KDE Plasma, Sway, Hyprland and labwc on Wayland. There it clicks, types, scrolls, asks and stops in a test window. Nobody has used it on a Mac or a Linux computer of their own yet, and the files for ARM were only installed and opened. If something is off, please [say so](https://github.com/LatinaLover67/glyphs/issues).
- **Administrator windows.** Windows does not let normal apps control them. Glyphs says so and leaves them to you.

Everything that was and was not verified is in [docs/PLAN.md](docs/PLAN.md).

## Work on it

Needs Node 24 or newer. A portable copy is in `.tools\node`; to use it in a terminal:

```powershell
$env:Path = "$PWD\.tools\node;$env:Path"
```

| Command | What it does |
|---|---|
| `npm install` | Installs packages. If Electron is missing afterwards, run `node node_modules/electron/install.js` |
| `npm start` | Builds and runs |
| `npm run check` | Type check |
| `npm test` | Unit tests, no screen needed |
| `npm run test:e2e` | Drives a real window with the real mouse and keyboard. Covers the main screen for about a minute. On macOS and Linux: `bash test/e2e/run.sh` |
| `npm run package` | Makes the standalone app in `release\` |
| `node scripts/pack.mjs` | Makes the files to download, on macOS and Linux |
| `npm run installer` | Makes `release\Glyphs.exe` out of the packaged app, on Windows |
| `npm run release` | Makes the next version, ready to publish in `release\publish`. `npm run release -- 1.0.0` sets the number |
| `Glyphs.exe --self-check` | Checks each part on this computer and quits |

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how it is put together
- [docs/DEPENDENCIES.md](docs/DEPENDENCIES.md): everything it uses from outside
- [docs/SAFETY.md](docs/SAFETY.md): safety, privacy and their limits
- [docs/PLAN.md](docs/PLAN.md): plan, status and next steps

The website is in [website/](website/README.md).

## Code signing policy

Glyphs is not signed yet. It is being prepared for the SignPath Foundation, and this applies as soon as they have accepted it:

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- Committers and reviewers: [LatinaLover67](https://github.com/LatinaLover67)
- Approvers: [LatinaLover67](https://github.com/LatinaLover67)
- Privacy policy: [getglyphs.vercel.app/privacy](https://getglyphs.vercel.app/privacy). It says what goes to Anthropic during a task, which other services the app connects to, and how to switch that off.

The whole policy is on [the website](https://getglyphs.vercel.app/code-signing), and how it is set up is in [docs/SIGNING.md](docs/SIGNING.md).

## Licence

[MIT](LICENSE). The font, Instrument Sans, is under the SIL Open Font License. Security problems: see [SECURITY.md](SECURITY.md).
