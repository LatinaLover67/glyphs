# The Glyphs website

Plain HTML, CSS and JavaScript. No packages, no cookies, nothing loaded from other servers.

| Command | What it does |
|---|---|
| `node build.mjs` | Builds the pages into `public/` |
| `node check.mjs` | Checks titles, links, alt text, contrast, weight, and that nothing private slipped in |
| `node serve.mjs` | Shows it at http://localhost:4173 with the same security headers as Vercel |

- `src/` has the pages. `src/parts/layout.html` is around each of them.
- `site.json`: `repo` ("owner/name") and `url` can stay empty on Vercel, which fills them in from the project. Set `url` after connecting your own domain only if Vercel picks the wrong one. `googleVerification` takes the code from Google Search Console.
- `vercel.json` has the security headers.
- `scene.mjs` draws the paper mountains.

## Putting it online

1. In Vercel, import the GitHub repository and set **Root Directory** to `website`. Everything else is in `vercel.json`. Each push to the main branch then publishes the site.
2. Switch on **Analytics** in the Vercel project to count visits, without cookies.
3. In [Google Search Console](https://search.google.com/search-console), add the address as a *URL prefix*, choose *HTML tag*, put the code into `googleVerification`, push, press *Verify*, and submit `sitemap.xml`.

The main button leads to the code. Once a GitHub release holds `Glyphs-Setup.exe`, set `installer` to `true` in `site.json`, and it becomes the download.
