# Code signing

A signature tells Windows who a program comes from and that nobody changed it since. Glyphs is prepared for [SignPath Foundation](https://signpath.org), which signs open source projects for free. The policy is on [the website](https://getglyphs.vercel.app/code-signing).

**Nothing is signed until the variable `SIGNPATH_ORGANIZATION_ID` exists on GitHub.** Until then every release is built and published without a signature, and says so.

## How it works

`.github/workflows/release.yml` builds each release on GitHub's machines. With signing switched on it goes like this:

1. It builds the app and hands its two programs, `Glyphs.exe` and `Uninstall Glyphs.exe`, to SignPath.
2. You approve them at SignPath. The signed ones are packed into the installer.
3. It hands in the installer, the file called `Glyphs.exe` that people download, and you approve that as well.
4. The fingerprint in `latest.json` is worked out from the signed file, and the release is published.

So each release needs **two approvals, each within two and a half hours**. After that the build gives up and publishes nothing. *Re-run all jobs* on GitHub starts it again.

`scripts/signed.ps1` looks at every file that comes back. It has to be signed by SignPath Foundation, trusted by Windows, of the right version, and apart from the signature the very program that was handed in. Otherwise nothing is published.

The part that builds and signs may only read this repository. A second part, which runs nothing but GitHub's own tools, publishes.

## Switching it on

Do this yourself, once SignPath has accepted the project. The token is a key: it goes from SignPath straight into GitHub, and nowhere else.

1. **Two-factor sign-in** has to be on, at GitHub and at SignPath. Their rules ask for it.
2. **At SignPath, in the project**
   - Its slug should be `glyphs`, and its repository `https://github.com/LatinaLover67/glyphs`.
   - Link the trusted build system *GitHub.com* to it.
   - Add two artifact configurations with these slugs: `programs`, with the text of [signing/programs.xml](signing/programs.xml), and `installer`, with the text of [signing/installer.xml](signing/installer.xml).
   - Look at the signing policy `release-signing`: you are its approver, and there is a user for the build that may submit.
   - Make an API token for that user.
3. **On GitHub**, under Settings, Secrets and variables, Actions
   - *Secrets*: `SIGNPATH_API_TOKEN`, the token.
   - *Variables*: `SIGNPATH_ORGANIZATION_ID`, the ID of your organisation at SignPath. This is the switch.
   - Only if your slugs are different: the variables `SIGNPATH_PROJECT` and `SIGNPATH_POLICY`.
4. **Publish a new version** as always, and approve it twice.
5. When it is out, set `"signed": true` in `website/site.json`, and say so in the README.

Their policy `test-signing` uses a certificate that Windows does not trust. A release with it stops at the check, which is what should happen.

To go back to unsigned releases, delete the variable `SIGNPATH_ORGANIZATION_ID`.

## What to expect

- Windows names **SignPath Foundation** as the publisher, because the certificate is theirs.
- The blue SmartScreen window does not vanish on the first day. Windows gets to know a file by how many people run it. With a signature that trust carries over to the next version.
- Copies that are installed already update to the signed version by themselves.
