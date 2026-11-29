// Optional smoke test against a locally saved, fingerprinted public client.
// No game startup, sign-in, room connection, or remote request is allowed.
const {chromium} = require('playwright');
const assert = require('node:assert/strict');
const {readFile} = require('node:fs/promises');
const {createHash} = require('node:crypto');
const path = require('node:path');

(async () => {
  if (process.argv.length !== 3) throw Error('Usage: node scripts/native-fog-test.cjs /path/to/main.dart.js');
  const source = await readFile(process.argv[2], 'utf8');
  assert.equal(createHash('sha256').update(source).digest('hex'),
    'ff77fdd0f7758f6c3c87121bba3902ec8e3d848baa8f04ba7064d6ef35fdfd2b',
    'Unknown client: inspect its runtime layout before updating this smoke test');
  const marker = 'var s=A.wQ';
  assert.equal(source.split(marker).length, 2);
  const browser = await chromium.launch({headless:true, channel:'chromium'});
  try {
    const page = await browser.newPage(), errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.route('**/*', route => route.request().isNavigationRequest()
      ? route.fulfill({contentType:'text/html', body:'<!doctype html><html><body><div id="main"></div></body></html>'})
      : route.abort());
    await page.goto('https://godfield.net/');
    for (const file of ['visibility.js', 'targets.js']) {
      await page.addScriptTag({path:path.resolve(__dirname, '../extension', file)});
    }
    await page.evaluate(() => { window.dartMainRunner = () => {}; });
    await page.addScriptTag({content:source.replace(marker, 'globalThis.nativeRuntime={A,B,t,$};' + marker)});
    await page.evaluate(() => {
      const {A,B,$} = nativeRuntime;
      $.t = {v:() => ({P:key => key})};
      window.enemy = A.tT({a:2,b:null,c:'Enemy',d:0,e:B.p,f:false});
      document.querySelector('#main').append(enemy.a);
      enemy.el(true);
      enemy.si1(true);
    });
    const status = () => page.evaluate(() => ({
      revealed:enemy.a.dataset.gfiFogVisible,
      masked:!!enemy.CW,
      attached:enemy.a.contains(enemy.z.a),
      opacity:getComputedStyle(enemy.z.a).opacity,
      selectable:enemy.a.contains(enemy.dy.a)
    }));
    const visible = {revealed:'true',masked:false,attached:true,opacity:'1',selectable:true};
    assert.deepEqual(await status(), visible);
    for (const hidden of [true, false, true]) {
      await page.evaluate(hidden => { enemy.aI(hidden); }, hidden);
      // Let the native Dart Future and Web Animation finish before checking.
      await page.waitForTimeout(650);
      assert.deepEqual(await status(), visible);
    }
    await page.evaluate(() => { enemy.si1(false); enemy.el(true); });
    assert.deepEqual(await status(), {...visible,selectable:false});
    assert.deepEqual(errors, []);
    console.log('PASS: actual November 28 client fog mask, repeated native animations, and target availability (offline).');
  } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
