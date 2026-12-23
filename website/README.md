# The Glyphs website

Plain HTML, CSS and JavaScript. No packages, no cookies, nothing loaded from other servers.

| Command | What it does |
|---|---|
| `node build.mjs` | Builds the pages into `public/` |
| `node check.mjs` | Checks titles, links, alt text, contrast, weight, and that nothing private slipped in |
| `node serve.mjs` | Shows it at http://localhost:4173 with the same security headers as Vercel |

- `src/` has the pages. `src/parts/layout.html` is around each of them.
- `site.json`: `repo` ("owner/name") can stay empty on Vercel, which fills it in from the project. `url` is the address for search engines and shared links; empty, it is the one Vercel names. `googleVerification` takes the code from Google Search Console.
- `vercel.json` has the security headers.
- `src/assets/glass.js` draws the flowing colours and the glass cursor, in WebGL.

## Putting it online

1. In Vercel, import the GitHub repository and set **Root Directory** to `website`. Everything else is in `vercel.json`. Each push to the main branch then publishes the site.
2. In [Google Search Console](https://search.google.com/search-console), add the address as a *URL prefix*, choose *HTML tag*, put the code into `googleVerification`, push, press *Verify*, and submit `sitemap.xml`.

With `installer` set to `true` in `site.json`, the main button downloads `Glyphs-Setup.exe` from the newest GitHub release. With `false` it leads to the code.
