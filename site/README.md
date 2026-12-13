# pytest-oxide site

Landing page and documentation, built with Astro and GSAP. Docs live in
`src/content/docs/*.md`; the sidebar is ordered by each page's `group` and `order`.

```bash
npm install
npm run dev      # http://localhost:4321
npm run build    # static output in dist/
npm run check
```

## Deploying on Vercel

Import the repository and set **Root Directory** to `site`. Vercel detects Astro.

| Variable | Purpose |
|---|---|
| `PUBLIC_REPO_URL` | GitHub link in the header and footer; defaults to the main repository |
| `PUBLIC_SITE_URL` | canonical URLs; defaults to `https://pytest-oxide.vercel.app` |

All motion respects `prefers-reduced-motion`; the HTML always shows the final state.
Benchmark numbers on the landing page come from `bench/results/` and must be updated by
hand after a new benchmark run.
