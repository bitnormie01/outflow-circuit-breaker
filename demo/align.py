"""Align the recorder clock with the first rendered title in the raw WebM. No changes to the raw take."""
from pathlib import Path
import json,subprocess,shutil
b=Path('build')
f=b/'recording.json'
r=json.loads(f.read_text(encoding='utf8'))
if 'titleAlignment' in r or not r['complete'] or r['blocked']:raise SystemExit(0)
def pixels(path,seconds):
 return subprocess.check_output(['ffmpeg','-v','error','-threads','2','-i',str(path),'-t',str(seconds),'-vf','scale=96:54:flags=area,format=gray','-f','rawvideo','-'])
target=pixels(b/'s0.png',1)
n=len(target)
assert n==96*54
first=r['scenes'][0]
raw=pixels(r['raw'],first['start']+2)
distances=[sum(abs(x-y) for x,y in zip(raw[i:i+n],target))/n for i in range(0,len(raw)-n+1,n)]
onset=next(i for i,d in enumerate(distances[:-4]) if d<min(distances)+0.24 and max(distances[i:i+4])<min(distances)+0.32)/30
# compose.py includes 150ms of preroll. Start the exported title just after it is fully visible.
offset=round(onset+0.19-first['start'],4)
print('Title onset:',onset,'shift:',offset,'difference:',min(distances))
if min(distances)>3:raise ValueError('First title could not be verified')
if abs(offset)<0.12:raise SystemExit(0)
shutil.copyfile(f,b/'recording-clock.json')
for s in r['scenes']:s['start']+=offset
r['titleAlignment']={'onsetSeconds':onset,'shiftSeconds':offset,'source':'recording-clock.json'}
f.write_text(json.dumps(r,indent=2),encoding='utf8')
