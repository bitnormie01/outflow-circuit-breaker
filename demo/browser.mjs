// build-system demo-studio recorder (kit-only; not part of the vendored real-demo-video snapshot).
// Finds a Chromium for the recorder from a source that works, and makes sure Playwright's own ffmpeg
// (which recordVideo needs) exists. capture.mjs calls resolveChromium() and ensurePlaywrightFfmpeg().
//
// Chromium resolution order (the first that launches wins, and is logged):
//   1. CHROMIUM_EXECUTABLE, if that file exists;
//   2. <cache>/browser-verified.json, if its executable still exists and its version is the pinned one
//      (the only source accepted without a launch: it already passed one; Playwright's own default is
//      recorded with no path and reused as it is);
//   3. chrome-headless-shell at the version the pinned Playwright expects, from the tools cache, else
//      downloaded into it: npx @puppeteer/browsers install chrome-headless-shell@<version>;
//   4. full Chrome for Testing at that version, cached or downloaded the same way (chrome@<version>);
//   5. npx playwright install chromium --only-shell, then Playwright's own default (no executablePath).
// The headless shell comes first: it is what headless Playwright uses by default and needs fewer system
// libraries than full Chrome, which a minimal cloud image can't start. Every candidate except one from
// step 2 is launched before it is trusted (a child node process, 45 s): headless, a page, setContent,
// evaluate 1 + 1, close. A failure logs its first meaningful line and, on Linux, the `ldd` lines that say
// `not found`, then the next candidate is tried. The first that works is written to browser-verified.json.
// Tools cache: BUILD_SYSTEM_CACHE, else %LOCALAPPDATA%\build-system\cache (Windows) or
// ~/.cache/build-system (elsewhere). It holds binaries and models only, never a browser profile:
// every recording still launches a fresh, history-free browser context.
//
// CLI, run in the demo/ project:
//   node browser.mjs           resolve (downloading and launch-checking if needed) and print the result as JSON
//   node browser.mjs --verify  the same, but launch-check again even a browser-verified.json entry
//   node browser.mjs --check   resolve without downloading or launching; exit 1 if anything is missing (tollgate row 20)
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';

// Pinned with the date checked: 2026-12-20.
export const PUPPETEER_BROWSERS='@puppeteer/browsers@3.3.3';

export function cacheDir(){
 if(process.env.BUILD_SYSTEM_CACHE)return path.resolve(process.env.BUILD_SYSTEM_CACHE);
 if(process.platform==='win32')return path.join(process.env.LOCALAPPDATA||path.join(os.homedir(),'AppData','Local'),'build-system','cache');
 return path.join(os.homedir(),'.cache','build-system');
}

const log=message=>console.log(`[browser] ${message}`);
// The line of a failed command's output that says why (not a closing brace of a stack dump).
const why=result=>{
 const lines=String(`${result.stderr||''}\n${result.stdout||''}`).split(/\r?\n/).map(l=>l.trim()).filter(Boolean);
 return lines.find(l=>/error|failed|denied|forbidden|\b40[0-9]\b|ECONN|ENOTFOUND|ETIMEDOUT/i.test(l))||lines.filter(l=>!/^[\]}),]+$/.test(l)).pop()||String(result.error||'no output');
};
const exists=file=>{try{return fs.statSync(file).isFile();}catch{return false;}};

function playwrightCore(project){
 const require=createRequire(process.env.PLAYWRIGHT_PACKAGE||path.join(path.resolve(project),'package.json'));
 const corePackage=require.resolve('playwright-core/package.json');
 const browsers=JSON.parse(fs.readFileSync(path.join(path.dirname(corePackage),'browsers.json'),'utf8')).browsers;
 return {require,root:path.dirname(corePackage),browsers};
}

// Windows needs a shell to run npx.cmd (Node refuses .cmd files without one), so quote every argument.
function npx(args,{cwd}){
 const win=process.platform==='win32';
 const command=win?'npx.cmd':'npx';
 const quoted=win?args.map(a=>/[\s"&|<>^]/.test(a)?`"${a.replaceAll('"','""')}"`:a):args;
 // A stalled download must not hang the take: give up after 10 minutes and fall through to the next source.
 return spawnSync(command,['--yes',...quoted],{cwd,encoding:'utf8',shell:win,windowsHide:true,stdio:['ignore','pipe','pipe'],timeout:600000});
}

// Executables as @puppeteer/browsers lays them out: <root>/<browser>/<platform>-<version>/<folder>/<file>.
const LAYOUTS={
 chrome:[['chrome-linux64','chrome'],['chrome-win64','chrome.exe'],['chrome-win32','chrome.exe'],
  ['chrome-mac-arm64','Google Chrome for Testing.app','Contents','MacOS','Google Chrome for Testing'],
  ['chrome-mac-x64','Google Chrome for Testing.app','Contents','MacOS','Google Chrome for Testing']],
 'chrome-headless-shell':[['chrome-headless-shell-linux64','chrome-headless-shell'],['chrome-headless-shell-win64','chrome-headless-shell.exe'],
  ['chrome-headless-shell-win32','chrome-headless-shell.exe'],['chrome-headless-shell-mac-arm64','chrome-headless-shell'],
  ['chrome-headless-shell-mac-x64','chrome-headless-shell']],
};
function installedPath(root,browser,version){
 const dir=path.join(root,browser);
 let entries=[];try{entries=fs.readdirSync(dir);}catch{return null;}
 for(const entry of entries.filter(e=>e.endsWith(`-${version}`))){
  const found=LAYOUTS[browser].map(parts=>path.join(dir,entry,...parts)).find(exists);
  if(found)return found;
 }
 return null;
}

// Launch a candidate the way capture.mjs will, in a child process so a hung browser can't hang this one.
const LAUNCH_CHECK=`const {createRequire}=require('node:module');const path=require('node:path');
const req=createRequire(process.env.PLAYWRIGHT_PACKAGE||path.join(process.cwd(),'package.json'));
const {chromium}=req('playwright');const exe=process.env.DEMO_BROWSER_CANDIDATE;
(async()=>{const b=await chromium.launch({headless:true,...(exe?{executablePath:exe}:{})});
try{const p=await b.newPage();await p.setContent('<p>ok</p>');const v=await p.evaluate(()=>1+1);if(v!==2)throw new Error('evaluate returned '+v);}
finally{await b.close();}console.log('launch ok');})().catch(e=>{console.error(String(e&&e.message||e));process.exit(1);});`;
function launches(executablePath,project){
 const r=spawnSync(process.execPath,['-e',LAUNCH_CHECK],{cwd:project,encoding:'utf8',windowsHide:true,timeout:45000,
  env:{...process.env,DEMO_BROWSER_CANDIDATE:executablePath||''}});
 if(r.status===0)return {ok:true};
 // The browser's own complaint (a missing library) if it printed one, else the first line of Playwright's error.
 const lines=String(`${r.stderr||''}\n${r.stdout||''}`).replace(/\x1b\[[0-9;]*m/g,'').split(/\r?\n/).map(l=>l.trim()).filter(Boolean);
 const first=r.error?.code==='ETIMEDOUT'?'no answer within 45 s':
  lines.find(l=>/error while loading shared libraries|cannot open shared object|\[err\]/i.test(l))||lines[0]||String(r.error||`exit ${r.status}`);
 let missing=[];
 if(process.platform==='linux'&&executablePath){
  const ldd=spawnSync('ldd',[executablePath],{encoding:'utf8',timeout:10000});
  missing=String(ldd.stdout||'').split('\n').map(l=>l.trim()).filter(l=>/not found/.test(l));
 }
 return {ok:false,why:first,missing};
}

const verifiedFile=()=>path.join(cacheDir(),'browser-verified.json');

/**
 * @param {{project?:string, install?:boolean, verify?:boolean}} options
 *   install:false only looks: no download, no launch (tollgate --check). verify:true launch-checks even a
 *   browser-verified.json entry.
 * @returns {Promise<{executablePath:string|null, source:string, version:string}>} executablePath null means
 *   Playwright's own default (capture.mjs then launches without the option).
 */
export async function resolveChromium({project=process.cwd(),install=true,verify=false}={}){
 const {require,browsers}=playwrightCore(project);
 const version=browsers.find(b=>b.name==='chromium').browserVersion;
 const pick=(source,executablePath)=>{log(`chromium ${version} from ${source}: ${executablePath??"Playwright's default"}`);return {executablePath,source,version};};
 let verified=null;try{verified=JSON.parse(fs.readFileSync(verifiedFile(),'utf8'));}catch{}
 const stillVerified=executablePath=>!verify&&verified&&verified.version===version&&verified.executablePath&&verified.executablePath===executablePath&&exists(executablePath);
 // Accept a candidate only once it launches (install:false never launches: --check only looks).
 const accept=(source,executablePath)=>{
  if(!install||stillVerified(executablePath))return pick(source,executablePath);
  const result=launches(executablePath,project);
  if(result.ok){
   fs.mkdirSync(cacheDir(),{recursive:true});
   fs.writeFileSync(verifiedFile(),JSON.stringify({executablePath,source,version,verifiedAt:new Date().toISOString(),...(executablePath?{}:{playwrightDefault:true})},null,2)+'\n');
   return pick(`${source}, launch-checked`,executablePath);
  }
  log(`${source} did not launch (${executablePath??"Playwright's default"}): ${result.why}`);
  if(result.missing?.length)log(`missing system libraries:\n  ${result.missing.join('\n  ')}\n  fix: npx playwright install-deps chromium (needs root), or install the packages that provide them`);
  return null;
 };
 // 1. An explicit executable.
 if(process.env.CHROMIUM_EXECUTABLE){
  if(exists(process.env.CHROMIUM_EXECUTABLE)){const r=accept('CHROMIUM_EXECUTABLE',process.env.CHROMIUM_EXECUTABLE);if(r)return r;}
  else log(`CHROMIUM_EXECUTABLE is set but ${process.env.CHROMIUM_EXECUTABLE} does not exist; trying the next source`);
 }
 // 2. The browser that passed a launch check last time (Playwright's own default is recorded with no path).
 if(!verify&&verified?.version===version){
  if(verified.executablePath&&exists(verified.executablePath))return pick(`browser-verified.json (${verified.source}, checked ${verified.verifiedAt})`,verified.executablePath);
  if(verified.playwrightDefault&&!verified.executablePath)return pick(`browser-verified.json (${verified.source}, checked ${verified.verifiedAt})`,null);
 }
 // 3 and 4. chrome-headless-shell, then full Chrome for Testing: the tools cache, then a download into it.
 for(const browser of ['chrome-headless-shell','chrome']){
  const root=path.join(cacheDir(),browser);
  const cached=installedPath(root,browser,version);
  if(cached){const r=accept(`${browser} (tools cache)`,cached);if(r)return r;continue;}
  if(!install)continue;
  fs.mkdirSync(root,{recursive:true});
  const result=npx([PUPPETEER_BROWSERS,'install',`${browser}@${version}`,'--path',root],{cwd:project});
  const installed=installedPath(root,browser,version);
  if(result.status===0&&installed){const r=accept(`${browser} download (tools cache)`,installed);if(r)return r;}
  else log(`${browser}@${version} download failed: ${why(result)}`);
 }
 // 5. Playwright's own headless shell, then whatever Playwright launches by default.
 if(install){
  const pw=npx(['playwright','install','chromium','--only-shell'],{cwd:project});
  if(pw.status!==0)log(`npx playwright install chromium --only-shell failed: ${why(pw)}`);
  const r=accept("Playwright's own install",null);if(r)return r;
 }else{
  const {chromium}=require('playwright');
  if(exists(chromium.executablePath()))return pick('Playwright install',chromium.executablePath());
 }
 throw new Error(`No Chromium for the recorder launched (wanted chrome-headless-shell or Chrome for Testing ${version}). Set CHROMIUM_EXECUTABLE to a Chrome/Chromium ${version.split('.')[0]} executable, allow downloads from storage.googleapis.com or Playwright's host, or install the missing system libraries the log names; then run: node browser.mjs`);
}

function hasVp9(ffmpeg){
 const r=spawnSync(ffmpeg,['-hide_banner','-encoders'],{encoding:'utf8',windowsHide:true});
 return r.status===0&&/libvpx-vp9/.test(r.stdout);
}

function systemFfmpeg(){
 const names=process.platform==='win32'?['ffmpeg.exe']:['ffmpeg'];
 const found=[];
 if(process.env.DEMO_FFMPEG)found.push(process.env.DEMO_FFMPEG);
 for(const dir of (process.env.PATH||'').split(path.delimiter).filter(Boolean))for(const name of names)found.push(path.join(dir,name));
 const real=found.filter(exists).map(f=>{try{return fs.realpathSync(f);}catch{return f;}});
 return real.find(hasVp9)||null;
}

/**
 * recordVideo encodes with Playwright's own ffmpeg (ffmpeg-<revision>/ffmpeg-{linux,mac,win64.exe} in
 * Playwright's browsers folder). If `npx playwright install ffmpeg` is refused, put a system ffmpeg
 * that has libvpx-vp9 at that path (a symlink; a copy on Windows).
 * @returns {Promise<{path:string, source:string}>}
 */
export async function ensurePlaywrightFfmpeg({project=process.cwd(),install=true}={}){
 const {root,browsers}=playwrightCore(project);
 const revision=browsers.find(b=>b.name==='ffmpeg').revision;
 const env=process.env.PLAYWRIGHT_BROWSERS_PATH;
 const defaultCache=process.platform==='win32'?(process.env.LOCALAPPDATA||path.join(os.homedir(),'AppData','Local'))
  :process.platform==='darwin'?path.join(os.homedir(),'Library','Caches'):(process.env.XDG_CACHE_HOME||path.join(os.homedir(),'.cache'));
 const registry=env==='0'?path.join(root,'.local-browsers'):env?path.resolve(env):path.join(defaultCache,'ms-playwright');
 const name=process.platform==='win32'?'ffmpeg-win64.exe':process.platform==='darwin'?'ffmpeg-mac':'ffmpeg-linux';
 const target=path.join(registry,`ffmpeg-${revision}`,name);
 const pick=(source)=>{log(`Playwright ffmpeg from ${source}: ${target}`);return {path:target,source};};
 if(exists(target))return pick('already installed');
 if(!install)throw new Error(`Playwright's ffmpeg is missing at ${target}. Run: node browser.mjs`);
 const pw=npx(['playwright','install','ffmpeg'],{cwd:project});
 if(pw.status===0&&exists(target))return pick('npx playwright install ffmpeg');
 log(`npx playwright install ffmpeg failed: ${why(pw)}`);
 const system=systemFfmpeg();
 if(!system)throw new Error(`Playwright's ffmpeg is missing at ${target}, its download failed, and no ffmpeg with libvpx-vp9 was found (DEMO_FFMPEG or PATH). Install one (gyan.dev "full" on Windows) and run: node browser.mjs`);
 fs.mkdirSync(path.dirname(target),{recursive:true});
 if(process.platform==='win32')fs.copyFileSync(system,target);
 else fs.symlinkSync(path.resolve(system),target);
 // A copied shim (Scoop, Chocolatey) or a shared build without its DLLs won't run from the new place.
 if(!hasVp9(target)){
  fs.rmSync(target,{force:true});
  throw new Error(`${system} has libvpx-vp9 but does not run from ${target} (a shim or a shared build). Point DEMO_FFMPEG at a static ffmpeg.exe (gyan.dev "full") and run: node browser.mjs`);
 }
 return pick(`system ffmpeg with libvpx-vp9 (${system})`);
}

if(process.argv[1]&&path.resolve(process.argv[1])===fileURLToPath(import.meta.url)){
 const check=process.argv.includes('--check');
 try{
  const chromium=await resolveChromium({install:!check,verify:process.argv.includes('--verify')});
  const ffmpeg=await ensurePlaywrightFfmpeg({install:!check});
  console.log(JSON.stringify({cache:cacheDir(),chromium,ffmpeg},null,2));
 }catch(error){console.error(error.message);process.exit(1);}
}
