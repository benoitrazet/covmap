// HTML sidebar browser regression test. Run from a clean checkout with Node.js:
//   cargo build --release
//   npm install --prefix /tmp/covmap-browser-tests playwright@1.50.1
//   /tmp/covmap-browser-tests/node_modules/.bin/playwright install chromium
//   COVMAP_PLAYWRIGHT_MODULE=/tmp/covmap-browser-tests/node_modules/playwright \
//     node src/html_browser_test.cjs
// Linux may also need `playwright install-deps chromium` (system packages).
// Optional: COVMAP_BROWSER_EXECUTABLE selects an existing Chromium browser;
// COVMAP_BIN selects another built covmap binary. No dependency is installed
// in the repository. This is an opt-in gate; the Rust-only CI does not run it.
const {chromium} = require(process.env.COVMAP_PLAYWRIGHT_MODULE || 'playwright');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const {pathToFileURL} = require('node:url');
const {execFileSync} = require('node:child_process');
const {createHash} = require('node:crypto');
const assert = require('node:assert/strict');

function makeFixture() {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'covmap-sidebar-'));
  const binary = process.env.COVMAP_BIN || path.resolve(__dirname, '../target/release/covmap');
  const run = (...args) => execFileSync(binary, args, {cwd: root, stdio: 'pipe'});
  try {
    run('init');
    const rows = [];
    // Long files make scrolling observable; the first two entries share a line.
    const content = 'xy\n' + 'line\n'.repeat(160);
    for (const file of ['a.txt', 'b.txt', 'empty.txt']) {
      fs.writeFileSync(path.join(root, file), content);
      const specs = file === 'empty.txt' ? [['1', '161', 'unknown', 'skip', content]] : [
        ['1:1', '1:1', 'unknown', 'skip', 'x'],
        ['1:2', '1', 'review', 'label', 'y\n'],
        ['2', '50', 'unknown', 'linked', 'line\n'.repeat(49)],
        ['51', '100', 'unknown', 'broken', 'line\n'.repeat(50)],
        ['101', '161', '', 'empty', 'line\n'.repeat(61)],
      ];
      for (const [a, b, label, name, text] of specs) {
        const hash = createHash('sha256').update(text).digest('hex').slice(0, 16);
        rows.push([hash, file, a, b, label, file+'-'+name].join('\t'));
      }
    }
    fs.writeFileSync(path.join(root, '.covmap/coverings/source'), rows.join('\n')+'\n');
    const links = ['# source_covering=source', '# target_peer=.', '# target_covering=source'];
    for (const file of ['a.txt', 'b.txt']) {
      links.push(`@${file}-linked\t@${file}-linked`, `@${file}-broken\t@gone`, `@gone\t@${file}-broken`);
    }
    links.push('@b.txt-linked\t@a.txt-linked');
    fs.writeFileSync(path.join(root, '.covmap/connections/map'), links.join('\n')+'\n');
    run('html', '--connection', 'map', '-o', 'report.html');
    run('html', '--covering', 'source', '-o', 'standalone.html');
    return root;
  } catch (error) {
    fs.rmSync(root, {recursive: true, force: true});
    throw error;
  }
}

(async () => {
  const root = makeFixture();
  let browser;
  try {
    browser = await chromium.launch({
      executablePath: process.env.COVMAP_BROWSER_EXECUTABLE || undefined,
      headless: true,
    });
    const page = await browser.newPage({viewport:{width:1600,height:900}});
    const errors = [];
    page.on('pageerror', e=>errors.push(e.message));
    await page.goto(pathToFileURL(path.join(root, 'report.html')).href);
    const result = await page.evaluate(() => {
      const checks=[];
      function check(ok,msg) { if(!ok) throw new Error(msg); checks.push(msg); }
      const q = s=>document.querySelector(s);
      const calls=[];
      const scroll=Element.prototype.scrollIntoView;
      Element.prototype.scrollIntoView=function(options){calls.push(this); scroll.call(this,options);};
      function click(sel){calls.length=0; q(sel).click(); return calls.slice();}
      const source='#sidebar-source .file[data-file="a.txt"]';
      const other='#sidebar-source .file[data-file="b.txt"]';
      const srcBtn=source+' button';
      check(!q('#sidebar-source .file[data-file="__all__"] button'),'all-files count stays passive');
      check(click(source).length===0,'List file click only filters');
      let hit=click(srcBtn);
      check(currentView==='source' && hit.length===1 && hit[0].dataset.segid==='s1','List count opens Source at first labelled segment without heading scroll');
      check(q(source).classList.contains('active'),'cycle activates file');
      hit=click(srcBtn); check(hit.length===1 && hit[0].dataset.segid==='s2','cycle includes unknown linked segment');
      hit=click(srcBtn); check(hit.length===1 && hit[0].dataset.segid==='s3','cycle includes broken link without resolved counterpart');
      hit=click(srcBtn); check(hit.length===1 && hit[0].dataset.segid==='s1','cycle wraps and skips unknown/empty unlinked segments');
      hit=click(other+' button'); check(hit.length===1 && hit[0].dataset.segid==='s6' && !hit[0].closest('.src-file').classList.contains('hidden'),'inactive file becomes visible at its own first segment');
      hit=click(srcBtn); check(hit.length===1 && hit[0].dataset.segid==='s2','file cycles remain independent');
      hit=click('#sidebar-source .file[data-file="empty.txt"] button'); check(hit.length===0 && activeFile==='a.txt','empty cycle does not move or change selection');
      hit=click(source+' .name'); check(hit.length===1 && hit[0].classList.contains('src-file'),'normal Source click still goes to file heading');
      click('.view-toggle button[data-view="target"]');
      const tgt='#sidebar-target .file[data-target-file=".::source::a.txt"]';
      check(q(tgt+' .counts').textContent.includes('2 incoming link(s)'), 'Target retains incoming-segment count with multiple links');
      hit=click(tgt+' button'); check(hit.length===1 && hit[0].dataset.tgtId==='t0-1' && q(tgt).classList.contains('active'),'Target count includes labelled unlinked segment and selects file');
      hit=click(tgt+' button'); check(hit.length===1 && hit[0].dataset.tgtId==='t0-2','Target linked segment');
      hit=click(tgt+' button'); check(hit.length===1 && hit[0].dataset.tgtId==='t0-3','Target broken incoming link');
      hit=click(tgt+' button'); check(hit.length===1 && hit[0].dataset.tgtId==='t0-1','Target wraps');
      click('.view-toggle button[data-view="compare"]');
      const left='.cmp-files-a .file[data-cmp-file-a="a.txt"]';
      const right='.cmp-files-b .file[data-cmp-file-b=".::source::a.txt"]';
      hit=click(left+' button'); check(hit.length===1 && hit[0].dataset.cmpAId==='s1' && q(left).classList.contains('active'),'Compare left starts independently and only scrolls left');
      hit=click(right+' button'); check(hit.length===1 && hit[0].dataset.cmpBId==='t0-1' && q(right).classList.contains('active'),'Compare right starts independently and only scrolls right');
      for(const [sel,attr,ids] of [[left,'cmpAId',['s2','s3','s1']],[right,'cmpBId',['t0-2','t0-3','t0-1']]]) {
        for(const id of ids){hit=click(sel+' button');check(hit.length===1 && hit[0].dataset[attr]===id,`Compare cycle ${id}`);}
      }
      hit=click('.cmp-files-b .file[data-cmp-file-b=".::source::empty.txt"] button'); check(!hit.length,'Compare empty cycle is a no-op');
      click('.view-toggle button[data-view="source"]');
      hit=click(srcBtn); check(hit.length===1 && hit[0].dataset.segid==='s3','source cycle survives view switching');
      click('.flt[value="broken"]');
      hit=click(srcBtn); check(hit.length===1 && hit[0].dataset.segid==='s1','status filters do not change cycle membership');
      window.testCalls=calls;
      return checks;
    });
    const button=page.locator('#sidebar-source .file[data-file="a.txt"] button');
    assert.match(await button.getAttribute('aria-label'), /5 segments: cycle through this file.*including broken links/);
    await button.focus();
    await page.evaluate(()=>window.testCalls.length=0);
    await page.keyboard.press('Enter');
    assert.equal(await page.evaluate(()=>window.testCalls.length),1);
    assert.equal(await page.evaluate(()=>window.testCalls[0].dataset.segid),'s2');
    await page.evaluate(()=>window.testCalls.length=0);
    await page.keyboard.press('Space');
    assert.equal(await page.evaluate(()=>window.testCalls.length),1);
    assert.equal(await page.evaluate(()=>window.testCalls[0].dataset.segid),'s3');
    await page.goto(pathToFileURL(path.join(root, 'standalone.html')).href);
    await page.locator('#sidebar-source .file[data-file="a.txt"] button').click();
    assert.equal(await page.locator('.src-seg.flash').getAttribute('data-segid'),'s1');
    await page.locator('#sidebar-source .file[data-file="a.txt"] button').click();
    assert.equal(await page.locator('.src-seg.flash').getAttribute('data-segid'),'s1');
    assert.deepEqual(errors,[]);
    console.log(`PASS: ${result.length+5} browser checks (navigation, wrapping, independent state, empty files, keyboard, standalone, no script errors).`);
  } finally {
    if (browser) await browser.close();
    fs.rmSync(root, {recursive: true, force: true});
  }
})().catch(e=>{console.error(e);process.exit(1);});
