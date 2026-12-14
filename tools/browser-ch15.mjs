#!/usr/bin/env node
// Real offline Chromium checks using CDP over a private pipe; no npm packages.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {createHash} from 'node:crypto';
import {mkdtemp, mkdir, readFile, writeFile, copyFile, rm} from 'node:fs/promises';
import {dirname, join, resolve} from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {setTimeout as delay} from 'node:timers/promises';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = join(root, 'docs/ch15-evidence');
assert(process.env.TMPDIR, 'Set TMPDIR to a scratch directory');
const work = await mkdtemp(join(process.env.TMPDIR, 'ch15-browser-'));
const downloads = join(work, 'downloads');
await mkdir(downloads);
const report = join(root, 'docs/trace.html');
const sha = data => createHash('sha256').update(data).digest('hex');
const reportHash = sha(await readFile(report));
const chromium = spawn(process.env.CHROMIUM || 'chromium', [
  '--headless=new', '--no-first-run', '--no-default-browser-check',
  '--disable-background-networking', '--disable-component-update',
  '--disable-extensions', '--remote-debugging-pipe',
  '--user-data-dir=' + join(work, 'profile'), 'about:blank',
], {stdio: ['ignore', 'ignore', 'pipe', 'pipe', 'pipe']});
let sequence = 0, buffer = '', stderr = '', session, finishedDownload;
const pending = new Map(), requests = [];
chromium.stderr.on('data', chunk => { stderr = (stderr + chunk).slice(-8000); });
function failPending(error) {
  for (const {reject, timer} of pending.values()) { clearTimeout(timer); reject(error); }
  pending.clear();
}
chromium.on('error', failPending);
chromium.on('exit', code => failPending(new Error('Chromium exited: ' + code + '\n' + stderr)));
chromium.stdio[4].setEncoding('utf8');
chromium.stdio[4].on('data', chunk => {
  buffer += chunk.toString();
  for (let end; (end = buffer.indexOf('\0')) !== -1;) {
    const message = JSON.parse(buffer.slice(0, end)); buffer = buffer.slice(end + 1);
    if (message.id) {
      const waiter = pending.get(message.id);
      if (!waiter) continue;
      pending.delete(message.id); clearTimeout(waiter.timer);
      if (message.error) waiter.reject(new Error(JSON.stringify(message.error)));
      else waiter.resolve(message.result);
    } else if (message.method === 'Browser.downloadProgress' && message.params.state === 'completed') {
      finishedDownload = message.params;
    } else if (message.method === 'Network.requestWillBeSent') {
      requests.push(message.params.request.url);
    }
  }
});
function cdp(method, params = {}, sessionId) {
  const id = ++sequence;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => { pending.delete(id); reject(new Error('CDP timeout: ' + method)); }, 15000);
    pending.set(id, {resolve, reject, timer});
    chromium.stdio[3].write(JSON.stringify({id, method, params, ...(sessionId ? {sessionId} : {})}) + '\0');
  });
}
const page = (method, params = {}) => cdp(method, params, session);
async function evaluate(expression) {
  const result = await page('Runtime.evaluate', {expression, returnByValue: true, awaitPromise: true});
  if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails));
  return result.result.value;
}
async function waitFor(predicate, message) {
  const deadline = Date.now() + 15000;
  while (Date.now() < deadline) { if (await predicate()) return; await delay(50); }
  throw new Error(message);
}
const repaint = () => evaluate('new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))');
const screenshots = {};
async function screenshot(name) {
  const {data} = await page('Page.captureScreenshot', {format: 'png', captureBeyondViewport: false});
  const bytes = Buffer.from(data, 'base64');
  await writeFile(join(work, name), bytes);
  screenshots[name] = sha(bytes);
}
const watchdog = setTimeout(() => chromium.kill('SIGTERM'), 120000);
try {
  const version = await cdp('Browser.getVersion');
  const {targetId} = await cdp('Target.createTarget', {url: 'about:blank'});
  ({sessionId: session} = await cdp('Target.attachToTarget', {targetId, flatten: true}));
  await page('Page.enable'); await page('Runtime.enable'); await page('Network.enable');
  await page('Page.addScriptToEvaluateOnNewDocument', {source: `
    window.__qa_errors=[];
    const original=console.error;
    console.error=(...args)=>{window.__qa_errors.push(args.map(String).join(' '));original(...args)};
    addEventListener('error', e=>window.__qa_errors.push(e.message));
    addEventListener('unhandledrejection', e=>window.__qa_errors.push(String(e.reason)));
  `});
  await page('Network.emulateNetworkConditions', {offline: true, latency: 0, downloadThroughput: 0, uploadThroughput: 0});
  await page('Emulation.setDeviceMetricsOverride', {width: 1440, height: 1000, deviceScaleFactor: 1, mobile: false});
  await page('Page.navigate', {url: pathToFileURL(report).href});
  await waitFor(() => evaluate('Boolean(window.traceReport)'), 'report did not initialize');
  await repaint();
  const desktop = await evaluate(await readFile(join(root, 'tools/trace_browser_checks.js'), 'utf8'));
  const desktop_final = await evaluate(`(() => {
    const svg=document.querySelector('#timeline svg'), width=Number(svg.getAttribute('width'));
    return {viewport:{width:innerWidth,height:innerHeight},
      axisLabelsFit:[...svg.querySelectorAll('text[y="18"]')].every(e=>{const b=e.getBBox();return b.x>=0&&b.x+b.width<=width}),
      overflow:document.documentElement.scrollWidth>innerWidth,consoleErrors:window.__qa_errors};
  })()`);
  assert(!desktop_final.overflow && desktop_final.axisLabelsFit && !desktop_final.consoleErrors.length);
  await evaluate('window.scrollTo(0,0)'); await repaint(); await screenshot('trace-desktop.png');
  await evaluate("window.scrollTo(0,document.getElementById('frames').closest('section').offsetTop)");
  await repaint(); await screenshot('trace-detail.png');

  await cdp('Browser.setDownloadBehavior', {behavior: 'allow', downloadPath: downloads, eventsEnabled: true});
  await evaluate("document.getElementById('export').click()");
  await waitFor(() => Boolean(finishedDownload), 'JSON download did not complete');
  const exportedBytes = await readFile(join(downloads, 'ccnuos-trace.json'));
  const exported = JSON.parse(exportedBytes);
  const expected = JSON.parse(await readFile(join(out, 'trace.json')));
  const {source, ...downloadedModel} = exported;
  assert.equal(source, 'trace.log'); assert.deepEqual(downloadedModel, expected);
  const exportedSummary = {bytes: exportedBytes.length, events: exported.stats.events,
    processes: exported.processes.length, complete: exported.complete, status: exported.status};

  await page('Emulation.setDeviceMetricsOverride', {width: 390, height: 844, deviceScaleFactor: 1, mobile: true});
  await evaluate('window.scrollTo(0,0)'); await repaint();
  const before = await evaluate("(() => {const t=document.getElementById('timeline');t.scrollLeft=0;return {page:scrollY,left:t.scrollLeft};})()");
  await evaluate("document.getElementById('timeline').scrollLeft=150"); await repaint();
  const mobile = await evaluate(`(() => {const t=document.getElementById('timeline');return {
    viewport:{width:innerWidth,height:innerHeight},pageWidth:document.documentElement.scrollWidth,
    overflow:document.documentElement.scrollWidth>innerWidth,timelineWidth:t.clientWidth,
    timelineScrollWidth:t.scrollWidth,timelineScrolls:t.scrollWidth>t.clientWidth,
    moved:{page:scrollY,left:t.scrollLeft},errors:window.__qa_errors};})()`);
  mobile.before = before;
  mobile.independent = mobile.moved.left >= 150 && mobile.moved.page === before.page;
  assert(!mobile.overflow && mobile.timelineScrolls && mobile.independent && !mobile.errors.length, JSON.stringify(mobile));
  await evaluate("document.getElementById('timeline').scrollLeft=0"); await repaint(); await screenshot('trace-mobile.png');
  assert(!requests.some(url => /^https?:/.test(url)), 'report attempted external requests');
  assert.equal(sha(await readFile(report)), reportHash, 'report changed during browser checks');
  const evidence = {browser: version.product, offline: true, desktop, desktop_final, export: exportedSummary,
    mobile, report_sha256: reportHash, template_sha256: sha(await readFile(join(root, 'tools/trace_view.html'))),
    parser_sha256: sha(await readFile(join(root, 'tools/trace_model.py'))),
    checks_sha256: sha(await readFile(join(root, 'tools/trace_browser_checks.js'))), screenshots};
  await mkdir(join(out, 'downloads'), {recursive: true});
  await copyFile(join(downloads, 'ccnuos-trace.json'), join(out, 'downloads/ccnuos-trace.json'));
  for (const name of Object.keys(screenshots)) await copyFile(join(work, name), join(out, name));
  await writeFile(join(out, 'browser.json'), JSON.stringify(evidence, null, 2) + '\n');
  console.log(JSON.stringify({browser: evidence.browser, checks: desktop.checks.length,
    events: desktop.events, mobile: mobile.independent, exportMatches: true, offline: true, report_sha256: reportHash}, null, 2));
} catch (error) {
  if (session) {
    try { await screenshot('browser-failure.png'); await copyFile(join(work, 'browser-failure.png'), join(out, 'browser-failure.png')); } catch {}
  }
  throw error;
} finally {
  clearTimeout(watchdog);
  if (chromium.exitCode === null && chromium.signalCode === null) {
    const exited = new Promise(resolve => chromium.once('exit', resolve));
    chromium.kill('SIGTERM');
    const timer = setTimeout(() => chromium.kill('SIGKILL'), 5000);
    await exited; clearTimeout(timer);
  }
  await rm(work, {recursive: true, force: true});
}
