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
    for (const file of ['a.txt', 'b.txt', 'empty.txt', 'unlinked.txt']) {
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
    const links = ['# source_covering=source', '# target_peer=.', '# target_covering=source'];
    for (const file of ['a.txt', 'b.txt']) {
      links.push(`@${file}-linked\t@${file}-linked`, `@${file}-broken\t@gone`, `@gone\t@${file}-broken`);
    }
    // Enough real files to overflow both file lists independently of content.
    for (let i = 0; i < 24; i++) {
      const file = `z${String(i).padStart(2, '0')}.txt`;
      fs.writeFileSync(path.join(root, file), 'x\n');
      const hash = createHash('sha256').update('x\n').digest('hex').slice(0, 16);
      rows.push([hash, file, '1', '1', 'review', file].join('\t'));
      links.push(`@${file}\t@${file}`);
    }
    fs.writeFileSync(path.join(root, '.covmap/coverings/source'), rows.join('\n')+'\n');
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

async function checkIndependentScrolling(page, report) {
  for (const viewport of [{width:1600, height:900}, {width:1000, height:640}]) {
    await page.setViewportSize(viewport);
    for (const mode of ['source', 'target']) {
      await page.goto(report);
      await page.locator(`.view-toggle button[data-view="${mode}"]`).click();
      const file = mode === 'source' ? '[data-file="b.txt"]' : '[data-target-file=".::source::b.txt"]';
      const row = `#sidebar-${mode} .file${file}`;
      await page.locator(`${row} .name`).click();
      const before = await page.evaluate(() => {
        const sidebar = document.getElementById('sidebar');
        const section = document.querySelector('main > section');
        sidebar.scrollTop = 20;
        return {
          sidebarTop: sidebar.getBoundingClientRect().top,
          sidebarScroll: sidebar.scrollTop,
          sidebarOverflow: sidebar.scrollHeight > sidebar.clientHeight,
          contentBottom: section.getBoundingClientRect().bottom,
          contentOverflow: section.scrollHeight > section.clientHeight,
        };
      });
      assert.ok(before.contentBottom <= viewport.height + 1, `${mode}: content pane fits viewport`);
      assert.ok(before.sidebarOverflow && before.contentOverflow, `${mode}: both panes scroll`);
      // First click visits the label near the top; second visits a deep segment.
      await page.locator(`${row} button`).click();
      await page.locator(`${row} button`).click();
      await page.waitForFunction(() => document.querySelector('main > section').scrollTop > 100);
      // Wait for smooth scrolling to settle before checking actual positions.
      await page.evaluate(async () => {
        let previous = '', stable = 0;
        for (let frame = 0; frame < 180 && stable < 4; frame++) {
          await new Promise(requestAnimationFrame);
          const current = [window.scrollY, document.querySelector('section').scrollTop].join(',');
          stable = current === previous ? stable + 1 : 0;
          previous = current;
        }
      });
      const after = await page.evaluate(() => ({
        sidebarTop: document.getElementById('sidebar').getBoundingClientRect().top,
        sidebarScroll: document.getElementById('sidebar').scrollTop,
        contentScroll: document.querySelector('section').scrollTop,
        windowScroll: window.scrollY,
        pageHeight: document.documentElement.scrollHeight,
      }));
      assert.equal(after.sidebarTop, before.sidebarTop, `${mode}: file list stays on screen`);
      assert.equal(after.sidebarScroll, before.sidebarScroll, `${mode}: cycling preserves file-list position`);
      assert.equal(after.windowScroll, 0, `${mode}: cycling does not scroll the document`);
      assert.ok(after.pageHeight <= viewport.height + 1, `${mode}: no outer vertical overflow`);
      await page.locator('#sidebar').evaluate(el => { el.scrollTop += 200; });
      assert.equal(await page.locator('section').evaluate(el => el.scrollTop), after.contentScroll,
        `${mode}: scrolling the file list leaves content in place`);
      // Compare must continue to fit and keep its own scrollable focus panels.
      await page.locator('.view-toggle button[data-view="compare"]').click();
      assert.ok(await page.locator('.cmp-focus-a').evaluate(el =>
        el.scrollHeight > el.clientHeight && el.getBoundingClientRect().bottom <= window.innerHeight),
        'Compare keeps an independent content scroller after switching views');
    }
  }
}

async function checkTargetFileContent(page, root) {
  const files = await page.locator('.tgt-file').evaluateAll(elements => elements.map(el => ({
    file: el.dataset.targetFile.split('::').slice(2).join('::'),
    text: el.querySelector('.tgt-pre').textContent,
  })));
  assert.ok(files.length > 0, 'fixture contains Target files');
  for (const {file, text} of files) {
    assert.ok(text === fs.readFileSync(path.join(root, file), 'utf8'),
      `Target ${file} must contain the file text without appended link details`);
  }
  return files.length;
}

async function checkCompareViewNavigation(page, report) {
  await page.goto(report);
  return page.evaluate(() => {
    const checks = [];
    function check(ok, message) { if (!ok) throw new Error(message); checks.push(message); }
    const q = sel => document.querySelector(sel);
    const calls = [];
    const scroll = Element.prototype.scrollIntoView;
    Element.prototype.scrollIntoView = function(options) { calls.push(this); scroll.call(this, options); };
    function click(sel) { calls.length = 0; q(sel).click(); return calls.slice(); }
    const view = mode => click(`.view-toggle button[data-view="${mode}"]`);
    const a = id => `.cmp-seg-a[data-cmp-a-id="${id}"]`;
    const b = id => `.cmp-seg-b[data-cmp-b-id="${id}"]`;
    function landed(mode, id) {
      const attr = mode === 'source' ? 'data-segid' : 'data-tgt-id';
      const el = q(`#view-${mode} [${attr}="${id}"]`);
      check(currentView === mode && calls.length === 1 && calls[0] === el,
        `${mode}: view toggle lands once on ${id}`);
      check(el.classList.contains('cmp-origin') && !el.closest('.src-file, .tgt-file').classList.contains('hidden'),
        `${mode}: ${id} is visible and marked as the Compare origin`);
      const row = q(`#sidebar-${mode} .file.active`);
      const file = el.closest('.src-file, .tgt-file');
      const key = mode === 'source' ? 'file' : 'targetFile';
      check(row && row.dataset[key] === file.dataset[key], `${mode}: active file matches ${id}`);
      if (mode === 'target') {
        check(el.textContent === q(b(id)).textContent,
          `target: landing on ${id} shows the same file segment as Compare`);
      }
    }
    view('compare');
    check(view('source').length === 0, 'no Compare selection means no forced jump');
    click('#sidebar-source .file[data-file="a.txt"]');
    view('compare');
    click(a('s7'));
    const first = q('.cmp-seg-b.cmp-current').dataset.cmpBId;
    click(a('s7'));
    const chosen = q('.cmp-seg-b.cmp-current').dataset.cmpBId;
    check(first !== chosen, 'fixture cycles between distinct target endpoints');
    view('source');
    landed('source', 's7');
    check(activeFile === 'b.txt', 'Compare landing reveals a file hidden by the old Source filter');
    click('#cmp-return');
    check(q(a('s7')).classList.contains('cmp-hot') && q(b(chosen)).classList.contains('cmp-hot'),
      'Back to Compare restores both endpoints of the selected link');
    view('target');
    landed('target', chosen);

    // Reverse direction: choose the second source of a many-to-one link.
    click('#cmp-return');
    click(b('t0-2'));
    const firstSource = q('.cmp-seg-a.cmp-current').dataset.cmpAId;
    click(b('t0-2'));
    const chosenSource = q('.cmp-seg-a.cmp-current').dataset.cmpAId;
    check(firstSource !== chosenSource, 'fixture cycles between distinct source endpoints');
    view('source');
    landed('source', chosenSource);
    click('#cmp-return');
    view('target');
    landed('target', 't0-2');

    view('compare');
    click(b('t0-2'));
    view('target');
    landed('target', 't0-2');

    // A link selected via ⇄ has no counterpart-cycle cursor.
    q('.tgt-block[data-tgt-id="t0-2"]').dispatchEvent(new MouseEvent('mouseover', {bubbles: true}));
    check(q('#tooltip').classList.contains('visible'), 'Target exposes incoming links on hover');
    click('#tooltip .tgt-to-cmp[data-a-id="s7"][data-b-id="t0-2"]');
    view('source');
    landed('source', 's7');
    click('#cmp-return');
    view('target');
    landed('target', 't0-2');
    q('.tgt-block[data-tgt-id="t0-2"]').dispatchEvent(new MouseEvent('mouseover', {bubbles: true}));
    click('#tooltip .tgt-to-src[data-segid="s7"]');
    check(currentView === 'source' && calls.length === 1 && calls[0].dataset.segid === 's7',
      'Target hover link still navigates to its source');

    // Explicit tooltip arrows must open their own segment, not an older link.
    view('compare');
    q(a('s1')).dispatchEvent(new MouseEvent('mouseover', {bubbles: true}));
    click('#tooltip .tt-open');
    landed('source', 's1');
    click('#cmp-return');
    q(b('t0-12')).dispatchEvent(new MouseEvent('mouseover', {bubbles: true}));
    click('#tooltip .tt-open');
    landed('target', 't0-12');

    view('compare');
    click(a('s3'));
    check(view('target').length === 0, 'missing target endpoint does not jump to a stale target');
    view('compare');
    view('source');
    landed('source', 's3');
    view('compare');
    click(b('t0-3'));
    check(view('source').length === 0, 'missing source endpoint does not jump to a stale source');
    view('compare');
    view('target');
    landed('target', 't0-3');

    // Sidebar cycling selects that side's segment instead of retaining an old link.
    view('compare');
    click('.cmp-files-b .file[data-cmp-file-b=".::source::unlinked.txt"] button');
    view('target');
    landed('target', 't0-12');
    return checks.length;
  });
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
    const contentChecks = await checkTargetFileContent(page, root);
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
      check(q(tgt+' .counts').textContent === '5 segments · 1 linked · 3 unlinked · 1 broken',
        'Target reports segment statuses, counting multiple incoming links only once');
      const fileNames = sel => Array.from(document.querySelectorAll(sel+' .file .name')).map(el => el.textContent);
      check(JSON.stringify(fileNames('#sidebar-source').slice(1)) === JSON.stringify(fileNames('#sidebar-target')),
        'Source and Target list all files of the same covering');
      check(JSON.stringify(fileNames('#sidebar-target')) === JSON.stringify(fileNames('.cmp-files-b')),
        'Target and Compare target list identical files');
      check(q(tgt+' .counts').textContent === q('.cmp-files-b .file[data-cmp-file-b=".::source::a.txt"] .counts').textContent,
        'Target and Compare share status counts');
      hit=click(tgt+' button'); check(hit.length===1 && hit[0].dataset.tgtId==='t0-1' && q(tgt).classList.contains('active'),'Target count includes labelled unlinked segment and selects file');
      hit=click(tgt+' button'); check(hit.length===1 && hit[0].dataset.tgtId==='t0-2','Target linked segment');
      hit=click(tgt+' button'); check(hit.length===1 && hit[0].dataset.tgtId==='t0-3','Target broken incoming link');
      hit=click(tgt+' button'); check(hit.length===1 && hit[0].dataset.tgtId==='t0-1','Target wraps');
      const unknownTarget='#sidebar-target .file[data-target-file=".::source::empty.txt"]';
      hit=click(unknownTarget+' .name');
      check(hit.length===1 && hit[0].classList.contains('tgt-file'), 'unknown-only unlinked target file is navigable');
      hit=click(unknownTarget+' button');
      check(!hit.length && q(unknownTarget).classList.contains('active'), 'unknown-only unlinked target cycle leaves selection and position alone');
      const unlinkedTarget='#sidebar-target .file[data-target-file=".::source::unlinked.txt"]';
      check(q(unlinkedTarget+' .counts').textContent === '5 segments · 0 linked · 5 unlinked · 0 broken',
        'wholly unlinked target file reports every segment');
      hit=click(unlinkedTarget+' button');
      check(hit.length===1 && hit[0].dataset.tgtId==='t0-12', 'Target cycles labels in a file without incoming links');
      hit=click(unlinkedTarget+' button');
      check(hit.length===1 && hit[0].dataset.tgtId==='t0-12', 'wholly unlinked target cycle wraps and skips unknown/empty labels');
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
    await checkIndependentScrolling(page, pathToFileURL(path.join(root, 'report.html')).href);
    const navigationChecks = await checkCompareViewNavigation(page, pathToFileURL(path.join(root, 'report.html')).href);
    assert.deepEqual(errors,[]);
    console.log(`PASS: ${result.length+5} sidebar checks, ${navigationChecks} Compare navigation checks, ${contentChecks} exact Target file-content checks, and 4 independent-scroll scenarios.`);
  } finally {
    if (browser) await browser.close();
    fs.rmSync(root, {recursive: true, force: true});
  }
})().catch(e=>{console.error(e);process.exit(1);});
