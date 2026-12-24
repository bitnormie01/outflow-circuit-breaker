// build-system demo-studio recorder (kit-only). `node run.mjs produce`: all the machine work of a demo in one
// detached job, so nothing CPU-heavy ever runs beside the voice or the take (references/demo-stack.md §Jobs).
// run.mjs starts it (or attaches to it) and runs runProduce() inside its detached runner; each step below is
// a child of that runner, its pid recorded in build/produce.running. Every step skips work that is current,
// so a job that died is resumed by starting it again.
//
// Steps, each logged as `[produce] <step> start` / `end`:
//   machine           CPU budget, CPU model, load, cgroup CPU, busy processes -> build/machine.json
//   browser+voice     node browser.mjs beside the voice (network-bound work only may overlap the voice)
//   speech            node speech.mjs --audio-dir build/voice
//   lengths           python compose.py --lengths, then the length gate (exit 3 when over target)
//   record            node record.mjs, alone; skipped while recording.json is complete and its inputs match
//   compose           python compose.py --threads <budget> (missing scene parts in parallel)
//   finish            python finish.py [--music FILE --music-volume X]; skipped when already current
//   qc                python qc_frames.py -> exports/qc/
//   timing            build/timing.json and a table
// Exit codes: 0 done, 3 length gate, 4 native clips needed, 1 any other failure.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {spawn,spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {cpuBudget,cgroupCpu,busyProcesses} from './machine.mjs';

/** The length gate: over when the predicted length passes the target by more than max(3 s, 3%). */
export function gateAllowance(target){return Math.max(3,0.03*target);}
export function lengthGate(narration){
 const target=narration?.targetSeconds,predicted=narration?.predictedSeconds;
 if(!(Number(target)>0)||!Number.isFinite(predicted))return {checked:false,over:false};
 const allowance=gateAllowance(target);
 return {checked:true,over:predicted>target+allowance,predicted,target,allowance,overBy:predicted-target};
}
export function gateTable(narration){
 const rows=narration.scenes.map(s=>({scene:s.id,seconds:s.plannedSeconds,narration:s.narrationSeconds,
  overBy:Math.max(0,s.narrationSeconds-(Number(s.minSeconds)||4)),sentences:s.sentences??''}));
 const pad=(v,n)=>String(v).padStart(n);
 return [`${'scene'.padEnd(14)}${pad('seconds',9)}${pad('narration',11)}${pad('over by',9)}${pad('sentences',11)}`,
  ...rows.map(r=>`${String(r.scene).padEnd(14)}${pad(r.seconds.toFixed(1),9)}${pad(r.narration.toFixed(1),11)}${pad(r.overBy.toFixed(1),9)}${pad(r.sentences,11)}`)].join('\n');
}

const KIT_SCRIPTS=/run\.mjs|produce\.mjs|record\.mjs|browser\.mjs|speech\.mjs|voice_kokoro_onnx\.py|voice_kokoro\.py|compose\.py|finish\.py|qc_frames\.py/;
const alive=pid=>{try{process.kill(pid,0);return true;}catch(error){return error.code==='EPERM';}};
function commandLine(pid){
 if(process.platform==='linux'){try{return fs.readFileSync(`/proc/${pid}/cmdline`,'utf8').split('\0').join(' ').trim();}catch{return null;}}
 if(process.platform==='darwin'){const r=spawnSync('ps',['-o','command=','-p',String(pid)],{encoding:'utf8'});return r.status===0?r.stdout.trim():null;}
 return null;
}
/**
 * Workers left behind by a job whose runner died: pids recorded in any build/*.running whose runner is gone
 * but which are still alive and still run a kit script (on Windows, where the command line isn't read, a live
 * recorded pid is enough). A job whose runner is alive is a running job, not a leftover.
 */
export function leftoverWorkers(build){
 const found=[];
 let files=[];try{files=fs.readdirSync(build).filter(f=>f.endsWith('.running'));}catch{return found;}
 for(const file of files){
  let record;try{record=JSON.parse(fs.readFileSync(path.join(build,file),'utf8'));}catch{continue;}
  if(record.pid&&alive(Number(record.pid)))continue;
  for(const entry of record.workers||[]){
   const pid=Number(entry.pid);
   if(!pid||pid===process.pid||!alive(pid))continue;
   const command=commandLine(pid);
   if(process.platform==='win32'||(command&&KIT_SCRIPTS.test(command)))found.push({file,pid,command:command||'(command line not read on this platform)'});
  }
 }
 return found;
}

const readJson=file=>{try{return JSON.parse(fs.readFileSync(file,'utf8'));}catch{return null;}};
const sha256=file=>{try{return createHash('sha256').update(fs.readFileSync(file)).digest('hex');}catch{return '';}};
const fileStamp=file=>{try{const s=fs.statSync(file);return {size:s.size,mtime:s.mtimeMs};}catch{return null;}};

function parseArgs(argv){
 const opts={threads:null,stopAfter:null,allowLong:false,music:null,musicVolume:null,voice:null,speed:null};
 for(let i=0;i<argv.length;i++){
  const a=argv[i],next=()=>{if(i+1>=argv.length)throw new Error(`${a} needs a value`);return argv[++i];};
  if(a==='--threads')opts.threads=next();
  else if(a==='--stop-after')opts.stopAfter=next();
  else if(a==='--allow-long')opts.allowLong=true;
  else if(a==='--music')opts.music=next();
  else if(a==='--music-volume')opts.musicVolume=next();
  else if(a==='--voice')opts.voice=next();
  else if(a==='--speed')opts.speed=next();
  else throw new Error(`Unknown option ${a}. Use: node run.mjs produce [--threads N] [--stop-after voice|record|compose|finish] [--allow-long] [--music FILE] [--music-volume X] [--voice ID] [--speed X]`);
 }
 if(opts.threads!==null&&!(/^\d+$/.test(opts.threads)&&Number(opts.threads)>=1))throw new Error('--threads must be a whole number of at least 1');
 if(opts.stopAfter!==null&&!['voice','record','compose','finish'].includes(opts.stopAfter))throw new Error('--stop-after must be voice, record, compose or finish');
 return opts;
}
export {parseArgs};

/**
 * The job body. Runs inside run.mjs's detached runner (cwd = the demo/ project); returns the exit code.
 * @param {string[]} argv  produce's own options
 * @param {{root:string, runningFile:string, python:string, voicePython:()=>string|null, cacheDir:()=>string}} env
 */
export async function runProduce(argv,{root,runningFile,python,voicePython,cacheDir}){
 const build=path.join(root,'build'),exports=path.join(root,'exports');
 fs.mkdirSync(build,{recursive:true});
 const opts=parseArgs(argv);
 // The budget and where it came from: run.mjs passes DEMO_THREADS to every child and names its source in
 // DEMO_BUDGET_SOURCE ('cpuBudget', 'DEMO_THREADS' set by the user, or produce's own '--threads').
 if(opts.threads){process.env.DEMO_THREADS=opts.threads;process.env.DEMO_BUDGET_SOURCE='--threads';}
 const source=process.env.DEMO_BUDGET_SOURCE||(process.env.DEMO_THREADS?'DEMO_THREADS':'cpuBudget');
 const given=process.env.DEMO_THREADS;delete process.env.DEMO_THREADS;
 const machineBudget=cpuBudget();
 const budget={...machineBudget,threads:source==='cpuBudget'||!given?machineBudget.threads:Number(given),override:source==='cpuBudget'?null:Number(given)||null,source};
 process.env.DEMO_THREADS=String(budget.threads);
 const log=line=>console.log(`[produce] ${line}`);
 const t0=Date.now();
 const steps=[];let current=null;const children=new Set();let stopping=null;

 // Stalls: a 250 ms timer; a gap over 2 s means this process was paused or starved.
 let tick=Date.now();const stalls=[];
 const timer=setInterval(()=>{const now=Date.now(),gap=(now-tick)/1000;if(gap>2){stalls.push({step:current?.name??null,seconds:gap,at:new Date(now).toISOString()});if(current)current.stallSeconds+=gap;}tick=now;},250);
 // A stop is passed on to every running step, and the job ends at the next step boundary.
 for(const sig of ['SIGTERM','SIGINT'])process.on(sig,()=>{stopping=sig;for(const c of children)c.kill(sig);});

 const record=(pid,step)=>{
  const data=readJson(runningFile)||{pid:process.pid,startedAt:new Date().toISOString()};
  data.workers=[...(data.workers||[]).filter(w=>alive(w.pid)),{step,pid}];
  fs.writeFileSync(runningFile,JSON.stringify(data)+'\n');
 };
 const begin=name=>{if(stopping)throw new Error(`stopped by ${stopping}`);current={name,state:'running',startedAt:new Date().toISOString(),t:Date.now(),cpu:cgroupCpu(),stallSeconds:0};log(`${name} start`);return current;};
 const end=(step,state,extra={})=>{
  const cpu=cgroupCpu();
  Object.assign(step,{state,seconds:Math.round((Date.now()-step.t)/100)/10,
   cpuSeconds:cpu&&step.cpu&&cpu.usageSeconds!=null&&step.cpu.usageSeconds!=null?Math.round((cpu.usageSeconds-step.cpu.usageSeconds)*10)/10:null,
   throttledSeconds:cpu&&step.cpu?Math.round((cpu.throttledSeconds-step.cpu.throttledSeconds)*10)/10:null,
   stallSeconds:Math.round(step.stallSeconds*10)/10,...extra});
  delete step.t;delete step.cpu;
  steps.push(step);current=null;log(`${step.name} end: ${state} in ${step.seconds}s`);
 };
 // Run one child, its output into this log; resolves to {code, tail}.
 const run=(label,cmd,args,{env={}}={})=>new Promise(resolve=>{
  const tail=[];
  const child=spawn(cmd,args,{cwd:root,stdio:['ignore','pipe','pipe'],windowsHide:true,env:{...process.env,PYTHONIOENCODING:'utf-8',...env}});
  children.add(child);if(child.pid)record(child.pid,label);
  const take=chunk=>{process.stdout.write(chunk);for(const l of String(chunk).split(/\r?\n/).filter(Boolean)){tail.push(l);if(tail.length>12)tail.shift();}};
  child.stdout.on('data',take);child.stderr.on('data',take);
  child.on('error',error=>{children.delete(child);take(`could not start ${cmd}: ${error.message}\n`);resolve({code:127,tail});});
  child.on('close',code=>{children.delete(child);resolve({code:code??1,tail});});
 });
 let failure=null;
 const fail=(step,code,tail,message)=>{end(step,'failed',{exitCode:code});failure={step:step.name,code,tail,message};};
 const done=step=>end(step,'done');
 const skip=(name,why)=>{steps.push({name,state:'skipped',seconds:0,note:why});log(`${name} skipped: ${why}`);};
 let exitCode=0;

 try{
  // 1. Machine.
  let step=begin('machine');
  const machine={budget,cpuModel:os.cpus()[0]?.model||null,cpus:os.cpus().length,platform:`${process.platform} ${os.release()} ${process.arch}`,
   loadAverage:process.platform==='win32'?null:os.loadavg(),cgroup:cgroupCpu(),busy:busyProcesses({exclude:[process.ppid]}),at:new Date().toISOString()};
  fs.writeFileSync(path.join(build,'machine.json'),JSON.stringify(machine,null,2)+'\n');
  log(`budget ${budget.threads} thread(s) from ${budget.source} (affinity ${budget.affinity}, cgroup quota ${budget.quotaCpus??'none'}); ${machine.cpuModel}`);
  for(const p of machine.busy)log(`WARNING: busy process beside this job: pid ${p.pid} ${p.command} at ${p.cpu}% CPU`);
  done(step);

  // 2. Browser and voice, together: the browser step is network-bound; nothing CPU-heavy overlaps the voice.
  step=begin('browser+voice');
  const voiceArgs=['voice_kokoro_onnx.py','--project','.','--threads',String(budget.threads),
   ...(opts.voice?['--voice',opts.voice]:[]),...(opts.speed?['--speed',opts.speed]:[])];
  const voiceJob=(async()=>{
   let py=voicePython();
   if(!py){
    py=await createVoiceVenv(cacheDir(),run,log);
    if(!py)return {code:1,tail:['no Python 3.10-3.13 found to create the voice venv; set DEMO_VOICE_PYTHON (references/demo-stack.md §Jobs)']};
   }
   return run('voice',py,voiceArgs);
  })();
  const [browserResult,voiceResult]=await Promise.all([run('browser',process.execPath,['browser.mjs']),voiceJob]);
  if(browserResult.code!==0||voiceResult.code!==0){
   const bad=browserResult.code!==0?['browser',browserResult]:['voice',voiceResult];
   fail(step,bad[1].code,bad[1].tail,`${bad[0]} failed`);throw failure;
  }
  done(step);

  // 3. Speech.
  step=begin('speech');
  let r=await run('speech',process.execPath,['speech.mjs','--audio-dir','build/voice']);
  if(r.code!==0){fail(step,r.code,r.tail);throw failure;}
  done(step);

  // 4. Lengths and the gate.
  step=begin('lengths');
  r=await run('lengths',python,['compose.py','--project','.','--lengths']);
  if(r.code!==0){fail(step,r.code,r.tail);throw failure;}
  const narration=readJson(path.join(build,'narration.json'));
  const gate=lengthGate(narration);
  if(gate.checked)log(`predicted ${gate.predicted.toFixed(1)}s against a target of ${gate.target}s (the gate allows ${gate.allowance.toFixed(1)}s over)`);
  else log('plan.json has no targetSeconds: the length gate is off');
  if(gate.over&&!opts.allowLong){
   end(step,'stopped',{exitCode:3});
   console.log(`\nThe narration runs ${gate.predicted.toFixed(1)}s against a target of ${gate.target}s: ${gate.overBy.toFixed(1)}s over, more than the ${gate.allowance.toFixed(1)}s the gate allows. Stopped before recording.\n`);
   console.log(gateTable(narration));
   console.log('\nTrim the narration in the script\'s section 4 (first choice; re-approve and rerun plan_from_script.py), or raise --speed to at most 1.1. --allow-long skips this gate.');
   exitCode=3;throw null;
  }
  done(step);
  if(opts.stopAfter==='voice'){log('stopped after voice (--stop-after voice)');throw null;}

  // 5. Record, alone.
  const recording=readJson(path.join(build,'recording.json'));
  const {takeInputs}=await import('./capture.mjs');
  const inputs=takeInputs(root);
  const rawOk=recording?.raw&&fs.existsSync(path.isAbsolute(recording.raw)?recording.raw:path.join(root,recording.raw));
  const sameInputs=recording?.inputs&&['plan','record','narration'].every(k=>recording.inputs[k]===inputs[k]);
  if(recording?.complete&&rawOk&&sameInputs)skip('record','recording.json is complete and its plan, record.mjs and narration are unchanged');
  else{
   step=begin('record');
   r=await run('record',process.execPath,['record.mjs']);
   if(r.code!==0){fail(step,r.code,r.tail);throw failure;}
   done(step);
  }
  const plan=readJson(path.join(root,'plan.json'));
  const missingClips=(plan?.scenes||[]).filter(s=>s.clip&&!fs.existsSync(path.isAbsolute(s.clip)?s.clip:path.join(root,s.clip)));
  if(missingClips.length){
   console.log(`\nNative clips missing: ${missingClips.map(s=>`${s.id} (${s.clip})`).join(', ')}. Capture the native scenes (Stage 3), then rerun produce.`);
   exitCode=4;throw null;
  }
  if(opts.stopAfter==='record'){log('stopped after record (--stop-after record)');throw null;}

  // 6. Compose.
  step=begin('compose');
  r=await run('compose',python,['compose.py','--project','.','--threads',String(budget.threads)]);
  if(r.code!==0){fail(step,r.code,r.tail);throw failure;}
  done(step);
  if(opts.stopAfter==='compose'){log('stopped after compose (--stop-after compose)');throw null;}

  // 7. Finish: skipped when the composed file, the music options and the report's loudness block are unchanged.
  const composed=path.join(exports,'demo-1080p.mp4'),final=path.join(exports,'demo-final.mp4');
  // The key also holds the final file's own stamp, so a finish run by hand since (other music) is redone.
  const finishKey={composed:fileStamp(composed),music:opts.music?{file:path.resolve(root,opts.music),stamp:fileStamp(path.resolve(root,opts.music))}:null,volume:opts.musicVolume};
  const finishStamp=path.join(build,'finish.inputs');
  const report=readJson(path.join(exports,'recording-report.json'));
  const lastFinish=readJson(finishStamp);
  if(report?.loudness&&fileStamp(final)&&lastFinish&&JSON.stringify(lastFinish.key)===JSON.stringify(finishKey)&&JSON.stringify(lastFinish.final)===JSON.stringify(fileStamp(final)))skip('finish','the composed video, the music options and the final video are unchanged and the report has its loudness block');
  else{
   step=begin('finish');
   r=await run('finish',python,['finish.py','--project','.',...(opts.music?['--music',opts.music]:[]),...(opts.musicVolume?['--music-volume',opts.musicVolume]:[])]);
   if(r.code!==0){fail(step,r.code,r.tail);throw failure;}
   fs.writeFileSync(finishStamp,JSON.stringify({key:finishKey,final:fileStamp(final)})+'\n');
   done(step);
  }
  if(opts.stopAfter==='finish'){log('stopped after finish (--stop-after finish)');throw null;}

  // 8. QC frames: skipped when every scene's three frames are newer than the final video and its report.
  const qcDir=path.join(exports,'qc'),finalReport=readJson(path.join(exports,'recording-report.json'));
  const newest=Math.max(fileStamp(final)?.mtime||Infinity,fileStamp(path.join(exports,'recording-report.json'))?.mtime||Infinity);
  const frames=(finalReport?.scenes||[]).flatMap((sc,i)=>['a','b','c'].map(l=>path.join(qcDir,`${String(i+1).padStart(2,'0')}-${sc.id}-${l}.jpg`)));
  if(frames.length&&frames.every(f=>(fileStamp(f)?.mtime??-1)>=newest))skip('qc','every QC frame is newer than the final video and its report');
  else{
   step=begin('qc');
   r=await run('qc',python,['qc_frames.py','--project','.']);
   if(r.code!==0){fail(step,r.code,r.tail);throw failure;}
   done(step);
  }
 }catch(error){
  // null is a planned stop (the gate, missing native clips, --stop-after); exitCode is already set.
  if(error===failure&&failure)exitCode=1;
  else if(error!==null){console.error(`[produce] ${error?.stack||error}`);if(current)fail(current,1,[],String(error?.message||error));exitCode=1;}
 }finally{
  clearInterval(timer);
 }
 // 9. Timing.
 const recording=readJson(path.join(build,'recording.json'));
 const timing={result:exitCode===0?'done':exitCode===3?'length gate':exitCode===4?'native clips needed':'failed',exitCode,
  startedAt:new Date(t0).toISOString(),endedAt:new Date().toISOString(),seconds:Math.round((Date.now()-t0)/100)/10,
  budget,steps,stalls,finalizeSeconds:steps.some(st=>st.name==='record')?recording?.finalizeSeconds??null:null,busy:readJson(path.join(build,'machine.json'))?.busy||[],
  ...(failure?{failure:{step:failure.step,exitCode:failure.code,message:failure.message,lastLines:failure.tail}}:{})};
 fs.writeFileSync(path.join(build,'timing.json'),JSON.stringify(timing,null,2)+'\n');
 const cell=v=>v==null?'—':String(v);
 console.log(`\n[produce] timing (build/timing.json): budget ${budget.threads} thread(s) from ${budget.source}, affinity ${budget.affinity}, quota ${budget.quotaCpus??'none'}`);
 console.log(`${'step'.padEnd(15)}${'state'.padEnd(9)}${'wall s'.padStart(8)}${'cpu s'.padStart(8)}${'throttled s'.padStart(13)}${'stall s'.padStart(9)}`);
 for(const s of steps)console.log(`${s.name.padEnd(15)}${s.state.padEnd(9)}${cell(s.seconds).padStart(8)}${cell(s.cpuSeconds).padStart(8)}${cell(s.throttledSeconds).padStart(13)}${cell(s.stallSeconds).padStart(9)}`);
 console.log(`${'total'.padEnd(24)}${String(timing.seconds).padStart(8)}`);
 if(timing.finalizeSeconds!=null)console.log(`raw video finalize: ${timing.finalizeSeconds}s${timing.finalizeSeconds>15?' (above 15 s: something ran beside the take; see references/demo-stack.md §Machine budget)':''}`);
 if(stalls.length)console.log(`stalls: ${stalls.map(s=>`${s.seconds.toFixed(1)}s in ${s.step}`).join(', ')}`);
 if(failure){
  console.log(`\n[produce] FAILED at ${failure.step} (exit ${failure.code})${failure.message?`: ${failure.message}`:''}. Last lines:`);
  for(const l of failure.tail||[])console.log(`  ${l}`);
 }
 return exitCode;
}

// Create <cache>/venv-voice with the first Python 3.13-3.10 found and install kokoro-onnx into it.
async function createVoiceVenv(cache,run,log){
 const win=process.platform==='win32';
 const candidates=win?['-3.13','-3.12','-3.11','-3.10'].map(v=>['py',[v]])
  :['python3.13','python3.12','python3.11','python3.10','python3'].map(n=>[n,[]]);
 const ok=([cmd,pre])=>spawnSync(cmd,[...pre,'-c','import sys;assert (3,10)<=sys.version_info[:2]<=(3,13)'],{windowsHide:true}).status===0;
 const found=candidates.find(ok);
 if(!found)return null;
 const venv=path.join(cache,'venv-voice');
 log(`no voice Python imports kokoro_onnx; creating ${venv} with ${[found[0],...found[1]].join(' ')}`);
 let r=await run('venv',found[0],[...found[1],'-m','venv',venv]);
 if(r.code!==0)return null;
 const py=path.join(venv,win?path.join('Scripts','python.exe'):path.join('bin','python'));
 r=await run('pip',py,['-m','pip','install','kokoro-onnx==0.6.1','soundfile']);
 return r.code===0?py:null;
}
