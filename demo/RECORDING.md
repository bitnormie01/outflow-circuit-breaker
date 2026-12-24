# Outflow Circuit Breaker recording

Run from this folder with Node 22+, Python 3.10–3.13, FFmpeg with libx264, AAC and subtitles, and FFprobe in PATH. The first run downloads the browser and Kokoro model. The app is public and the examples require no signing keys.

```sh
npm ci
node browser.mjs
node record.mjs --check
node run.mjs produce --speed 1.1
```

The [call sheet](../docs/demo/2026-12-24-demo-script.md) contains the approved words, shots and QC log. Astra 6.2 generated plan.json from its pre-flight revision, before the take and QC entries. To regenerate after an approved script edit, run the kit's plan_from_script.py with --script ../docs/demo/2026-12-24-demo-script.md --out plan.json.

The recorder opens the public app in a fresh context. The helper align.py compares the raw title frames with the title screenshot to correct browser startup delay. It preserves the original timing in build/recording-clock.json when a shift is needed. It uses a local Markdown view for repository references. Testnet availability and sample data may change. Inspect build/recording.json for failed takes and blocked scenes before using exports/demo-final.mp4. The render, captions and QC frames stay local.
