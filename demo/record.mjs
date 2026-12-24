// Run from demo/. The check mode exercises the same assertions with no video or persistent state.
import fs from 'node:fs';
import assert from 'node:assert/strict';
import {marked} from 'marked';
import {chromium} from 'playwright';
import {resolveChromium} from './browser.mjs';
import {recordDemo} from './capture.mjs';
import {showCard} from './cards.mjs';

const check = process.argv.includes('--check');
const plan = JSON.parse(fs.readFileSync('plan.json','utf8'));
const project = plan.title;
const repo = 'https://github.com/bitnormie01/' + plan.baseUrl.split('/').at(-2);
const claim = "A review window for large withdrawals.";
const readme = fs.readFileSync('../README.md','utf8');
const style = `
body{background:#f3f6fa;margin:0;color:#17233a;font:22px/1.5 "Segoe UI",sans-serif}
header{position:fixed;top:0;left:0;right:0;background:#10243b;color:white;padding:17px 5%;font-size:21px;letter-spacing:.6px;z-index:5}
header b{color:#71e6c7;margin-right:24px}
main{margin:0 auto;padding:380px 0;width:90%}
h2{font-size:37px;letter-spacing:-1px} h3{color:#185a71}
table{width:100%;border-collapse:collapse;background:white;font-size:21px}
td,th{padding:12px 17px;text-align:left;border-bottom:1px solid #ccd7e6;overflow-wrap:anywhere}
th{background:#d7e5ee} a{color:#116184;text-decoration:none}
code{font:19px/1.55 Consolas,monospace;overflow-wrap:anywhere}
pre{background:#10243b;color:white;padding:24px;white-space:pre-wrap}
tr:hover,li:hover,p:hover{background:#fff0bb}img{display:none}li{padding:6px}
`;
async function run({page,scene,pointer}) {
  const wait = ms => page.waitForTimeout(check ? 50 : ms);
  const find = text => typeof text==='string' && text.startsWith('#') ? page.locator(text).first() :
    typeof text==='string'||text instanceof RegExp ? page.getByText(text).first() : text;
  const see = async text => {const node=find(text);await node.waitFor({state:'visible',timeout:12000});return node;};
  const focus = async (text, ms=2500) => {
    const node=await see(text);
    await node.evaluate(el=>el.scrollIntoView({block:'center',behavior:'instant'}));
    await pointer.move(node);
    await wait(ms);
  };
  const click = async text => pointer.click(await see(text));
  const app = async (suffix='') => {
    await page.goto(plan.baseUrl+suffix,{waitUntil:'domcontentloaded'});
    await page.locator('body').waitFor();
  };
  // Display repository evidence from the checked-out README, with external assets disabled.
  async function docs(text) {
    await page.goto('about:blank');
    const html=marked.parse(readme);
    await page.setContent(`<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'"><style>${style}</style><header><b>${project}</b> README.md &nbsp; / &nbsp; Stellar Testnet &nbsp; · &nbsp; Repository evidence</header><main>${html}</main>`);
    await page.evaluate(()=>document.querySelectorAll('img').forEach(el=>el.remove()));
    await focus(text,1450);
  }
  const shot = (id,fn) => scene(id,fn,{reset:async()=>{await page.goto('about:blank');await setup(id)}});
  await shot('s0',async()=>{await showCard(page,'title',{project,claim});await see(claim)});
  async function setup(id) {
    await app();
  }
  await shot('s1', async()=>{
    await app();
    await focus('Guard contract',3000);
    await focus('Queued withdrawals',3400);
    await focus('Review delay',2900);
  });
  await shot('s2', async()=>{
    await docs('withdraw 10 (paid)');
    await focus('withdraw 10 (paid)',2800);
    await focus('withdraw 50 (queued',3900);
    await focus('guardian vetoes #1',3500);
    await focus('assets back to vault',3000);
  });
  await shot('s3', async()=>{
    await docs('withdraw 8 (queued');
    await focus('withdraw 8 (queued',3300);
    await focus('anyone settles #2',4200);
    await focus('still within cap',2900);
  });
  await shot('s4', async()=>{
    await app();
    await focus('#alerts',2000);
    await docs('Sends each newly queued');
    await focus('other webhook',2400);
  });
  await shot('s5',async()=>{
    await showCard(page,'outro',{repo,track:'Stellar Hacks · Full Orbit'});
    await see(repo);await see('Stellar Hacks');await see(page.locator('.qr svg'));
  });
}
if(!check) {
  await recordDemo(run);
  const {execFileSync}=await import('node:child_process');
  execFileSync(process.env.DEMO_PYTHON || (process.platform==='win32'?'py':'python3'), ['align.py'], {stdio:'inherit'});
}
else {
  const {executablePath}=await resolveChromium({project:process.cwd(),install:false});
  const browser=await chromium.launch({executablePath});
  const page=await browser.newPage({viewport:plan.viewport,locale:'en-US'});
  const errors=[];
  page.on('pageerror',e=>errors.push(e.message));
  try{
    await run({page,scene:async(id,fn)=>{console.log(id);await fn()},pointer:{move:n=>n.hover(),click:n=>n.click()}});
    assert.deepEqual(errors,[]);
    console.log('PASS');
  }catch(e){console.error(e.message,(await page.locator('body').innerText()).slice(0,1350));process.exitCode=1}
  finally{await browser.close()}
}
