# TokWisp website

Static site for https://tokwisp.web.app. Astro, TypeScript, Tailwind. No framework runtime, no third-party requests.

```sh
npm ci
npm test && npm run check
npm run build      # runs the samples, writes dist/, copies scripts/install.sh and install.ps1, checks the pages against the CSP
npm run preview    # serves dist/ with the headers from firebase.json
```

The results on the page are generated, never typed. Run these again when the engine or the fixtures change:

```sh
npm run wasm       # crates/wasm -> src/wasm (needs wasm-bindgen-cli of the version in Cargo.lock)
npm run samples    # benchmarks/fixtures and benchmarks/results -> src/data/samples.json, src/data/benchmarks.json. Part of every build
npm run product -- ../../target/release/tokwisp    # real command output -> src/data/product.json. Use a release build, the report shows latency
```

| File in `src/data` | Source |
|---|---|
| `samples.json`, `product.json` | generated |
| `benchmarks.json` | generated. `agent` is made from `benchmarks/results/agent.json`, the report of the agent benchmark, and is `null` without it |
| `demo-analytics.json` | invented, and labelled "Demo data" on the page |
| `install.json`, `integrations.json` | written by hand, statuses follow `docs/guide/compatibility.md` |

`RELEASED` in `src/lib/site.ts` shows a notice above the header while it is `false`. A guide with a Mermaid block needs `src/assets/diagrams/<guide>.svg` with the same labels: GitHub draws the block, the site shows the file.

`npm run fonts` and `npm run brand` regenerate the font subsets and `assets/branding`.
