<!-- demo-script-schema: v2 -->
# Outflow Circuit Breaker — demo script

## 0 — Production card

| field | value |
|---|---|
| Project | Outflow Circuit Breaker |
| Event | Stellar Hacks: Full Orbit |
| Target length | 1:30 |
| Resolution / fps | 1920×1080 @ 30 |
| Voice | Kokoro ONNX · af_heart |
| Music | off |
| Wallet on camera | N/A · read-only |
| Upload target | Local review only |
| Layout | framed · 1360×765 |
| Assembly | compose |
| Schema | v2 |

## 1 — Story & time budget

Prove: A guardian veto returns a queued withdrawal while a separate request settles after review.
Money shot: scene S2.

| criterion | weight | seconds |
|---|---|---|
| Working product | 30 | 27 |
| Innovation | 25 | 22.5 |
| Market fit | 25 | 22.5 |
| Code quality | 20 | 18 |

## 2 — Pre-flight — set up before recording

| # | item | how to verify | ✓ |
|---|---|---|---|
| 1 | App running | Hosted build, no local server. Open https://bitnormie01.github.io/outflow-circuit-breaker/ and https://github.com/bitnormie01/outflow-circuit-breaker and verify project headings. | ✓ |
| 2 | Demo data | Check the public Testnet example against the README. Confirm paid ten, queued fifty and veto of request one visible. | ✓ |
| 3 | Wallet state | N/A. Public examples only, no signing or funding. | ✓ |
| 4 | Browser hygiene | New headless context at 1360×765, no login, storage state or extensions. | ✓ |
| 5 | Desktop hygiene | No desktop capture. Check the viewport for private data and notifications. | ✓ |
| 6 | Capture toolchain | See the session card below. Require row 20 before capture. | ✓ |
| 7 | Assets | Text title “Outflow Circuit Breaker”, Full Orbit outro and QR for https://github.com/bitnormie01/outflow-circuit-breaker. No logo or music. | ✓ |

Session card · 2026-12-24 · Step 2.5. Rows 9, 11, 16 and 19 passed with Node 22.21, npm 10.9, Python 3.13, over 35 GiB free and FFmpeg 8.1.1 with libx264, AAC and subtitles. Rows 5, 6, 8, 10, 12 and 13 are inapplicable for local headless capture with Kokoro. Row 20 subsequently passed with Chromium 161.0.8219.4 and Playwright FFmpeg.

## 3 — Shot list

| id | title | seconds | visual (route/action/window) | narration cue | driver | wallet verbs | gate assertion | retakes | take |
|---|---|---|---|---|---|---|---|---|---|
| S0 | Outflow Circuit Breaker | 6.8 | showCard title | S0 If a vault… | recorder | — | Project and claim visible | 3 | 1 |
| S1 | Watch the queue | 19.4 | Open the guardian console in read-only mode and inspect recorded deployment and queue | S1 This console watches… | recorder | — | Guard address field and queued withdrawals visible | 3 | 1 |
| S2 | Paid, queued, vetoed | 23.3 | Show README Check it on Testnet receipts for ten, fifty and veto, then flow diagram | S2 Follow the receipts… | recorder | — | paid ten, queued fifty and veto of request one visible | 3 | 1 |
| S3 | When review expires | 19.9 | Trace the eight lumen withdrawal and settlement receipt for entry two | S3 A second request… | recorder | — | Second queue entry and settlement linked | 3 | 1 |
| S4 | Who is watching? | 13.6 | Return to the alerts control without activating it and show watcher documentation | S4 The review window… | recorder | — | Browser alerts and watcher options visible | 3 | 1 |
| S5 | Try it yourself | 4.9 | showCard outro | S5 Scan for the… | recorder | — | Full Orbit and repository QR visible | 3 | 1 |

## 4 — Narration script

**S0** · words: 14 · planned: 5.8s @ ~2.4 w/s · tone: conversational · gloss: XLM → X L M
1. If a vault starts draining, how much time does the guardian have to react?

**S1** · words: 40 · planned: 16.7s @ ~2.4 w/s · tone: conversational · gloss: XLM → X L M
1. This console watches withdrawals from a Stellar Testnet vault.
2. Small requests can go through immediately while there is room under the rolling limit.
3. Larger requests may need to wait.
4. The delay gives a guardian time to investigate before money leaves.

**S2** · words: 48 · planned: 20.0s @ ~2.4 w/s · tone: conversational · gloss: XLM → X L M
1. Follow the receipts from a previous run.
2. The vault paid a withdrawal of ten lumens immediately.
3. The next request for fifty went into the queue as entry one.
4. The guardian vetoed it during review.
5. The assets returned to the vault and the owner got the corresponding shares back.

**S3** · words: 41 · planned: 17.1s @ ~2.4 w/s · tone: conversational · gloss: XLM → X L M
1. A second request took a different route.
2. Eight lumens entered the queue and the review period passed without a veto.
3. Anyone could then call the settlement function.
4. The guard still checked the rolling limit before releasing the funds to the receiver.

**S4** · words: 28 · planned: 11.7s @ ~2.4 w/s · tone: conversational · gloss: XLM → X L M
1. The review window only helps if someone is watching.
2. Browser alerts depend on an open tab.
3. The repository also includes a separate watcher for teams that use webhooks.

**S5** · words: 10 · planned: 4.2s @ ~2.4 w/s · tone: conversational · gloss: XLM → X L M
1. Scan for the guardian console, example transactions and contract tests.

## 5 — Assembly plan

Cut directly from the title through S1, S2, S3 and S4 to the S5 repository card. Use compose with high-contrast sentence captions below the footage and a separate SRT. Music off. Normalize to −14 LUFS with finish.py and export 1080p H.264 to exports/demo-final.mp4 per references/demo-stack.md.

## 6 — QC record

| check | scene(s) | pass/fail | note |
|---|---|---|---|
| money shot visible | S2 | pass | Verified against the public sample or linked Testnet evidence |
| text legible at 1080p | S0–S5 | pass | Reviewed scene frames and browser screenshots |
| captions present + synced | S0–S5 | pass | Sentence clips and SRT checked against the script |
| no capture yellow border | S0–S5 | N/A | Browser capture only |
| no secret / no address that shouldn't be on screen | S0–S5 | pass | Public examples and public identifiers only |
| per-scene duration within budget | S0–S5 | pass | Actual seconds in order: 6.9, 19.5, 23.4, 20.0, 13.7, 5.5 |
| total duration within ±10% | S0–S5 | pass | 88.9 seconds |
| audio present, loudness sane | S0–S5 | pass | AAC 48 kHz, -14.6 LUFS |
| pointer visible at every click | S0–S5 | pass | Recorder pointer used for app interactions |
| title and captions clear of the product | S0–S5 | pass | Framed layout |
| narration matches the recorded result | S0–S5 | pass | Claims checked against the captured results |
| page errors reviewed (each listed with a verdict) | S0–S5 | pass | No page errors |

## 7 — Publish block

| field | value |
|---|---|
| Upload target + account | Local only, no upload authorized |
| Title | Outflow Circuit Breaker — Paid, queued, vetoed |
| Description | A guardian veto returns a queued withdrawal while a separate request settles after review. Try it at https://bitnormie01.github.io/outflow-circuit-breaker/ Source https://github.com/bitnormie01/outflow-circuit-breaker · Public Stellar Testnet examples and prior results; synthetic voice Kokoro af_heart; no sped-up footage. Music attribution is inapplicable. |
| Tags | Stellar, Full Orbit, Testnet, Outflow Circuit Breaker |
| Disclosures | Public Stellar Testnet examples and prior results; synthetic voice Kokoro af_heart; no sped-up footage |
| Visibility | unlisted |
| URL | TBD |
| Verified logged-out | TBD |
| Resolves | submission-draft demo video URL |

## 8 — Status ledger

| date | event | by |
|---|---|---|
| 2026-12-24 | scripted | demo-studio |
| 2026-12-24 | approved | Project owner in chat, including Kokoro af_heart |
| 2026-12-24 | pre-flight verified | Demo Studio, six headless scene checks passed |
| 2026-12-24 | narrated (kokoro-onnx full, af_heart) | Demo Studio |
| 2026-12-24 | recorded (6/6 scenes) | Demo Studio |
| 2026-12-24 | assembled | Demo Studio |
| 2026-12-24 | finished (I=-14.6 LUFS) | Demo Studio |
| 2026-12-24 | rehearsed (silent preview) | Demo Studio |
| 2026-12-24 | QC passed [residuals:  human watch and listening pending] | Demo Studio |
