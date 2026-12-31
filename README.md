# Glyphs

An assistant that sees your screen and uses your computer with you. Say or type what you want and watch it happen.

**[Install Glyphs](https://getglyphs.vercel.app/#start)** for Windows 11, macOS and Linux. It is free and thinks with your own Claude plan.

## Use

- **Talk:** hold your key and speak, or say "Hey Glyphs, wake up" while it is in the tray.
- **Take over:** move the mouse and it waits. Press Esc twice and it stops.
- **Stay in charge:** sending, buying, sharing and deleting wait for your *Allow*.

While it works, your requests and pictures of your screen go to Anthropic. Your voice stays on your computer. More in the [privacy policy](https://getglyphs.vercel.app/privacy).

## Build

It is one program in Rust. On Windows two helpers are in Blood.

```sh
node rust/build.mjs      # every system
npm run package          # macOS and Linux

npm install              # Windows
pwsh native/build.ps1
npm run windows
```

## Code signing policy

Not signed yet. Planned: free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org). Committer, reviewer and approver: [LatinaLover67](https://github.com/LatinaLover67). [Whole policy](https://getglyphs.vercel.app/code-signing)

[MIT](LICENSE). Independent, not affiliated with Anthropic or OpenAI.
