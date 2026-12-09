// End-to-end test of the web app against a running Drivik with an empty database.
//
//   DRIVIK_URL      base URL of the server (default https://127.0.0.1:8443)
//   DRIVIK_LOG      file holding the server's log, read for the one-time setup code (required)
//   DRIVIK_SHOTS    folder to save screenshots in (optional)
const { chromium } = require('playwright');
const fs = require('fs');
const os = require('os');
const crypto = require('crypto');
const path = require('path');

const BASE = process.env.DRIVIK_URL ?? 'https://127.0.0.1:8443';
const LOG = process.env.DRIVIK_LOG;
const SHOTS = process.env.DRIVIK_SHOTS;
if (!LOG) throw new Error('Set DRIVIK_LOG to the server log file.');
const ADMIN_PW = 'correct horse battery staple';
const errors = [];

const F = fs.mkdtempSync(path.join(os.tmpdir(), 'drivik-e2e-'));
for (const [name, size] of [
  ['Lake sunrise.jpg', 2_400_000], ['Family dinner.jpg', 1_800_000], ['Harbor at dusk.png', 3_100_000],
  ['Road trip.mp4', 25_000_000], ['Tax return 2025.pdf', 420_000], ['Lease agreement.pdf', 310_000],
  ['Budget 2026.xlsx', 88_000], ['Meeting notes.docx', 54_000], ['Site backup.tar.gz', 12_500_000],
  ['Morning playlist.mp3', 6_200_000], ['deploy.sh', 2_300], ['Recipes.md', 9_100], ['big-video.mkv', 200_000_000],
]) {
  fs.writeFileSync(path.join(F, name), crypto.randomBytes(size));
}

function code() {
  return fs.readFileSync(LOG, 'utf8').match(/setup code: (\S+)/)[1];
}

function check(cond, msg) {
  if (!cond) throw new Error('CHECK FAILED: ' + msg);
  console.log('ok -', msg);
}

async function shot(page, name) {
  if (!SHOTS) return;
  await page.waitForTimeout(700);
  await page.screenshot({ path: path.join(SHOTS, name + '.png') });
}

function watch(page, label) {
  // The test makes requests that must fail (wrong password, forbidden pages); the browser logs each one.
  const expected = (m) => m.text().startsWith('Failed to load resource: the server responded with a status of 4');
  page.on('console', (m) => { if ((m.type() === 'error' || m.type() === 'warning') && !expected(m)) errors.push(`${label} console ${m.type()}: ${m.text()}`); });
  page.on('pageerror', (e) => errors.push(`${label} pageerror: ${e.message}`));
}

async function apiCall(page, method, url, body) {
  return page.evaluate(async ({ method, url, body }) => {
    const r = await fetch('/api/v1' + url, { method, headers: { 'X-Drivik': '1', 'Content-Type': 'application/json' }, body: body ? JSON.stringify(body) : undefined });
    const t = await r.text();
    return { status: r.status, body: t ? JSON.parse(t) : null };
  }, { method, url, body });
}

async function waitUploads(page) {
  await page.waitForFunction(() => {
    const t = document.querySelector('.uploads h3')?.textContent ?? '';
    return t.includes('complete');
  }, null, { timeout: 120000 });
}

async function newContext(browser) {
  return browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2, colorScheme: 'light' });
}

(async () => {
  const browser = await chromium.launch();
  const ctx = await newContext(browser);
  const page = await ctx.newPage();
  watch(page, 'admin');

  await page.goto(BASE + '/');
  await page.waitForSelector('text=Set up Drivik');
  await page.fill('#code', code());
  await page.fill('#dn', 'Alex Morgan');
  await page.fill('#un', 'alex');
  await page.fill('#pw', ADMIN_PW);
  await page.fill('#pw2', ADMIN_PW);
  await shot(page, '01-setup');
  await page.click('button:has-text("Create admin")');
  await page.waitForSelector('text=Sign in to Drivik');
  const again = await page.evaluate(async () => (await fetch('/api/v1/setup')).json());
  check(again.needed === false, 'setup closes after the first admin');

  await page.fill('#un', 'alex');
  await page.fill('#pw', 'wrong password here');
  await page.click('button:has-text("Sign in")');
  await page.waitForSelector('.error-text');
  check(true, 'wrong password shows an error');
  await page.fill('#pw', ADMIN_PW);
  await shot(page, '02-login');
  await page.click('button:has-text("Sign in")');
  await page.waitForSelector('text=Your drive is empty');
  await shot(page, '03-empty-drive');

  await page.click('.rail .fab');
  await page.waitForSelector('.fabmenu');
  await shot(page, '04-new-menu');
  await page.click('.fabmenu button:has-text("New folder")');
  await page.fill('#nm', 'Photos');
  await page.click('.dialog button:has-text("Create")');
  await page.waitForSelector('.folder:has-text("Photos")');
  for (const name of ['Documents', 'Projects', 'Music', 'Backups']) {
    const r = await apiCall(page, 'POST', '/folders', { parent_id: null, name });
    check(r.status === 201, `create folder ${name}`);
  }
  const dup = await apiCall(page, 'POST', '/folders', { parent_id: null, name: 'photos' });
  check(dup.status === 409 && dup.body.code === 'NAME_CONFLICT', 'case-insensitive duplicate folder rejected');

  await page.goto(BASE + '/drive');
  await page.setInputFiles('#pick-files', ['Budget 2026.xlsx', 'Meeting notes.docx', 'Tax return 2025.pdf', 'Road trip.mp4', 'Site backup.tar.gz', 'Morning playlist.mp3', 'Recipes.md', 'deploy.sh'].map((f) => path.join(F, f)));
  await waitUploads(page);
  await shot(page, '05-uploads-done');
  await page.click('.uploads button[aria-label="Close uploads"]');

  const root = await apiCall(page, 'GET', '/folders/root/children');
  const photos = root.body.items.find((i) => i.name === 'Photos');
  const docs = root.body.items.find((i) => i.name === 'Documents');
  await page.goto(BASE + '/drive/' + photos.id);
  await page.waitForSelector('text=This folder is empty');
  await page.setInputFiles('#pick-files', ['Lake sunrise.jpg', 'Family dinner.jpg', 'Harbor at dusk.png'].map((f) => path.join(F, f)));
  await waitUploads(page);
  await page.click('.uploads button[aria-label="Close uploads"]');
  await page.waitForSelector('.card:has-text("Lake sunrise.jpg")');

  await page.setInputFiles('#pick-files', [path.join(F, 'Lake sunrise.jpg')]);
  await page.waitForSelector('.dialog:has-text("already exists")');
  await shot(page, '06-name-conflict');
  await page.click('.dialog button:has-text("Keep both")');
  await waitUploads(page);
  await page.click('.uploads button[aria-label="Close uploads"]');
  await page.waitForSelector('.card:has-text("Lake sunrise (1).jpg")');
  check(true, 'keep both creates a numbered copy');

  await page.click('.card:has-text("Harbor at dusk.png")');
  if (!(await page.$('.side'))) await page.click('button[aria-label="Toggle details"]');
  await page.waitForSelector('.side h3:has-text("Harbor at dusk.png")');
  await shot(page, '07-folder-details');

  const hash = (f) => crypto.createHash('sha256').update(fs.readFileSync(path.join(F, f))).digest('hex');
  const rootFiles = (await apiCall(page, 'GET', '/folders/root/children')).body.items;
  for (const name of ['Road trip.mp4', 'Recipes.md', 'Site backup.tar.gz']) {
    const item = rootFiles.find((i) => i.name === name);
    const got = await page.evaluate(async (id) => {
      const buf = await (await fetch(`/api/v1/items/${id}/content`)).arrayBuffer();
      const h = await crypto.subtle.digest('SHA-256', buf);
      return Array.from(new Uint8Array(h)).map((b) => b.toString(16).padStart(2, '0')).join('');
    }, item.id);
    check(got === hash(name), `download matches upload for ${name}`);
  }
  const video = rootFiles.find((i) => i.name === 'Road trip.mp4');
  const range = await page.evaluate(async (id) => {
    const r = await fetch(`/api/v1/items/${id}/content`, { headers: { Range: 'bytes=1048570-1048585' } });
    return { status: r.status, cr: r.headers.get('content-range'), bytes: Array.from(new Uint8Array(await r.arrayBuffer())) };
  }, video.id);
  const local = fs.readFileSync(path.join(F, 'Road trip.mp4')).subarray(1048570, 1048586);
  check(range.status === 206 && Buffer.from(range.bytes).equals(local), 'range request across a chunk boundary');

  const resume = await page.evaluate(async () => {
    const size = 3 * 1024 * 1024 + 123;
    const data = new Uint8Array(size);
    for (let i = 0; i < size; i++) data[i] = (i * 31) & 255;
    const h = { 'X-Drivik': '1', 'Content-Type': 'application/json' };
    const st = await (await fetch('/api/v1/uploads', { method: 'POST', headers: h, body: JSON.stringify({ parent_id: null, name: 'resume-test.bin', size }) })).json();
    const put = (from, to) => fetch(`/api/v1/uploads/${st.id}`, { method: 'PUT', headers: { 'X-Drivik': '1', 'Upload-Offset': String(from) }, body: data.slice(from, to) });
    const a = await (await put(0, 1024 * 1024 + 500)).json();
    const bad = await put(0, 10);
    const status = await (await fetch(`/api/v1/uploads/${st.id}`)).json();
    await put(status.received, size);
    const item = await (await fetch(`/api/v1/uploads/${st.id}/complete`, { method: 'POST', headers: h })).json();
    const back = new Uint8Array(await (await fetch(`/api/v1/items/${item.id}/content`)).arrayBuffer());
    const same = back.length === size && back.every((v, i) => v === data[i]);
    return { partial: a.received, badStatus: bad.status, same, id: item.id };
  });
  check(resume.partial === 1024 * 1024, 'partial chunk is dropped and resumed from the chunk boundary');
  check(resume.badStatus === 409, 'wrong offset rejected');
  check(resume.same, 'resumed upload is byte-identical');
  await apiCall(page, 'POST', `/items/${resume.id}/trash`);

  const csrf = await page.evaluate(async () => (await fetch('/api/v1/folders', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: '{"name":"x"}' })).status);
  check(csrf === 403, 'request without X-Drivik header is blocked');

  await page.goto(BASE + '/drive');
  await page.waitForSelector('.card:has-text("Road trip.mp4")');
  await page.click('.card:has-text("Tax return 2025.pdf")');
  await page.waitForSelector('.side h3:has-text("Tax return 2025.pdf")');
  await shot(page, '08-my-drive');

  await page.click('.card:has-text("Tax return 2025.pdf") button[aria-label^="More"]');
  await page.waitForSelector('.menu');
  await shot(page, '09-item-menu');
  await page.getByRole('menuitem', { name: 'Move', exact: true }).click();
  await page.waitForSelector('.dialog .picker .folder:has-text("Documents")');
  await page.click('.dialog .picker .folder:has-text("Documents")');
  await page.waitForSelector('.dialog .crumbs a:has-text("Documents")');
  await shot(page, '10-move-dialog');
  await page.click('.dialog button:has-text("Move here")');
  await page.waitForSelector('.snack:has-text("Moved")');
  check(true, 'move into Documents');
  for (const f of ['Lease agreement.pdf']) {
    await page.goto(BASE + '/drive/' + docs.id);
    await page.waitForSelector('.card:has-text("Tax return 2025.pdf")');
    await page.setInputFiles('#pick-files', [path.join(F, f)]);
    await waitUploads(page);
    await page.click('.uploads button[aria-label="Close uploads"]');
  }

  await page.goto(BASE + '/drive');
  await page.waitForSelector('.card:has-text("Road trip.mp4")');
  await page.click('.card:has-text("deploy.sh") button[aria-label^="More"]');
  await page.getByRole('menuitem', { name: 'Rename', exact: true }).click();
  await page.fill('#nm', 'deploy-home.sh');
  await page.click('.dialog button:has-text("Rename")');
  await page.waitForSelector('.card:has-text("deploy-home.sh")');
  check(true, 'rename');
  await page.click('.card:has-text("deploy-home.sh") button[aria-label^="More"]');
  await page.getByRole('menuitem', { name: 'Move to trash', exact: true }).click();
  await page.waitForSelector('.snack:has-text("moved to trash")');
  const backups = (await apiCall(page, 'GET', '/folders/root/children')).body.items.find((i) => i.name === 'Backups');
  await apiCall(page, 'POST', `/items/${backups.id}/trash`);

  await page.goto(BASE + '/trash');
  await page.waitForSelector('td:has-text("deploy-home.sh")');
  await shot(page, '11-trash');
  await page.click('tr:has-text("Backups") button:has-text("Restore")');
  await page.waitForSelector('.snack:has-text("Restored")');
  check(true, 'restore from trash');

  await page.goto(BASE + '/search?q=trip');
  await page.waitForSelector('td:has-text("Road trip.mp4")');
  check(true, 'search finds files');
  await page.goto(BASE + '/search?q=pdf');
  await page.waitForSelector('td:has-text("Lease agreement.pdf")');
  await shot(page, '12-search');

  await page.goto(BASE + '/drive');
  await page.waitForSelector('.card:has-text("Road trip.mp4")');
  await page.click('.group button[title="List"]');
  await page.evaluate(() => { localStorage.setItem('drivik.theme', 'dark'); document.documentElement.classList.add('dark'); });
  await shot(page, '13-list-dark');
  await page.evaluate(() => { localStorage.setItem('drivik.theme', 'light'); document.documentElement.classList.remove('dark'); });
  await page.click('.group button[title="Grid"]');

  await page.setInputFiles('#pick-files', [path.join(F, 'big-video.mkv')]);
  await page.waitForFunction(() => {
    const t = (document.querySelector('.up .small')?.textContent ?? '').trim();
    const m = t.match(/^([\d.]+) MB of/);
    return m && Number(m[1]) > 60;
  }, null, { timeout: 60000 });
  if (SHOTS) await page.screenshot({ path: path.join(SHOTS, '14-upload-progress.png') });
  await page.click('.uploads button[aria-label^="Cancel upload"]');
  await page.waitForSelector('.uploads .tag:has-text("Cancelled")');
  check(true, 'cancel upload');
  await page.waitForTimeout(1500);
  const ov = await apiCall(page, 'GET', '/admin/overview');
  check(ov.body.uploads_in_progress === 0, 'cancelled upload is removed on the server');
  await page.click('.uploads button[aria-label="Close uploads"]').catch(() => {});

  await page.goto(BASE + '/admin/users');
  await page.waitForSelector('td:has-text("alex")');
  const temp = {};
  for (const [dn, un, role] of [['Priya Shah', 'priya', 'user'], ['Marco Rossi', 'marco', 'user'], ['Sam Lee', 'sam', 'readonly']]) {
    await page.click('button:has-text("Add user")');
    await page.fill('#dn', dn);
    await page.fill('#un', un);
    await page.selectOption('#role', role);
    if (un === 'sam') await shot(page, '15-add-user');
    temp[un] = await page.inputValue('#tp');
    await page.click('.dialog button:has-text("Add user")');
    await page.waitForSelector('.dialog .secret');
    if (un === 'priya') await shot(page, '16-temp-password');
    await page.click('.dialog button:has-text("Done")');
  }
  const priyaCtx = await newContext(browser);
  const p2 = await priyaCtx.newPage();
  watch(p2, 'priya');
  await p2.goto(BASE + '/');
  await p2.fill('#un', 'priya');
  await p2.fill('#pw', temp.priya);
  await p2.click('button:has-text("Sign in")');
  await p2.waitForSelector('text=Choose a new password');
  const blocked = await apiCall(p2, 'GET', '/folders/root/children');
  check(blocked.status === 403, 'temporary password blocks the drive until changed');
  await p2.fill('#cur', temp.priya);
  await p2.fill('#np', 'priya long passphrase 42');
  await p2.fill('#np2', 'priya long passphrase 42');
  await shot(p2, '17-first-sign-in');
  await p2.click('button:has-text("Change password")');
  await p2.waitForSelector('text=Your drive is empty');
  const forbidden = await apiCall(p2, 'GET', '/admin/users');
  check(forbidden.status === 403, 'non-admin cannot reach admin API');
  const peek = await apiCall(p2, 'GET', `/folders/root/children?owner=${(await apiCall(page, 'GET', '/me')).body.id}`);
  check(peek.status === 404, "user cannot list another user's drive");
  await apiCall(p2, 'POST', '/folders', { parent_id: null, name: 'Client work' });
  await apiCall(p2, 'POST', '/folders', { parent_id: null, name: 'Private' });
  await p2.goto(BASE + '/drive');
  await p2.setInputFiles('#pick-files', ['Meeting notes.docx', 'Budget 2026.xlsx', 'Family dinner.jpg'].map((f) => path.join(F, f)));
  await waitUploads(p2);

  const samCtx = await newContext(browser);
  const p3 = await samCtx.newPage();
  watch(p3, 'sam');
  await p3.goto(BASE + '/');
  await p3.fill('#un', 'sam');
  await p3.fill('#pw', temp.sam);
  await p3.click('button:has-text("Sign in")');
  await p3.waitForSelector('text=Choose a new password');
  await p3.fill('#cur', temp.sam);
  await p3.fill('#np', 'sam read only pass 7');
  await p3.fill('#np2', 'sam read only pass 7');
  await p3.click('button:has-text("Change password")');
  await p3.waitForSelector('text=read-only');
  const roWrite = await apiCall(p3, 'POST', '/folders', { parent_id: null, name: 'nope' });
  check(roWrite.status === 403, 'read-only user cannot create folders');

  await page.goto(BASE + '/admin/users');
  await page.waitForSelector('td:has-text("priya")');
  await shot(page, '18-users');
  await page.click('tr:has-text("priya") button[aria-label^="Actions"]');
  await page.getByRole('menuitem', { name: 'Open drive', exact: true }).click();
  await page.waitForSelector('.notice:has-text("as an admin")');
  await page.waitForSelector('.card:has-text("Meeting notes.docx")');
  await shot(page, '19-admin-views-drive');

  await page.goto(BASE + '/admin');
  await page.waitForSelector('.stat');
  await shot(page, '20-admin-overview');
  await page.goto(BASE + '/admin/audit');
  await page.waitForSelector('td:has-text("admin.access")');
  await shot(page, '21-audit-log');
  await page.selectOption('#a-action', 'sign_');
  await page.click('button:has-text("Filter")');
  await page.waitForTimeout(500);
  const onlySign = await page.$$eval('tbody tr td:nth-child(3)', (tds) => tds.every((t) => t.textContent.startsWith('sign_')));
  check(onlySign, 'audit filter by action');
  const csv = await page.evaluate(async () => (await fetch('/api/v1/admin/audit.csv')).text());
  check(csv.split('\n')[0].includes('action'), 'audit CSV export');
  await page.goto(BASE + '/admin/settings');
  await page.waitForSelector('text=Keep trash for');
  await shot(page, '22-settings');
  await page.fill('input[name="trash_days"]', '45');
  await page.click('button:has-text("Save settings")');
  await page.waitForSelector('.snack:has-text("Settings saved")');
  check(true, 'settings saved');

  await page.goto(BASE + '/drive');
  await page.click('.avatar');
  await page.getByRole('menuitem', { name: 'Signed-in devices', exact: true }).click();
  await page.waitForSelector('.dialog .tag:has-text("This device")');
  await shot(page, '23-sessions');
  await page.click('.dialog button:has-text("Done")');

  await page.goto(BASE + '/admin/users');
  await page.click('tr:has-text("marco") button[aria-label^="Actions"]');
  await page.getByRole('menuitem', { name: 'Disable', exact: true }).click();
  await page.waitForSelector('tr:has-text("marco") .tag:has-text("Disabled")');
  check(true, 'disable user');
  const lastAdmin = await apiCall(page, 'PATCH', `/admin/users/${(await apiCall(page, 'GET', '/me')).body.id}`, { role: 'user' });
  check(lastAdmin.status >= 400, 'last admin cannot demote self');

  await p2.click('.avatar');
  await p2.getByRole('menuitem', { name: 'Sign out', exact: true }).click();
  await p2.waitForSelector('text=Sign in to Drivik');
  check(true, 'sign out');

  await browser.close();
  if (errors.length) throw new Error('Console or page errors:\n' + errors.join('\n'));
})()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => fs.rmSync(F, { recursive: true, force: true }));
