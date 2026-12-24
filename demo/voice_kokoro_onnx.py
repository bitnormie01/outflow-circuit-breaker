"""Narrate plan.json with Kokoro on ONNX Runtime: one WAV per sentence, for `node speech.mjs --audio-dir build/voice`.

build-system demo-studio recorder (kit-only). The default Kokoro route since the 2026-12-20 speed pass:
the same Kokoro voices as the PyTorch `voice_kokoro.py` (kept only as a fallback), without PyTorch.
Needs Python 3.10-3.13 with `pip install kokoro-onnx==0.6.1 soundfile` (onnxruntime, no PyTorch, no
system espeak-ng: kokoro-onnx bundles its own). The model and voices are fetched by voice_fetch.py only
when this script runs: pinned in voice_models.json, from the kit's mirror (bitnormie01/build-system-assets)
then upstream, into the tools cache's kokoro/ folder (BUILD_SYSTEM_CACHE, else
%LOCALAPPDATA%\\build-system\\cache on Windows or ~/.cache/build-system), never into the project. The
default model in voice_models.json (the full model) is used unless no source serves it; then the other
model there is the automatic fallback. The model actually used is written to build/voice/voice-model.json
(compose.py copies it into exports/recording-report.json as "voiceModel").

Writes build/voice/<scene-id>-<n>.wav, n counted from 0 per scene (the names speech.mjs imports), and
build/voice/manifest.json. A clip whose file exists and whose text, voice, speed and model match the
manifest is skipped, so a rerun after a script edit narrates only the changed sentences.

ONNX Runtime runs with an explicit thread count (--threads, default the CPU budget of compose.py's
cpu_budget(), at most 8) and with spinning threads off: the runtime's default session left oversubscribed
spinning threads that made narration 6.5x slower on a CPU-quota container and starved every other
process (references/demo-stack.md §Machine budget).

Usage (in the demo/ project; `node run.mjs produce` runs it before the take, `node run.mjs voice` alone):
  <python> voice_kokoro_onnx.py --project . [--voice af_heart] [--model <a key of voice_models.json>] [--speed 1.0] [--threads N]
"""
import argparse
import hashlib
import json
import os
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import voice_fetch  # noqa: E402  (beside this script; also works under python -I)
from compose import cpu_budget  # noqa: E402  (standard library only, as preview.py imports find_ffmpeg)


def build_parser(model_names, pins=None):
    """The command line. --model offers the model keys of voice_models.json; pins adds each one's file and size."""
    names = sorted(model_names)
    described = ', '.join(f'{name} ({pins["models"][name]["file"]}, ~{pins["models"][name]["bytes"] / 1e6:.0f} MB)'
                          if pins else name for name in names)
    default = pins['default'] if pins else 'the default in voice_models.json'
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--project', default='.')
    parser.add_argument('--voice', default='af_heart', help='Kokoro voice id; a = US English, b = UK English (lang follows it).')
    parser.add_argument('--model', choices=names, default=None,
                        help=f'Force a model, with no fallback: {described}. Default: {default}, falling back to '
                             'the other model only if no source serves it.')
    parser.add_argument('--speed', type=float, default=1.0)
    parser.add_argument('--threads', type=int, default=None,
                        help='ONNX Runtime intra-op threads (at most 8 are used). Default: the CPU budget '
                             '(DEMO_THREADS, else the CPUs this process may use, capped by a cgroup quota).')
    return parser


def build_session(model_path, threads):
    """An ONNX Runtime session with a fixed thread count and spinning off; kokoro-onnx's own provider choice."""
    import onnxruntime as rt
    from kokoro_onnx.session import resolve_providers
    options = rt.SessionOptions()
    options.intra_op_num_threads = min(threads, 8)
    options.inter_op_num_threads = 1
    options.execution_mode = rt.ExecutionMode.ORT_SEQUENTIAL
    options.add_session_config_entry('session.intra_op.allow_spinning', '0')
    return rt.InferenceSession(model_path, sess_options=options, providers=resolve_providers())


def main():
    if hasattr(sys.stdout, 'reconfigure'):
        sys.stdout.reconfigure(errors='backslashreplace')
    try:
        pins = voice_fetch.load_pins()
    except (voice_fetch.FetchError, OSError, ValueError) as error:  # unreadable or malformed pins file
        raise SystemExit(f'voice_models.json: {error}')
    args = build_parser(pins['models'], pins).parse_args()
    if args.threads is not None and args.threads < 1:
        raise SystemExit('--threads must be at least 1.')
    threads = args.threads or cpu_budget()['threads']
    if not (3, 10) <= sys.version_info[:2] <= (3, 13):
        raise SystemExit(f'kokoro-onnx 0.6.1 needs Python 3.10-3.13; this is {sys.version.split()[0]}. '
                         'Use the voice venv: references/demo-stack.md §Windows bootstrap (elsewhere §Jobs).')
    lang = {'a': 'en-us', 'b': 'en-gb'}.get(args.voice[:1])
    if not lang or len(args.voice) < 4 or args.voice[2] != '_':
        raise SystemExit(f'Unexpected voice id {args.voice!r}: use an English Kokoro voice such as af_heart or bm_george.')
    try:
        import soundfile as sf
        from kokoro_onnx import Kokoro
    except ImportError as error:
        raise SystemExit(f'{error}. Install into this interpreter: python -m pip install kokoro-onnx==0.6.1 soundfile')

    root = Path(args.project).resolve()
    plan = json.loads((root / 'plan.json').read_text(encoding='utf-8'))
    out = root / 'build' / 'voice'
    out.mkdir(parents=True, exist_ok=True)
    manifest_path = out / 'manifest.json'
    manifest = json.loads(manifest_path.read_text(encoding='utf-8')) if manifest_path.is_file() else {}

    total = sum(len(s.get('sentences', [])) for s in plan['scenes'])

    def write_model_report(fetched):
        # compose.py copies this into exports/recording-report.json as "voiceModel".
        report = {key: fetched[key] for key in ('model', 'file', 'source', 'fallback', 'cached', 'voices_source')}
        report['voice'] = args.voice
        (out / 'voice-model.json').write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')

    def pending(model_file):
        jobs = []
        for scene in plan['scenes']:
            for index, text in enumerate(scene.get('sentences', [])):
                name = f'{scene["id"]}-{index}'
                key = hashlib.sha256(json.dumps([text, args.voice, args.speed, model_file]).encode('utf-8')).hexdigest()
                if (out / f'{name}.wav').is_file() and manifest.get(name, {}).get('hash') == key:
                    continue
                jobs.append((name, text, key))
        return jobs

    try:
        # Nothing to narrate means nothing to download: check against the model that would be used first.
        # (After a run that used the fallback model, this asks for the default model again, so a rerun
        # tries the sources once more and re-narrates with the default model once it can be fetched.)
        preferred = args.model or pins['default']
        if not pending(pins['models'][preferred]['file']):
            if not (out / 'voice-model.json').is_file():
                write_model_report({'model': preferred, 'file': pins['models'][preferred]['file'],
                                    'source': 'unknown', 'fallback': False, 'cached': True, 'voices_source': 'unknown'})
            print(f'All {total} clips are current in {out}; nothing to narrate.')
            return
        fetched = voice_fetch.ensure_model(model=args.model, pins=pins, log=lambda line: print(line, flush=True))
    except voice_fetch.FetchError as error:
        raise SystemExit(f'Voice step stopped: {error}. The documented alternatives (edge-tts, system voice) '
                         'are the seat\'s choice: references/demo-stack.md §Narration.')
    except voice_fetch.CacheError as error:
        raise SystemExit(f'Voice step stopped by the local tools cache, not a download source: {error}')
    model_name = fetched['file']
    write_model_report(fetched)
    jobs = pending(model_name)
    if not jobs:
        print(f'All {total} clips are current in {out}; nothing to narrate.')
        return

    started = time.time()
    kokoro = Kokoro.from_session(build_session(fetched['model_path'], threads), fetched['voices_path'])
    loaded = time.time() - started
    audio_seconds = 0.0
    for name, text, key in jobs:
        samples, rate = kokoro.create(text, voice=args.voice, speed=args.speed, lang=lang)
        if samples is None or len(samples) == 0:
            raise SystemExit(f'Kokoro produced no audio for {name}: {text!r}')
        temp = out / f'{name}.tmp.wav'
        sf.write(str(temp), samples, rate)
        os.replace(temp, out / f'{name}.wav')
        audio_seconds += len(samples) / rate
        manifest[name] = {'hash': key, 'text': text, 'voice': args.voice, 'model': model_name}
        manifest_path.write_text(json.dumps(manifest, indent=2) + '\n', encoding='utf-8')
        print(f'Narrated {name}', flush=True)
    seconds = time.time() - started
    print(f'Narrated with kokoro-onnx {fetched["model"]}, {args.voice}.')
    print(f'Wrote {len(jobs)} of {total} clips ({total - len(jobs)} already current) in {seconds:.1f}s '
          f'(model load {loaded:.1f}s): {len(jobs) / (seconds / 60):.1f} clips per minute, '
          f'{audio_seconds:.1f}s of audio, {min(threads, 8)} threads, spinning off. Next: node speech.mjs --audio-dir build/voice')


if __name__ == '__main__':
    main()
