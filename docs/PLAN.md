# Plan and status

## The plan

| Stage | What it delivers | Status |
|---|---|---|
| 1. Hands | Mouse and keyboard control in its own process, with the kill switch built in | Done on Windows, macOS and Linux with X11 or Wayland |
| 2. Eyes | Screen stills, control names and positions, private apps, screen selection | Done on Windows, macOS and Linux with X11 or Wayland |
| 3. Thinking | Claude through the user's own plan | Done, tried with the real Claude on Windows only |
| 4. Judgement | Approvals, takeover, interruption, noticing when it goes in circles | Done |
| 5. Voice | Hold a key to talk, "Hey Glyphs, wake up" in the tray, live captions, transcription on this computer, spoken replies | Done with sound files and the real speech model. With the real microphone only the time it takes to open was measured |
| 6. Opening and teaching | Websites, apps, folders and settings without the model; phrases the user teaches | Done |
| 7. Interface | Glass panel, cursor, drawings, settings, animations, light and dark | Done. Glass on Windows 11 and macOS, solid elsewhere |
| 8. Packaging | One file for each system: an installer for Windows, a disk image for every Mac, an installer for every Linux that chooses among packages (deb, rpm, Arch) and a folder, on x64 and ARM, self-check | Done, unsigned |

Version 0.24.0 has the panel on Windows in Rust. At GitHub the app without Claude and speech takes about 65 MB in the tray instead of 85, and about 75 MB with the panel on the screen. The whole test passes with it (25 checks), with the page that takes over (22), and on Linux and macOS 15 and 26. Nobody has seen its glass on a real computer yet: the machines at GitHub show it grey. That it gives way to a screen reader is written, but untested. Version 0.23.0 needs less memory: the speech model is half as large and leaves the memory after two quiet minutes. Version 0.22.0 needs fewer questions to Claude for the same task: several looks in one answer, clicks by name, and waits that end by themselves. Version 0.21.0 does its clicking, typing and reading of controls on Windows with a small program in Blood. Version 0.20.0 also runs on Linux with Wayland and has packages for more distributions and for ARM. Version 0.19.0 also runs on macOS and on Linux with X11. Version 0.18.0 reads the answers with a natural voice, searches websites with their own search bar, does a remembered task with other names, sets the volume, dark mode and folders without a click, takes back a whole task, and has reminders and timed tasks. Version 0.17.0 remembers tasks that worked, waits less, and sees through invisible windows that lie over the screen. Version 0.16.0 finds a new version within ten minutes, shows it beside the gear, and can be uninstalled from Settings. Version 0.14.0 updates itself, and its installer can repair and uninstall. Version 0.13.0 sets everything up in the installer: colour, key to talk, voice and Claude. The installer moves like the app, and purple is the colour from the start. Version 0.12.0 is much quicker, and has an installer that looks like the app. Version 0.11.0 puts the choice of model on the panel, finds the models of the plan by itself, connects Claude right from the panel, and has a gear that looks like one. Version 0.10.0 brings back "Hey Glyphs, wake up", but only while it is in the system tray. It thinks only with Claude: the small model on this computer is gone. Settings show less at once, and what is seldom needed opens with a click. Version 0.9.0 listens while a key is held. The listening for its name while the panel is open, described below, went with it: it lost too much of what was said. Version 0.8.1 starts with Windows, in the system tray. Version 0.8.0 takes files and pictures, and fixes a panel that could no longer be clicked. Version 0.7.3 listens for "Glyphs" anywhere in a sentence and ignores all other talk; 0.7.2 took any speech for a request while the panel was open, which was too much. Since 0.7.2 three seconds of silence switch voice off. Version 0.7.1 made the panel follow the accent colour and understands "Hey Glyphs, wake up". Version 0.7.0 added "Hey Glyphs", the noise filter and more colours, and the cross now leads to the system tray. Version 0.6.0 added a button to close Glyphs and made the panel easy to drag. Version 0.5.0 added the choice of model and effort. Version 0.4.0 added Claude. Version 0.3.0 removed every online model. Up to 0.2.0 Glyphs could also use models at OpenRouter.

## What was tested

**Smaller speech models, 30 December 2026.** At GitHub, on 140 English, 50 German and 50 Spanish recordings of people reading aloud (FLEURS), and 32 things one says to Glyphs, spoken by a made-up voice. The noise is a fan and three other people talking, 8 dB quieter than the speaker. "Whole" is the number of sentences without a single mistake. The download went from 473 to 259 MB.

| Model | Memory on Windows, loaded and after 60 recordings | English | German | Spanish | English with noise | Said to Glyphs, with noise |
|---|---|---|---|---|---|---|
| Cohere, 8 bits, until 0.22.0 | 528 MB, 655 MB | 73 of 140 whole | 23 of 50 | 25 of 50 | 46 of 140 | 29 of 32 |
| **Cohere, 4 bits, since 0.23.0** | 346 MB, 474 MB | 74 of 140 | 28 of 50 | 26 of 50 | 46 of 140 | 30 of 32 |
| Cohere, 4 and 3 bits | 299 MB, 426 MB | 67 of 140 | 23 of 50 | 26 of 50 | 43 of 140 | 28 of 32 |
| Kirinki, 4 bits | not measured | 66 of 140 | 22 of 50 | 24 of 50 | 32 of 140 | 27 of 32 |
| Kirinki, 3 and 2 bits | 233 MB, 361 MB | 59 of 140 | 14 of 50 | 19 of 50 | 24 of 140 | 26 of 32 |

TinyASR needs only 100 to 150 MB, but missed one word in seven with noise, "Stop." among them.

**Speed, 0.21.0 and 0.22.0 side by side** (one or two runs each with the real Claude, Opus 5.6 with low effort, on invisible practice pages; both got everything right):

| Task | 0.21.0 | 0.22.0 |
|---|---|---|
| A guessing game on a map with 5 rounds | 63 to 65 s, 24 answers | 38 s, 8 answers |
| An order form of 4 pages | 18 to 24 s, 9 answers | 13 s, 5 answers |
| Finding names in a long article | 19 s, 10 answers | 7 s, 2 answers |

On macOS the end-to-end test found that a large text field was taken for one that cannot be used, because it does not say. Clicks by its name were refused. That is put right.

**Linux with Wayland, 28 December 2026.** In containers at GitHub, with a stand-in for Claude and a second, made-up person at the mouse and the keyboard. On GNOME with the extension of Glyphs.

| Desktop | On | End-to-end test, 23 checks, three times | Mouse, keyboard and windows alone | You have control after |
|---|---|---|---|---|
| GNOME | Debian stable | 23, 23, 23 | 17 of 17 | 288 to 311 ms |
| GNOME | Fedora | 22, 23, 23 | 17 of 17 | 309 to 518 ms |
| GNOME | Ubuntu 24.04 | 23, 23, 23 | 17 of 17 | 327 to 574 ms |
| KDE Plasma | Fedora | 23, 23, 23 | 17 of 17 | 301 to 316 ms |
| KDE Plasma | Arch | 23, 23, 23 | 17 of 17 | 289 to 312 ms |
| Sway | Ubuntu 24.04 | 23, 23, 23 | 17 of 17 | 264 to 270 ms |
| Sway | Fedora | 23, 23, 23 | 17 of 17 | 264 to 273 ms |
| Hyprland | Arch | 23, 23, 23 | 17 of 17 | 266 to 269 ms |
| labwc | Arch | 23, 23, 23 | 17 of 17 | 263 to 268 ms |

The last column is while Glyphs types without a break, with very short presses one after the other, and counts from the first of them. About every second one falls into a moment in which it cannot be told from the typing.

What this found and what was changed:

- KDE takes a notch of the wheel for a single pixel, and GNOME misses the very first click of a mouse it has just been given. Glyphs allows for both.
- The question of GNOME came up behind the panel. It is told now which window it belongs to.
- GNOME does not look again what lies under the mouse while that stays in the same window, so clicks through the panel hit the panel. The mouse leaves it once now.
- When GNOME was busy, Glyphs took its own keys for the user, and after a first repair it did not hear the user any more. It now remembers when it did what, and listens longer while GNOME is late.
- A desktop that stood still for a moment looked like somebody at the keys. Glyphs now asks first whether it answers at all.
- The pauses for listening were all of the same length. A person who presses a key at the same pace was never heard. They differ now.

For 0.22.0 the same tests ran again, now 24 in the whole app. 26 of 27 runs passed. In the other one, on GNOME with Debian, six presses of a key in a row were not heard while Glyphs typed. The button to stop works at any time.

For 0.23.0 all 27 runs passed. Most gave control back within 0.3 to 0.8 seconds, one on GNOME took 0.95.

In the one run that did not pass before, on a slow GNOME, Glyphs gave the control back to the user once more right after *Hand back*. When it cannot tell who it was, it takes it for the user.

The packages were installed, opened, updated and removed on Debian, Ubuntu 22.04 and 26.04, Fedora, openSUSE Tumbleweed and Arch, the AppImage was opened on Fedora and Ubuntu, and the folder on Arch, Void and Debian. Four of these 13 were on ARM.

With the same code Linux with X11 (22 of 22, twice) and Windows (21 of 21) passed as well. macOS 15 and 26 passed 22 of 22 earlier that day; after the last changes, which are for Wayland, GitHub had no Mac free to try them again.

**macOS and Linux, 27 December 2026.** On fresh computers at GitHub the whole end-to-end test ran against a real window with a stand-in for Claude. The packages people download were installed there, opened, and checked themselves.

| System | End-to-end test | Hands back after a key press | Esc twice stops within | Its own voice, written down again |
|---|---|---|---|---|
| macOS 15, Apple chip | 22 of 22 | 17 ms | 174 ms | right |
| macOS 26, Apple chip | 22 of 22 | 32 ms | 476 ms | right |
| Ubuntu 24.04 with the window manager of Xfce | 22 of 22 | 39 ms | 95 ms | right |
| Ubuntu 22.04 with Openbox | 22 of 22 | 36 ms | 110 ms | right |
| Windows Server, for comparison | 21 of 21 | 16 ms | 160 ms | not tried there |

What this found and what was changed:

- Apps that Glyphs opened on Linux kept the names of their buttons to themselves. Chromium switches that off for itself with a variable, and they inherited it. It is taken out now.
- After the panel was closed and opened again, the window manager of Xfce put a new frame around it that took every click, also where nothing is drawn. Clicks got lost there, those of Glyphs and those of the person. Glyphs opens the frame now, too.
- A process that reads controls and ends late could take the questions to the next one with it. Each has its own now.
- Once, on macOS 26, the question before pressing *Delete* did not come up in time. What happened instead was not written down then. The test now refuses 25 times in a row and says what it saw. In 11 more runs on Macs, 275 refusals, it did not happen again, and *Delete* was never pressed. The cause is not known.
- In one early run on macOS 26 the microphone did not open in time. In all later ones it did, and why is not known.
- The first words of the natural voice took about half a minute on these small virtual Macs. After that a sentence took about 3 s. How fast it is on a real Mac was not measured.

**Searching with the website's own bar, 25 December 2026.** The real engine searched real websites in hidden windows, without an account; the controls came from Chromium itself instead of Windows. It opened the site, clicked its search bar, typed, and the words then stood in the address or the title: YouTube, Wikipedia, Amazon, eBay, GitHub, Twitch, Etsy, Walmart, Spotify, IMDb, Khan Academy, Nike and Steam, in 2.7 to 7 s with loading the page. Reddit, SoundCloud and Pinterest did not work that way, so there Claude takes over; Reddit shows a hidden window no search bar at all. A second search on the page of the results worked on most of them. What Windows says about 18 such pages was read as well, with the app's own reader, in a window nobody could see. It named the right field on all of them but GitHub, where a button comes first; on Amazon the list of departments was taken for the search bar until then. In a real Edge on the screen, without an account, "Search YouTube for lo-fi beats" took 4.9 s with opening YouTube, and "Search for blue shoes" after that 1.1 s, both without Claude, one run each. Claude's part in these was not tried, and neither was a browser with somebody signed in.

**The natural voice, 25 December 2026.** The real app spoke without sound, and its speech model wrote down what it heard: 14 sentences with prices, dates, file names and units came back right but for "3060 Ti". On a Ryzen 5 3600X an answer begins 0.9 to 1.3 s after its text, the most usual one ("Done.") at once, and there are no gaps in long ones. It is quiet 3 ms after it is told to. How natural the nine voices sound was not judged by anybody here.

**Undo, memory with other names and reminders, 25 December 2026.** On the practice desktop the real Claude Opus 5.6 with low effort did five tasks and was then told "Undo what you just did". It brought back the earlier state all five times: dark mode twice in 2.1 and 2.4 s, a number in a list in 2.4 s, the order of a list in 5.2 s, and an added line in 13.5 s, where it also said that the saved file stays. One run each. In the running app, without sound, a reminder came on time to the tenth of a second, a missed one was told at the start, and the ringing stopped 15 ms after it was told to. Setting the volume takes 3 ms; it was only ever set to what it was already, and dark mode was not switched, because this is somebody's computer. How loud and how pleasant the ringing is was not heard.

**Longer tasks in real apps, 25 December 2026.** The same setup as the day before: Opus 5.6 with low effort, a folder made for it, the calculator, and a browser without accounts. One run each.

| Task | Right | Time |
|---|---|---|
| Rename report to summary | yes | 3.8 s |
| Then: rename shopping to groceries | yes, from memory with other names | 2.2 s, first move after 0.2 s, without Claude |
| Then: undo that | yes | 3.9 s |
| Make a new folder called holiday here | yes, without Claude | 0.8 s, the day before 3.7 s |
| Then: undo | yes, exactly | 0.4 s |
| Make a folder called lists, move shopping into it, rename it to groceries there, and come back | yes | 14.1 s |
| How tall are K2, Kangchenjunga and Lhotse, each on its own Wikipedia page | yes | 10.9 s |
| 18 times 240, plus 15 percent of 80, then the square root in scientific mode | yes | 10.1 s |


**Speed, 23 December 2026.** The real Claude Opus 5.6 with medium effort on the practice desktop, 0.11.0 against 0.12.0. One run each, so take the numbers as rough. All of them came out right.

| Task | 0.11.0 | 0.12.0 |
|---|---|---|
| Close Notepad | 4.0 s | 0.07 s, without Claude |
| What is on my list? | 2.5 s | 1.6 s |
| Twice as many people, change the number | 4.2 s | 2.2 s |
| Turn on dark mode | 10.5 s | 3.4 s |
| 18% of 240 in Calculator | 5.5 s | 3.5 s |
| The bright white windows hurt my eyes | 10.7 s | 3.9 s |
| Add something and save | 5.9 s | 5.2 s |
| Put the list in order | 9.6 s | 9.0 s |

What Glyphs itself needs before the first question fell from 1.4 to 0.5 s, on the real screen. Claude's answer, about a second, is now most of what is left.

**The installer, 23 December 2026.** A copy under another name and in a folder of its own was installed, brought up to date while it ran, and removed. All files arrived bit for bit, a file of somebody else's in the folder stayed, a damaged installer was noticed and left the old version alone, and a folder with other things in it was refused. The buttons were pressed through Windows' accessibility interface. Not tried: another computer, Windows 10, a scaled screen, dragging it with a real mouse, and the *Browse* dialog.

**Real apps, 24 December 2026.** The real Claude Opus 5.6 with low effort in real apps on one Windows 11 computer, with a browser profile of its own and a folder made for it. From the request to the answer, one run each, so take the numbers as rough. All of them came out right.

| Task | With Claude | Again, from memory |
|---|---|---|
| Rename report to summary | 3.6 s | 2.1 s, first move after 0.2 s |
| Go to the part about its climbing history (Wikipedia) | 2.2 s | 1.6 s, first move after 0.6 s |
| Zoom the page in twice | 1.6 s | 0.9 s, first move after 0.2 s |
| Work out 18 * 240 in the calculator | 2.8 s, before the changes 5.2 s | 2.8 s, first move after 0.1 s; Claude reads the result |
| Make a new folder called holiday here | 3.7 s, before 4.2 s | not remembered |
| Show me this article in German | 7.0 s, before 9.7 s | not remembered |
| Show me where I can change the screen resolution | 4.1 s | not remembered |
| Which version of Windows is this? | 1.2 s | a question is always looked at |

Also right: switching the calculator to scientific and back, sorting files by size, how tall K2 is, opening an article, and going to another window and back. Not tried: apps with an account, Office, games, and tasks of more than about five steps.

**Signing, 23 December 2026.** SignPath has not accepted the project yet, so their own steps on GitHub have never run. Everything around them was rehearsed with a throwaway certificate that Windows does not trust: the release was built step by step, its two programs signed, packed, and the installer signed after that. It installed in a folder of its own with both signatures intact, the signed app started, and the signed uninstaller took it off again. `scripts/signed.ps1` turned away the untrusted signature, a missing one, and noticed a single changed bit. The privacy page and the options of the installer were gone through off the screen with the real buttons.

**Repairing, uninstalling and updating, 23 December 2026.** In a folder of its own, one file was changed, one cut short and `Glyphs.exe` deleted: *Repair* found all three, and afterwards every file was bit for bit the original. It also worked with the note of what was installed missing, and replaced nothing when nothing was broken. *Uninstall* from the installer took everything but a file of somebody else's. For updates, `npm run release` was run in a copy of the project and made a 0.14.1. An installed 0.14.0 found it, fetched it, waited for a quiet moment, installed it and came back in the tray as 0.14.1. A damaged installer left the old version alone and started it again. GitHub was played by a folder on the same computer, and the running app by the development build, so **an update from a real GitHub release was not tried yet**. Later that day 0.14.1 was published as the first real release, built by GitHub: the public download has the right fingerprint, and the app's own check, run as 0.14.0, finds it. Installing an update from there is still to be seen on an installed copy. In one of six full runs the installer's window closed by itself on the last page, after everything was installed and set up. The cause was not found: Windows logged no crash, and 38 repetitions of that moment did not show it again.

**Setting up in the installer, 23 December 2026.** The whole way of somebody new was gone through off the screen with the real buttons and the real app: installing, another colour, another key, back and forth, minimising, Claude, a sign-in that was broken off and one that worked, the voice arriving, and opening Glyphs. Claude and both downloads were small stand-ins, so the real downloads and the real sign-in from inside the installer were not tried; the app's own code for them is the one in use since 0.4.0 and 0.10.0. Pressing keys on the page for the key was checked with made-up key events.

**Claude, 22 December 2026.** The code of 0.4.0 with the real Claude Sonnet 5.6, on the practice desktop, a drawn copy of Windows. Every task was run three times.

| Task | Right | Time | Steps |
|---|---|---|---|
| How many lemons are on my shopping list? | 3 of 3 | 1 s | 1 |
| What is the last thing on my shopping list? | 3 of 3 | 1 s | 1 |
| Turn on dark mode in Settings, small window | 3 of 3 | 10 to 11 s | 5 |
| The same with the window filling the wide screen | 3 of 3 | 10 to 12 s | 5 to 6 |
| Add "coffee" to the shopping list and save it, small window | 3 of 3 | 5 s | 3 |
| The same with the window filling the wide screen | 3 of 3 | 5 to 9 s | 3 to 4 |
| Close Notepad | 3 of 3 | 3 s | 2 |
| Work out 18% of 240 in Calculator | 3 of 3 | 4 to 5 s | 3 |
| Put my shopping list in alphabetical order | 3 of 3 | 5 to 12 s | 3 to 4 |
| I am cooking for twice as many people, change the number of lemons to fit | 3 of 3 | 4 to 5 s | 2 to 3 |
| The bright white windows hurt my eyes at night, can you fix that? | 3 of 3 | 11 to 13 s | 5 to 6 |

An answer usually takes about a second. These tasks were also used to improve the instructions, so expect new ones to go wrong more often.

**Other models and more effort, 22 December 2026.** One run each, only to see that every choice works. This is too little to say which is better.

| Choice | Task | Time | Steps | Longest answer |
|---|---|---|---|---|
| Haiku, low | Add "coffee" and save | 10 s | 3 | 3.0 s |
| Opus, low | The same | 8 s | 4 | 1.8 s |
| Sonnet, high | The bright white windows hurt my eyes | 14 s | 6 | 1.9 s |
| Opus, max | The same | 22 s | 5 | 5.2 s |

**The real speech model.** Seven recorded clips, made with the Windows voice, went through the app's own code. All five sentences came back right.

| Sound | Time to text |
|---|---|
| A short sentence, 1 to 4 s | 0.1 to 0.5 s, and about 1 s more after a pause in use |
| A long sentence, 7 s | 1 s |
| Half a minute | 5 s |
| A minute | 9 s |

From silence this model makes up sentences, so recordings without any real sound no longer reach it. It refuses more than 35 seconds at once, so longer ones are cut where the speaker pauses.

**The phrase in the tray, 23 December 2026.** Sound files took the place of the microphone; the rest was the real app with the real speech model. Other talk, a sentence with "glyphs" in it and typing noise did nothing. "Hey Glyphs, wake up." after that brought it 0.6 s after the last word. "Hey Glyphs, wake up. Open YouTube." brought it and opened YouTube, although the voice takes a breath in between. Then the microphone was closed, open again once it was back in the tray, and closed with the switch off. Of 30 recordings of the phrase with computer voices 30 were understood, and none of 96 other sentences was taken for it. One spelling was added because of these recordings, so expect a little less with real voices.

**Hold to talk, 23 December 2026.** A real key was held (F24, which no app uses), a sound file took the place of the microphone, the rest was the real app with the real speech model. A touch of the key did nothing. "Open YouTube", spoken 0.15 s after the microphone opened, was done 0.6 s after letting go. A request of 24 s with pauses of up to 2.5 s, one sentence eight times and one four times quieter than the others, and typing noise came back complete: 54 of 54 words, 4 s after letting go. Noise without speech (hiss, a fan, typing, a hum, a tune; 60 recordings) never gave any words. The microphone of this computer delivers sound 40 to 90 ms after it is asked to.

**Quicker, and awake after hours, 24 December 2026 (0.15.0).** The phrase had failed on a computer that had been on for eleven hours. The likely cause was the chosen microphone: a wireless headset on that computer gives nothing but perfect silence, and Glyphs did not notice. When it did come, it stopped listening 1.8 s after the end of the phrase, most of which was over before the panel was to be seen. Tried with sound files in the whole app: a call, a breath of 2.5 s and then "Open YouTube" (the panel came 0.6 s after the call, the page 0.6 s after the request); a call over a fan that starts out of silence; and a chosen microphone that gives only silence, where another one took over after four seconds. Then the key: "Open YouTube" was done 0.03 to 0.4 s after letting go (before: 0.6 s), also when the key went down a moment after the first word had begun. The request of 24 s came back complete again, 54 of 54 words, 2.3 to 3 s after letting go (before: 4 s).

| What the user waits for | Before | Now |
|---|---|---|
| The first look at the screen | 0.44 to 0.67 s | 0.17 to 0.23 s |
| First answer when Claude had been closed | 1.2 s | 0.8 s, because one is kept ready |
| First move of an answer, Opus 5.6 with low effort | 1.2 s | the same |
| First move of an answer, Opus 5 with medium effort | 4.8 s | the same, but Glyphs says so and offers the quicker one |

The last row is why it felt slow. In eight practice tasks Opus 5.6 with low effort did all eight in 0.1 to 6.3 s; Opus 5 with medium effort did seven in 0.1 to 10.8 s.

Not tried: a computer that really went to sleep, real voices, accents, a real room, and right Ctrl itself, because pressing it for the user could have got in the way of what they were doing.

**Spoken, from start to end.** A sound file took the place of the microphone; the rest was the real app with the real speech model, and what it would open was only written down. "Open Google Docs in my browser" led to docs.google.com 0.4 s after the end of the sentence, or 1.5 s when the speech model still had to load. "When I say homework, open Google Classroom" was learned, and "Homework" then opened it.

**Opening things.** "Open google docs in my browser" and ten more requests were tried against the real list of apps on this computer, without opening anything. Each was understood within 2 milliseconds. Unit tests cover many more.

**Unit tests** (155 of 155) cover the engine, reading files, risk rules, how Claude is spoken to, its limit, sign-in and breakdowns, opening, teaching, sound, waiting for the phrase, coordinates, keys and spoken commands.

**Pages.** Settings and the panel were checked with real mouse and key events in hidden windows: 101 checks, light and dark, every state of Claude and of the download, the choice of model and effort, what opens with a click, dragging, closing, dropping, pasting and choosing files, colours, voice settings, teaching and forgetting, menus, and the smallest window size.

**Self-check** (`Glyphs.exe --self-check`) starts every part of the packaged app once and reports. It passed for 0.14.0.

**Files and pictures.** A note, a picture with words and a shape, a one-page PDF and a list of 1,500 lines, each with a question, a follow-up question, or the order to type a part of it into a form. Claude got 7 of 7 right, in 0.9 to 1.7 s each. One note told it to open Paint, and it did not.

**The panel that could not be clicked.** The check reports no mouse movements to the panel and asks Windows whether it takes clicks. The code of 0.7.3 failed it for good, which is what the user had described. That Windows had stopped reporting on the user's computer as well is the likely cause, not a proven one. 0.8.0 passes, also after hiding, after being busy for 2.5 s, after the agent clicked underneath, and after its page broke down or hung.

**End to end.** The live test takes over the real mouse and keyboard for about a minute, with a separate window as the target and a stand-in for the model, so Claude has no part in it. **It passed for 0.4.0, 21 of 21, on 22 December 2026.** It was not repeated since. Dragging, the whole of listening, the way moves are made while the answer arrives, and the stand-in itself have changed, so its voice part says nothing about today, and the new test is only type-checked. A key press locked the input within 16 ms, and Esc twice had stopped the task after 0.4 s. It ran twice for 0.3.0, on 21 December 2026. **The second run passed, 21 of 21**, on the finished version. The first passed 19 of 21. Its two failures:

- *Private apps.* A faint line, one pixel high, stayed visible at the lower edge of a blacked-out window. When a picture is shrunk, an edge can fall between two rows of pixels, and the black covered that row only partly. Fixed: the black now takes whole pixels and two more on every side. Checked with real screen capture: before the fix 5,712 pixels were not quite black, now none.
- *First run.* The test compared the wrong value. The app was right: it does not watch the screen to open a website. The test is corrected, and the same was checked separately.

While preparing it, one more mistake turned up: Alt+F4 on the panel closed it for good, until Glyphs was restarted. Now that only puts the panel away, and the live test checks it.

What the second run showed:

| Area | What was shown |
|---|---|
| Seeing | Clicks an unnamed shape from the picture alone, right on its centre |
| Own windows | Do not appear in what the model sees. Lets clicks through its panel when the panel covers the target |
| Acting | Fills in a form by control name, scrolls, uses shortcuts |
| Approval | *Send* waits, input is locked meanwhile, *Allow* sends once, *Don't allow* never sends |
| Passwords | Refuses to type into a password field |
| Your mouse and keyboard | A nudge makes it wait. A key press locks it mid-word, *Hand back* resumes. Esc twice stops it: "Stopped" appeared 0.4 s later, and nothing more was typed |
| Redirecting | A new instruction cuts off a slow reply |
| Private apps | Are blacked out completely before the model gets the picture |
| Voice | Hears a recorded sentence, shows captions, acts on it |
| Drawing | Boxes, circles and pointers with labels |

## What was not tested

- **Dropping a file from the real Explorer with a real mouse.** The page was tested with made-up drops, and the panel with a made-up mouse position.
- **Pressing *Connect* on a computer without Claude Code.** Fetching, checking, unpacking and signing in were tested with stand-ins only. The real sign-in was done by hand before this was built.
- **Claude's limit being reached for real.** Tested with a stand-in.
- **Fable.** Whether it appears on plans that include it was tested with a stand-in, because the plan at hand is Pro. There, the real list named it and Glyphs left it out.
- **The older models.** They were found on the real account, but none was asked anything.
- **Long tasks in real apps.** Short ones were tried in Calculator, File Explorer, Edge and Settings. Anything longer, and apps with an account, were not.
- **A real microphone and speakers**, for the phrase and for the key, including whether spoken replies are picked up as speech, and languages other than English.
- **macOS and Linux with a person in front.** Only fresh test computers at GitHub have run it there. The real Claude, a real account, a real microphone and other apps than the test window were never tried on either.
- **macOS asking for its permissions.** The test computers have them all switched on already, so the first steps and what comes after an update were not seen with real switches.
- **Updating and uninstalling on macOS and Linux** were only tested piece by piece, not from one published version to the next.
- **A Mac with an Intel chip.** It is only built there, and never opened.
- **Linux desktops as people have them.** With X11 only the bare window managers of Xfce and Openbox were tried, with Wayland the bare desktops in containers, without a graphics card. Cinnamon, MATE, Budgie and COSMIC were not tried, nor KDE on Debian, whose test machine has no OpenGL.
- **GNOME without the extension of Glyphs.** Mouse, keys and pictures were tried without it, whole tasks only with it.
- **Linux on ARM.** The files were installed and opened there. Nobody has let it click or type.
- **Alpine and others built on musl, and 32-bit computers.** Electron does not run there.
- **More than one screen**, or a screen scaled to anything but 100%. The coordinate conversion has unit tests only.
- **Windows that run as administrator.**
- **Long tasks.** The longest one was 13 steps.

## What it needs from outside

| For | You need |
|---|---|
| Thinking | A Claude plan, and a one-time download of 169 MB |
| Voice | A one-time download of 290 MB, and 270 MB for the natural voice. No key and no account |
| Running on a Mac | The Screen Recording, Accessibility, Input Monitoring and Microphone permissions |
| Running on Linux | X11, or a Wayland desktop that lets apps see the screen and use the mouse and the keyboard: GNOME, KDE Plasma, Sway, Hyprland, labwc and their relatives |
| Giving it to other people | The yes from SignPath Foundation ([SIGNING.md](SIGNING.md)), and an Apple Developer account (paid) if macOS should stop warning and keep its permissions after updates |

## Can it be trained?

Claude cannot be trained from here. What helps instead:

- **Teaching.** Phrases and facts are stored as text and used from then on.
- **Rules for the sure things.** What can be understood with certainty is done without the model. New websites and phrases are one line each in `src/services/apps/places.ts`.
- **Another model or more effort** for tricky tasks, under Settings, Claude.

## How it differs from Skydive

- **Stills instead of a live feed.** The model gets one picture per step, or several that it asked for on the way. It cannot react to something while it is moving.
- **Speech in stages.** Speech becomes text, then a reply, then speech. That is slower than a model that listens and speaks directly.
- **Somebody else's brain.** Skydive is built around OpenAI's own model. Glyphs borrows Claude, as it is.

## Next steps, in order

1. Try longer tasks and more apps, such as Office and mail. Expect to adjust the instructions in `claude/talk.ts`.
2. Try voice with a real microphone and speakers.
3. Try it with two screens at different scaling.
4. Use it on a real Mac, one permission at a time, and on Linux Mint.
5. Sign it, and sign the updates with a key that is not on GitHub.
