"""Finish a composed demo: optional ducked music bed, two-pass loudnorm to the YouTube target, measured.

build-system demo-studio recorder (kit-only; not part of the vendored real-demo-video snapshot).
Reads exports/demo-1080p.mp4 (compose.py's output), writes exports/demo-final.mp4 and adds a
"loudness" block to exports/recording-report.json. Video is stream-copied, never re-encoded.
If pass 2 lands more than 0.5 LU from the target, one audio-only volume pass corrects it (video still
copied). Exits non-zero if the output's integrated loudness is not within the target +/-1 LU.
Python 3.10+ standard library only. Commands: references/demo-stack.md "Finish".
"""
import argparse
import json
import re
import os
import subprocess
import sys
from pathlib import Path

from compose import find_ffmpeg

DUCK = ('[1:a]volume={volume},aformat=channel_layouts=mono[bed];'
        '[bed][0:a]sidechaincompress=threshold=0.03:ratio=8:attack=15:release=350[duck];'
        '[0:a][duck]amix=inputs=2:duration=first:normalize=0[mix]')


def ffmpeg_stderr(command):
    result = subprocess.run(command, capture_output=True, text=True, encoding='utf-8', errors='replace')
    if result.returncode != 0:
        tail = '\n'.join(result.stderr.strip().splitlines()[-5:])
        raise SystemExit(f'ffmpeg failed ({result.returncode}):\n{tail}')
    return result.stderr


def loudnorm_json(stderr):
    # loudnorm prints its JSON block last; take the final {...} in the log.
    start = stderr.rfind('{')
    end = stderr.rfind('}')
    if start < 0 or end < start:
        raise SystemExit('loudnorm pass 1 printed no JSON block.')
    return json.loads(stderr[start:end + 1])


def ebur128_summary(stderr):
    summary = stderr[stderr.rfind('Summary:'):]
    i = re.search(r'I:\s+(-?[\d.]+|-inf) LUFS', summary)
    tp = re.search(r'True peak:\s+Peak:\s+(-?[\d.]+|-inf) dBFS', summary)
    if not i or not tp:
        raise SystemExit('Could not read the ebur128 summary of the finished file.')
    return float(i.group(1)), float(tp.group(1))


def main():
    if hasattr(sys.stdout, 'reconfigure'):
        sys.stdout.reconfigure(errors='backslashreplace')
        sys.stderr.reconfigure(errors='backslashreplace')
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--project', default='.')
    parser.add_argument('--music', default=None, help='Music bed file (MUSIC on only); ducked under narration before loudnorm.')
    parser.add_argument('--music-volume', type=float, default=0.12)
    parser.add_argument('--target', type=float, default=-14.0, help='Integrated loudness target in LUFS.')
    parser.add_argument('--ffmpeg', default=None)
    args = parser.parse_args()
    root = Path(args.project).resolve()
    exports = root / 'exports'
    ffmpeg = str(find_ffmpeg(args.ffmpeg))
    composed = exports / 'demo-1080p.mp4'
    if not composed.is_file():
        raise SystemExit(f'Missing {composed}. Run python compose.py --project . first.')
    report_path = exports / 'recording-report.json'
    if not report_path.is_file():
        raise SystemExit(f'Missing {report_path}. Run python compose.py --project . first.')

    source = composed
    music = None
    if args.music:
        bed = Path(args.music).resolve()
        if not bed.is_file():
            raise SystemExit(f'Missing music file: {bed}')
        source = exports / 'demo-music.mp4'
        # 1. Duck the bed under the narration BEFORE loudnorm (loudnorm won't fix a bad balance).
        ffmpeg_stderr([ffmpeg, '-hide_banner', '-y', '-i', str(composed), '-stream_loop', '-1', '-i', str(bed),
                       '-filter_complex', DUCK.format(volume=args.music_volume), '-map', '0:v', '-map', '[mix]',
                       '-c:v', 'copy', '-c:a', 'aac', '-b:a', '160k', str(source)])
        music = bed.name

    # 2. Pass 1: measure.
    spec = f'loudnorm=I={args.target:g}:TP=-1.5:LRA=11'
    # Measurements read audio only (-vn -sn): decoding the video they discard cost minutes on a slow machine.
    measured = loudnorm_json(ffmpeg_stderr([ffmpeg, '-hide_banner', '-i', str(source), '-vn', '-sn', '-af',
                                            spec + ':print_format=json', '-f', 'null', '-']))
    # 3. Pass 2: apply. aresample is required, or the AAC comes out at 96 kHz.
    final = exports / 'demo-final.mp4'
    apply = (f"{spec}:measured_I={measured['input_i']}:measured_LRA={measured['input_lra']}"
             f":measured_TP={measured['input_tp']}:measured_thresh={measured['input_thresh']}"
             ':linear=true,aresample=48000')
    ffmpeg_stderr([ffmpeg, '-hide_banner', '-y', '-i', str(source), '-af', apply, '-c:v', 'copy',
                   '-c:a', 'aac', '-b:a', '160k', '-movflags', '+faststart', str(final)])

    # 4. Measure the output independently.
    def measure(path):
        return ebur128_summary(ffmpeg_stderr([ffmpeg, '-hide_banner', '-nostats', '-i', str(path), '-vn', '-sn',
                                              '-af', 'ebur128=peak=true', '-f', 'null', '-']))
    pass2_i, pass2_tp = measure(final)
    output_i, output_tp, correction = pass2_i, pass2_tp, None
    # 5. build-system speed pass: loudnorm lands short when the gain it needs would break the true-peak
    # ceiling (it falls back to dynamic mode: the Asset Guard run measured -15.7 LUFS, the dry run -15.6).
    # Correct once here instead of in a second manual pass: one gain step, audio only, video copied. The
    # gain alone pushed the dry run's true peak to +0.1 dBFS, so a peak limiter at the same -1.5 dB
    # ceiling follows it in the same pass (it costs a few tenths of a LU; the +/-1 LU check still applies).
    if abs(pass2_i - args.target) > 0.5:
        correction = round(args.target - pass2_i, 2)
        corrected = exports / 'demo-final.corrected.mp4'
        limiter = f'alimiter=limit={10 ** (-1.5 / 20):.4f}:attack=5:release=50:level=false:latency=true'
        ffmpeg_stderr([ffmpeg, '-hide_banner', '-y', '-i', str(final), '-af', f'volume={correction}dB,{limiter},aresample=48000',
                       '-c:v', 'copy', '-c:a', 'aac', '-b:a', '160k', '-movflags', '+faststart', str(corrected)])
        os.replace(corrected, final)
        output_i, output_tp = measure(final)
    report = json.loads(report_path.read_text(encoding='utf-8'))
    report['loudness'] = {'input_i': float(measured['input_i']), 'pass2_i': pass2_i, 'pass2_tp': pass2_tp,
                          'correction_db': correction, 'output_i': output_i, 'output_tp': output_tp,
                          'music': music}
    report_path.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    fixed = f', corrected {correction:+} dB from {pass2_i} LUFS' if correction is not None else ''
    print(f'Finished {final}: I={output_i} LUFS, true peak {output_tp} dBFS (input {measured["input_i"]} LUFS{fixed}).')
    if abs(output_i - args.target) > 1:
        print(f'Integrated loudness {output_i} LUFS is outside {args.target} +/-1 LU.', file=sys.stderr)
        sys.exit(2)


if __name__ == '__main__':
    main()
