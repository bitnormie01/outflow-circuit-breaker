// build-system demo-studio recorder (kit-only; not part of the vendored real-demo-video snapshot).
// Title and outro cards rendered in the recording page itself, so they are recorded like any other scene
// and need no separate assembly step. Self-contained HTML with inline styles: no network, no file:// URLs,
// and drawn on about:blank so the app's Content-Security-Policy never applies to it.
//
// Use inside an ordinary scene with narration, e.g. in record.mjs:
//   import {showCard} from './cards.mjs';
//   await scene('title', async()=>{await showCard(page,'title',{project:'Acme',claim:'Pay anyone in one tap.'});});
//   await scene('outro', async()=>{await showCard(page,'outro',{repo:'https://github.com/o/r',track:'Track: Payments'});});
// setContent replaces the page, so the scene after a card starts with page.goto(plan.baseUrl).

const esc=s=>String(s??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));

const base=body=>`<!doctype html><html lang="en"><head><meta charset="utf-8"><title>card</title><style>
html,body{margin:0;width:100vw;height:100vh;background:#0B0D12;color:#E8EAF0;font-family:Arial,Helvetica,sans-serif;overflow:hidden}
#__demo_pointer{display:none!important}
.wrap{width:100%;height:100%;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:2.4vw;text-align:center;box-sizing:border-box;padding:0 8vw}
.name{font-size:5.4vw;font-weight:700;letter-spacing:-.02em;margin:0}
.claim{font-size:2.2vw;color:#AEB6C8;margin:0;max-width:70vw;line-height:1.35}
.qr{width:16vw;height:16vw;background:#fff;padding:1vw;border-radius:.8vw}
.qr svg{width:100%;height:100%;display:block}
.repo{font-size:1.9vw;font-family:Consolas,Menlo,monospace;margin:0}
.track{font-size:1.7vw;color:#AEB6C8;margin:0}
</style></head><body><div class="wrap">${body}</div></body></html>`;

/**
 * Show a full-viewport card in the recording page.
 * @param {import('playwright').Page} page
 * @param {'title'|'outro'} kind
 * @param {{project?:string,claim?:string,repo?:string,track?:string}} fields
 *   title: project name + one-line claim. outro: repo URL (also drawn as a QR code) + the track/bounty line.
 */
export async function showCard(page,kind,fields={}){
 let html;
 if(kind==='title'){
  if(!fields.project)throw new Error('showCard title needs fields.project');
  html=base(`<h1 class="name">${esc(fields.project)}</h1>${fields.claim?`<p class="claim">${esc(fields.claim)}</p>`:''}`);
 }else if(kind==='outro'){
  if(!fields.repo)throw new Error('showCard outro needs fields.repo');
  // qrcode 1.5.4 (pinned in package.json). Its SVG string is inlined: the card loads nothing.
  const {default:QRCode}=await import('qrcode');
  const svg=await QRCode.toString(fields.repo,{type:'svg',margin:0});
  html=base(`<div class="qr">${svg}</div><p class="repo">${esc(fields.repo)}</p>${fields.track?`<p class="track">${esc(fields.track)}</p>`:''}`);
 }else{
  throw new Error(`showCard kind must be 'title' or 'outro', not ${kind}`);
 }
 // build-system speed pass: leave the app's origin first. setContent on the app's page keeps that page's
 // Content-Security-Policy, which blocked the card's inline styles and clipped the QR (Asset Guard run).
 await page.goto('about:blank');
 await page.setContent(html,{waitUntil:'load'});
}
