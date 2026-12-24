// build-system demo-studio recorder (kit-only). One CPU budget for every tool the pipeline runs, and the
// machine facts that tell a slow run's causes apart (references/demo-stack.md §Machine budget).
// Node built-ins only. compose.py's cpu_budget() follows the same rules; run.mjs passes the number on to
// every child as DEMO_THREADS, so Node and Python agree on it.
//
//   cpuBudget()      {threads, affinity, quotaCpus, override}
//                    threads = DEMO_THREADS (an integer >= 1) if set, else max(1, min(affinity, quotaCpus)).
//   cgroupCpu()      {usageSeconds, throttledSeconds, nrThrottled} from the cgroup, or null.
//   busyProcesses()  [{pid, cpu, command}] using more than 20% CPU (Linux, macOS; ps's %CPU, averaged over
//                    each process's life), not this process or the pids in {exclude}; [] elsewhere.
// DEMO_CGROUP_ROOT (default /sys/fs/cgroup) points the cgroup reads at test fixtures.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';

const cgroupRoot=()=>process.env.DEMO_CGROUP_ROOT||'/sys/fs/cgroup';
const read=file=>{try{return fs.readFileSync(file,'utf8').trim();}catch{return null;}};
const firstOf=(root,names)=>{for(const n of names){const v=read(path.join(root,n));if(v!==null)return v;}return null;};
// cgroup v1 mounts each controller in its own folder; some distributions join cpu and cpuacct.
const V1_CPU=['cpu','cpu,cpuacct','cpuacct,cpu'];
const V1_ACCT=['cpuacct','cpu,cpuacct','cpuacct,cpu'];
const linux=()=>process.platform==='linux'||Boolean(process.env.DEMO_CGROUP_ROOT);

/** CPUs the cgroup quota allows, rounded down; null when there is no quota (or not Linux). */
export function quotaCpus(){
 if(!linux())return null;
 const root=cgroupRoot();
 const v2=read(path.join(root,'cpu.max'));
 if(v2!==null){
  const [quota,period]=v2.split(/\s+/);
  if(quota==='max'||!Number(period))return null;
  return Math.floor(Number(quota)/Number(period));
 }
 const quota=firstOf(root,V1_CPU.map(d=>path.join(d,'cpu.cfs_quota_us')));
 const period=firstOf(root,V1_CPU.map(d=>path.join(d,'cpu.cfs_period_us')));
 if(quota===null||period===null||Number(quota)<0||!Number(period))return null;
 return Math.floor(Number(quota)/Number(period));
}

export function cpuBudget(){
 const affinity=typeof os.availableParallelism==='function'?os.availableParallelism():os.cpus().length;
 const quota=quotaCpus();
 const raw=process.env.DEMO_THREADS;
 const override=raw!==undefined&&/^\s*\d+\s*$/.test(raw)&&Number(raw)>=1?Number(raw):null;
 const threads=override??Math.max(1,Math.min(affinity,quota??affinity));
 return {threads,affinity,quotaCpus:quota,override};
}

export function cgroupCpu(){
 if(!linux())return null;
 const root=cgroupRoot();
 const stat=text=>Object.fromEntries(String(text||'').split('\n').map(l=>l.trim().split(/\s+/)).filter(p=>p.length===2).map(([k,v])=>[k,Number(v)]));
 const v2=read(path.join(root,'cpu.stat'));
 if(v2!==null&&/usage_usec/.test(v2)){
  const s=stat(v2);
  return {usageSeconds:s.usage_usec/1e6,throttledSeconds:(s.throttled_usec||0)/1e6,nrThrottled:s.nr_throttled||0};
 }
 const usage=firstOf(root,V1_ACCT.map(d=>path.join(d,'cpuacct.usage')));
 const v1=firstOf(root,V1_CPU.map(d=>path.join(d,'cpu.stat')));
 if(usage===null&&v1===null)return null;
 const s=stat(v1);
 return {usageSeconds:usage===null?null:Number(usage)/1e9,throttledSeconds:(s.throttled_time||0)/1e9,nrThrottled:s.nr_throttled||0};
}

export function busyProcesses({exclude=[]}={}){
 if(process.platform==='win32')return [];
 const r=spawnSync('ps',['-eo','pid,pcpu,comm'],{encoding:'utf8',timeout:5000});
 if(r.status!==0||!r.stdout)return [];
 return r.stdout.split('\n').slice(1).map(l=>l.trim().match(/^(\d+)\s+([\d.]+)\s+(.+)$/)).filter(Boolean)
  .map(([,pid,cpu,command])=>({pid:Number(pid),cpu:Number(cpu),command:command.trim()}))
  .filter(p=>p.cpu>20&&p.pid!==process.pid&&!exclude.includes(p.pid));
}

if(process.argv[1]&&path.resolve(process.argv[1])===fileURLToPath(import.meta.url)){
 console.log(JSON.stringify({budget:cpuBudget(),cgroup:cgroupCpu(),busy:busyProcesses()},null,2));
}
