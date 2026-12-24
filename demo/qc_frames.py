"""QC frames: three 960-wide JPEGs per scene from the finished video, for the QC read. Standard library only.

build-system demo-studio recorder (kit-only). For each scene in exports/recording-report.json, frames at
outputStart + 0.5 s, the scene's midpoint and its end minus 0.5 s, cut from exports/demo-final.mp4 (seeking
with -ss before -i, so each frame costs one keyframe decode), into exports/qc/<nn>-<id>-{a,b,c}.jpg.
`node run.mjs produce` runs it after finish.py; run it alone as: python qc_frames.py --project .
"""
import argparse
import json
import subprocess
import sys
from pathlib import Path

from compose import find_ffmpeg


def main():
    if hasattr(sys.stdout, 'reconfigure'):
        sys.stdout.reconfigure(errors='backslashreplace')
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--project', default='.')
    parser.add_argument('--input', default=None, help='Default: exports/demo-final.mp4')
    parser.add_argument('--ffmpeg', default=None)
    args = parser.parse_args()
    root = Path(args.project).resolve()
    exports = root / 'exports'
    video = Path(args.input).resolve() if args.input else exports / 'demo-final.mp4'
    report_path = exports / 'recording-report.json'
    if not video.is_file():
        raise SystemExit(f'Missing {video}. Run finish.py first.')
    if not report_path.is_file():
        raise SystemExit(f'Missing {report_path}. Run compose.py first.')
    ffmpeg = str(find_ffmpeg(args.ffmpeg))
    report = json.loads(report_path.read_text(encoding='utf-8'))
    out = exports / 'qc'
    out.mkdir(parents=True, exist_ok=True)
    for stale in out.glob('*.jpg'):
        stale.unlink()
    written = 0
    for number, scene in enumerate(report['scenes'], start=1):
        start, duration = float(scene['outputStart']), float(scene['duration'])
        times = {'a': start + 0.5, 'b': start + duration / 2, 'c': max(start, start + duration - 0.5)}
        for letter, at in times.items():
            target = out / f'{number:02}-{scene["id"]}-{letter}.jpg'
            subprocess.run([ffmpeg, '-hide_banner', '-loglevel', 'error', '-y', '-ss', f'{at:.3f}', '-i', str(video),
                            '-frames:v', '1', '-vf', 'scale=960:-2', '-q:v', '3', str(target)], check=True)
            written += 1
    print(f'Wrote {written} QC frames for {len(report["scenes"])} scenes to {out}.')


if __name__ == '__main__':
    main()
