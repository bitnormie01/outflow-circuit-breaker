"""Fetch the Kokoro model and voices on demand, pinned by byte count and SHA-256.

build-system demo-studio recorder (kit-only). voice_kokoro_onnx.py calls ensure_model(); nothing else in
the kit downloads a model, so nobody who skips video recording ever does.

The pins and the download sources live in voice_models.json beside this file (the source of truth;
BUILD_SYSTEM_VOICE_MODELS=<path> points at another copy, for tests). Order of attempts:
  1. the default model ("full") from each source in order (the kit's own mirror first, then upstream);
  2. only if every source fails for it, the other model in voice_models.json from each source in order:
     an automatic fallback, reported as fallback: true.
A forced model (--model, which lists the model keys found in voice_models.json) is tried alone: no
silent switching. The voices file follows the same source order and is required by both models.

Each attempt streams to <cache>/kokoro/<file>.part with no auth header, follows redirects, logs about
every 10%, aborts if no bytes arrive for 60 s (BUILD_SYSTEM_STALL_SECONDS overrides, for tests),
checks the byte count and SHA-256 against the pin, and only then renames to <cache>/kokoro/<file> and
writes <file>.sha256. A cached file is used only when its size matches and its stamp matches the pin,
so a changed pin downloads again. Standard library only.
"""
import hashlib
import http.client
import json
import os
import socket
import time
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent


class FetchError(Exception):
    """Every source failed for a required file (the message names each URL and why)."""


class CacheError(Exception):
    """A local problem with the tools cache (a locked file, a full disk). Not a source failure: it never
    triggers the fallback to another source or model."""


def cache_dir():
    if os.environ.get('BUILD_SYSTEM_CACHE'):
        return Path(os.environ['BUILD_SYSTEM_CACHE']).resolve()
    if os.name == 'nt':
        return Path(os.environ.get('LOCALAPPDATA') or Path.home() / 'AppData' / 'Local') / 'build-system' / 'cache'
    return Path.home() / '.cache' / 'build-system'


def load_pins(path=None):
    path = Path(path or os.environ.get('BUILD_SYSTEM_VOICE_MODELS') or HERE / 'voice_models.json')
    pins = json.loads(path.read_text(encoding='utf-8'))
    if pins.get('schema') != 1:
        raise FetchError(f'{path}: unsupported schema {pins.get("schema")!r} (expected 1)')
    if pins.get('default') not in pins.get('models', {}):
        raise FetchError(f'{path}: default model {pins.get("default")!r} is not in "models"')
    return pins


def sha256(path):
    digest = hashlib.sha256()
    with open(path, 'rb') as handle:
        for block in iter(lambda: handle.read(1 << 20), b''):
            digest.update(block)
    return digest.hexdigest()


def _retry(action, what):
    # Windows: an antivirus scan or the indexer can hold a just-written file for a moment (WinError 5/32);
    # retry for about 5 s before giving up with a clear message.
    for attempt in range(10):
        try:
            return action()
        except OSError as error:
            if attempt == 9:
                raise CacheError(f'{what}: {error}. Close anything using the tools cache (or pause the antivirus '
                                 'scan of it) and run the voice step again.') from None
            time.sleep(0.5)


def _read_stamp(stamp):
    """A stamp is '<sha256>  <file>' and a '# source: <name>' line. Returns (sha256, source) or (None, None)."""
    try:
        lines = stamp.read_text(encoding='utf-8').splitlines()
        source = next((line.split(':', 1)[1].strip() for line in lines if line.startswith('# source:')), 'unknown')
        return lines[0].split()[0], source
    except (OSError, IndexError):
        return None, None


def _cached(folder, pin):
    """Return (path, source) for a cached file whose size and stamp match the pin, else (None, None)."""
    target = folder / pin['file']
    sha, source = _read_stamp(folder / (pin['file'] + '.sha256'))
    try:
        if sha == pin['sha256'] and target.stat().st_size == pin['bytes']:
            return target, source
    except OSError:
        pass
    return None, None


def _source_name(index):
    # The first source in voice_models.json is the kit's own mirror; the rest are upstream.
    return 'mirror' if index == 0 else 'upstream'


def _download(url, part, pin, stall, log):
    """Stream url to part. Returns None on success, else a short reason. Local file errors raise CacheError."""
    request = urllib.request.Request(url, headers={'User-Agent': 'build-system-voice-fetch/1'})
    # Open the local file first and apart from the network, so a locked .part or a full disk is never
    # mistaken for a failed source (which would trigger the fallback).
    out = _retry(lambda: open(part, 'wb'), f'cannot write {part}')
    try:
        with out, urllib.request.urlopen(request, timeout=stall) as response:
            done, next_mark, started = 0, 10, time.time()
            while True:
                block = response.read(1 << 20)
                if not block:
                    break
                try:
                    out.write(block)
                except OSError as error:
                    raise CacheError(f'cannot write {part}: {error}') from None
                done += len(block)
                percent = done * 100 // max(pin['bytes'], 1)
                if percent >= next_mark:
                    log(f'  {pin["file"]}: {min(percent, 100)}% ({done / 1e6:.0f} MB, {done / 1e6 / max(time.time() - started, 1e-3):.1f} MB/s)')
                    next_mark = (percent // 10 + 1) * 10
    except urllib.error.HTTPError as error:
        return f'HTTP {error.code}'
    except (socket.timeout, TimeoutError):
        return f'stalled: no bytes for {stall:g} s'
    except http.client.HTTPException as error:
        return f'{type(error).__name__}: {error}'
    except (urllib.error.URLError, OSError) as error:
        reason = getattr(error, 'reason', error)
        return f'stalled: no bytes for {stall:g} s' if isinstance(reason, (socket.timeout, TimeoutError)) else f'{type(reason).__name__}: {reason}'
    size = part.stat().st_size
    if size != pin['bytes']:
        return f'wrong size: {size} bytes, pinned {pin["bytes"]}'
    got = sha256(part)
    if got != pin['sha256']:
        return f'wrong SHA-256: {got}, pinned {pin["sha256"]}'
    return None


def fetch(pin, sources, folder, log=print, stall=None):
    """Return (path, source, cached) for one pinned file: the cache if valid, else the first source that verifies.
    source is mirror|upstream (for a cached file, the source recorded in its stamp)."""
    cached, source = _cached(folder, pin)
    if cached:
        return cached, source, True
    stall = float(stall if stall is not None else os.environ.get('BUILD_SYSTEM_STALL_SECONDS') or 60)
    _retry(lambda: folder.mkdir(parents=True, exist_ok=True), f'cannot create {folder}')
    target, part = folder / pin['file'], folder / (pin['file'] + '.part')
    failures = []
    for index, template in enumerate(sources):
        url = template.format(file=pin['file'])
        log(f'Downloading {pin["file"]} ({pin["bytes"] / 1e6:.0f} MB) from {_source_name(index)}: {url}')
        reason = _download(url, part, pin, stall, log)
        if reason is None:
            stamp = folder / (pin['file'] + '.sha256')
            _retry(lambda: stamp.unlink(missing_ok=True), f'cannot remove {stamp}')
            _retry(lambda: os.replace(part, target), f'cannot move {part} into place')
            _retry(lambda: stamp.write_text(f'{pin["sha256"]}  {pin["file"]}\n# source: {_source_name(index)}\n',
                                            encoding='utf-8'), f'cannot write {stamp}')
            return target, _source_name(index), False
        _retry(lambda: part.unlink(missing_ok=True), f'cannot remove {part}')
        log(f'  {pin["file"]} from {_source_name(index)} failed: {reason}')
        failures.append(f'{url} ({reason})')
    raise FetchError(f'{pin["file"]}: every source failed: ' + '; '.join(failures))


def ensure_model(model=None, pins=None, folder=None, log=print, stall=None):
    """Make the model and voices available. model=None means the pinned default with automatic fallback.

    Returns {"model", "file", "source", "fallback", "cached", "voices_source", "model_path", "voices_path"};
    source is mirror|upstream. A local cache problem raises CacheError (no fallback), every source failing
    raises FetchError.
    """
    pins = pins or load_pins()
    folder = Path(folder) if folder else cache_dir() / 'kokoro'
    if model is not None and model not in pins['models']:
        raise FetchError(f'Unknown model {model!r}; choose one of {", ".join(pins["models"])}')
    order = [model] if model else [pins['default']] + [name for name in pins['models'] if name != pins['default']]
    errors = []
    for name in order:
        try:
            path, source, cached = fetch(pins['models'][name], pins['sources'], folder, log, stall)
        except FetchError as error:
            errors.append(str(error))
            if model:
                raise FetchError(f'Forced model {name!r} could not be fetched (no fallback): {error}') from None
            continue
        voices_path, voices_source, _ = fetch(pins['voices'], pins['sources'], folder, log, stall)
        fallback = name != order[0]
        log(f'voice model: {name} ({pins["models"][name]["file"]}) from {source}' + (' (cached)' if cached else '')
            + (' (automatic fallback)' if fallback else ''))
        return {'model': name, 'file': pins['models'][name]['file'], 'source': source, 'fallback': fallback,
                'cached': cached, 'voices_source': voices_source, 'model_path': str(path), 'voices_path': str(voices_path)}
    raise FetchError('No Kokoro model could be fetched. ' + ' | '.join(errors))
