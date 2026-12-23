// End-to-end test of the web app against a running Drivik with an empty database.
//
//   DRIVIK_URL      base URL of the server (default https://127.0.0.1:8443)
//   DRIVIK_LOG      file holding the server's log, read for the one-time setup code (required)
//   DRIVIK_SHOTS    folder to save screenshots in (optional)
const { chromium } = require('playwright');
const fs = require('fs');
const os = require('os');
const crypto = require('crypto');
const https = require('https');
const { execFileSync } = require('child_process');
const path = require('path');

const BASE = process.env.DRIVIK_URL ?? 'https://127.0.0.1:8443';
const LOG = process.env.DRIVIK_LOG;
const SHOTS = process.env.DRIVIK_SHOTS;
if (!LOG) throw new Error('Set DRIVIK_LOG to the server log file.');
const ADMIN_PW = 'correct horse battery staple';
const errors = [];

const F = fs.mkdtempSync(path.join(os.tmpdir(), 'drivik-e2e-'));
for (const [name, size] of [
  ['Broken.jpg', 40_000],
  ['Budget 2026.xlsx', 88_000], ['Meeting notes.docx', 54_000], ['Site backup.tar.gz', 12_500_000],
  ['Morning playlist.mp3', 6_200_000], ['deploy.sh', 2_300], ['Recipes.md', 9_100], ['Shared plan.txt', 4_000], ['big-video.mkv', 200_000_000],
]) {
  fs.writeFileSync(path.join(F, name), crypto.randomBytes(size));
}
// Thumbnails, previews and shrinking need real pictures, videos and documents.
const media = (name, ...args) => execFileSync('ffmpeg', ['-loglevel', 'error', ...args, path.join(F, name)]);
const gradient = (name, from, to) =>
  media(name, '-f', 'lavfi', '-i', `gradients=s=1600x1200:c0=${from}:c1=${to}:x0=0:y0=0:x1=600:y1=1200:nb_colors=2`, '-frames:v', '1');
gradient('Lake sunrise.jpg', '0xffb36b', '0x3d5a98');
gradient('Family dinner.jpg', '0x8c3b2e', '0xf2d08a');
gradient('Harbor at dusk.png', '0x2b2d5c', '0xe58a7b');
media('Garden.jpg', '-f', 'lavfi', '-i', 'mandelbrot=s=1600x1200:start_scale=0.3', '-frames:v', '1');
media('Road trip.mp4', '-f', 'lavfi', '-i', 'mandelbrot=s=1280x720:rate=25', '-t', '3', '-c:v', 'libx264', '-preset', 'ultrafast', '-crf', '8', '-pix_fmt', 'yuv420p');
media('Clip.webm', '-f', 'lavfi', '-i', 'testsrc2=s=640x360:rate=25', '-f', 'lavfi', '-i', 'sine=frequency=440', '-t', '4', '-c:v', 'libvpx', '-c:a', 'libvorbis');
// No browser plays MPEG-2.
media('Camcorder.mpg', '-f', 'lavfi', '-i', 'testsrc2=s=640x360:rate=25', '-t', '2', '-c:v', 'mpeg2video');
const pdf = (name, pages) => {
  const ps = path.join(F, 'pages.ps');
  fs.writeFileSync(ps, '%!PS\n' + pages.map((text) => `<< /PageSize [595 842] >> setpagedevice /Helvetica findfont 34 scalefont setfont 60 740 moveto (${text}) show
    0.8 setgray 0 1 14 { 60 exch 660 exch 36 mul sub 470 12 rectfill } for showpage`).join('\n'));
  execFileSync('gs', ['-q', '-dBATCH', '-dNOPAUSE', '-sDEVICE=pdfwrite', '-o', path.join(F, name), ps]);
  fs.rmSync(ps);
};
pdf('Tax return 2025.pdf', ['Tax return 2025']);
pdf('Lease agreement.pdf', ['Lease agreement']);
pdf('Manual.pdf', ['Boiler manual', 'Safety', 'Yearly service']);
fs.writeFileSync(path.join(F, 'Notes.md'), '# Garden\n\n- Prune the roses\n- <script>document.title = "ran"</script>\n');
const hash = (f) => crypto.createHash('sha256').update(fs.readFileSync(path.join(F, f))).digest('hex');
media('Screenshot.png', '-f', 'lavfi', '-i', 'testsrc2=size=1920x1080', '-frames:v', '1');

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

async function waitJob(page, id) {
  for (let i = 0; i < 240; i++) {
    const s = (await apiCall(page, 'GET', `/items/${id}/shrink`)).body;
    if (s.job && s.job.status !== 'queued' && s.job.status !== 'running') return s;
    await page.waitForTimeout(500);
  }
  throw new Error('shrink job did not finish');
}

async function sha(page, url) {
  return page.evaluate(async (url) => {
    const h = await crypto.subtle.digest('SHA-256', await (await fetch(url)).arrayBuffer());
    return Array.from(new Uint8Array(h)).map((b) => b.toString(16).padStart(2, '0')).join('');
  }, '/api/v1' + url);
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
  await page.waitForSelector('.folder:has-text("Backups")');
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

  // As a Mac sends it: the accent is a character of its own.
  const macFile = { name: 'Cafe\u0301.txt', mimeType: 'text/plain', buffer: Buffer.from('menu') };
  await page.setInputFiles('#pick-files', macFile);
  await waitUploads(page);
  await page.click('.uploads button[aria-label="Close uploads"]');
  await page.setInputFiles('#pick-files', macFile);
  await page.waitForSelector('.dialog button:has-text("Replace")', { timeout: 5000 });
  await page.click('.dialog button:has-text("Skip them")');
  check(true, 'an accented name from a Mac is recognised as taken');

  await page.click('.card:has-text("Harbor at dusk.png")');
  if (!(await page.$('.side'))) await page.click('button[aria-label="Toggle details"]');
  await page.waitForSelector('.side h3:has-text("Harbor at dusk.png")');
  await shot(page, '07-folder-details');

  const rootFiles = (await apiCall(page, 'GET', '/folders/root/children')).body.items;
  for (const name of ['Road trip.mp4', 'Recipes.md', 'Site backup.tar.gz']) {
    const item = rootFiles.find((i) => i.name === name);
    check((await sha(page, `/items/${item.id}/content`)) === hash(name), `download matches upload for ${name}`);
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
  await p2.waitForSelector('.folder:has-text("Client work")');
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
  await p3.waitForSelector('text=Nothing shared with you yet');
  check(true, 'read-only user lands on Shared with me');
  const roWrite = await apiCall(p3, 'POST', '/folders', { parent_id: null, name: 'nope' });
  check(roWrite.status === 403, 'read-only user cannot create folders');

  // Sharing between users
  const adminId = (await apiCall(page, 'GET', '/me')).body.id;
  const inDays = (n) => new Date(Date.now() + n * 86400000).toISOString();
  await page.goto(BASE + '/drive');
  await page.click('.folder:has-text("Documents") button[aria-label^="More actions"]');
  await page.getByRole('menuitem', { name: 'Share', exact: true }).click();
  await page.fill('.dialog input[name="username"]', 'priya');
  await page.selectOption('.dialog select[name="role"]', 'editor');
  await page.getByRole('button', { name: 'Share', exact: true }).click();
  await page.waitForSelector('.dialog .setting:has-text("Priya Shah")');
  check(true, 'share a folder with a user');
  await shot(page, '24-share-dialog');
  await page.click('.dialog button:has-text("Done")');

  await p2.goto(BASE + '/drive');
  await p2.waitForSelector('.rail .badge');
  check(true, 'new share shows a badge');
  await p2.click('.rail a[href="/shared"]');
  await p2.waitForSelector('td:has-text("Documents")');
  check(!(await p2.$('.rail .badge')), 'opening Shared clears the badge');
  await shot(p2, '25-shared-with-me');
  await p2.click('tr:has-text("Documents")');
  await p2.waitForSelector('.crumbs a:has-text("Shared with me")');
  const shared = await apiCall(p2, 'GET', `/folders/${docs.id}/children`);
  check(shared.body.role === 'editor' && shared.body.path.length === 1 && !shared.body.admin_view, 'editor opens the folder, path starts at the shared folder');
  const ownerRoot = await apiCall(p2, 'GET', `/folders/root/children?owner=${adminId}`);
  check(ownerRoot.status === 404, "editor still cannot list the owner's drive");
  await p2.setInputFiles('#pick-files', [path.join(F, 'Shared plan.txt')]);
  await waitUploads(p2);
  const docsNow = await apiCall(page, 'GET', `/folders/${docs.id}/children`);
  const plan = docsNow.body.items.find((i) => i.name === 'Shared plan.txt');
  check(plan && plan.owner_id === adminId, "editor's upload belongs to the folder owner");
  const found = await apiCall(p2, 'GET', '/search?q=shared%20plan');
  check(found.body.some((i) => i.id === plan.id), 'search includes shared items');
  const moveOut = await apiCall(page, 'POST', `/items/${plan.id}/move`, { parent_id: null });
  check(moveOut.status === 409 && moveOut.body.code === 'SHARING_CHANGES', 'moving out of a shared folder asks first');
  const samUser = await apiCall(page, 'GET', '/users/lookup?username=sam');
  await apiCall(page, 'PUT', `/items/${docs.id}/shares/${samUser.body.id}`, { role: 'editor' });
  const samList = await apiCall(p3, 'GET', `/folders/${docs.id}/children`);
  const samWrite = await apiCall(p3, 'POST', '/folders', { parent_id: docs.id, name: 'nope' });
  check(samList.body.role === 'viewer' && samWrite.status === 403, 'read-only user given editor only views');
  const noUser = await apiCall(p2, 'GET', '/users/lookup?username=nobody');
  check(noUser.status === 404, 'unknown usernames are not found');

  // Share links
  await p2.goto(BASE + `/drive/${docs.id}`);
  await p2.click('.card:has-text("Shared plan.txt") button[aria-label^="More actions"]');
  await p2.getByRole('menuitem', { name: 'Share', exact: true }).click();
  await p2.click('.dialog button:has-text("Request a link")');
  await p2.fill('#lp', 'link password 123');
  await p2.fill('#lm', '1');
  await p2.fill('#lr', 'Send to the accountant');
  await shot(p2, '26-request-link');
  await p2.click('.dialog button:has-text("Send for approval")');
  await p2.waitForSelector('.dialog .tag:has-text("pending")');
  const pending = (await apiCall(p2, 'GET', `/items/${plan.id}/links`)).body[0];
  check(pending.status === 'pending' && !pending.token, 'a requested link waits for approval and has no URL');
  await p2.click('.dialog button:has-text("Done")');

  await page.goto(BASE + '/admin/links');
  await page.waitForSelector('.card-block:has-text("Send to the accountant")');
  await shot(page, '27-link-approval');
  await page.click('.card-block button:has-text("Approve")');
  await page.waitForSelector('text=No links here.');
  const approved = (await apiCall(p2, 'GET', `/items/${plan.id}/links`)).body[0];
  check(approved.status === 'active' && approved.token, 'an approved link gets its URL');

  const visitorCtx = await newContext(browser);
  const v = await visitorCtx.newPage();
  watch(v, 'visitor');
  const pageResp = await v.goto(`${BASE}/s/${approved.token}`);
  check(pageResp.headers()['x-robots-tag'] === 'noindex, nofollow' && pageResp.headers()['cache-control'] === 'no-store', 'link page is not indexed or cached');
  await v.waitForSelector('text=This link is protected');
  await v.fill('#lpw', 'wrong password here');
  await v.click('button:has-text("Open")');
  await v.waitForSelector('.error-text');
  check(true, 'wrong link password is refused');
  await v.fill('#lpw', 'link password 123');
  await v.click('button:has-text("Open")');
  await v.waitForSelector('h2:has-text("Shared plan.txt")');
  await shot(v, '28-public-link');
  const [dl] = await Promise.all([v.waitForEvent('download'), v.click('a:has-text("Download")')]);
  const got = crypto.createHash('sha256').update(fs.readFileSync(await dl.path())).digest('hex');
  check(got === hash('Shared plan.txt'), 'visitor downloads the exact file');
  const status = (u) => v.evaluate(async (url) => (await fetch(url)).status, u);
  check((await status(`/api/v1/s/${approved.token}/items/${plan.id}/content`)) === 404, 'the download limit stops a second download');

  const drop = await apiCall(page, 'POST', `/items/${docs.id}/links`, { access: 'file_drop', expires_at: inDays(3), reason: 'Collect receipts' });
  check(drop.status === 201, 'admin requests a file drop link');
  const ok = await apiCall(page, 'POST', `/admin/links/${drop.body.id}/approve`, { revision: drop.body.revision });
  check(ok.body.self_approved === true, 'admin self-approval is recorded');
  await v.goto(`${BASE}/s/${ok.body.token}`);
  await v.waitForSelector('text=Send files to');
  await v.setInputFiles('#link-files', [path.join(F, 'deploy.sh')]);
  await waitUploads(v);
  const docsAfterDrop = await apiCall(page, 'GET', `/folders/${docs.id}/children`);
  check(docsAfterDrop.body.items.some((i) => i.name.startsWith('deploy')), 'file drop upload lands in the folder');
  check((await status(`/api/v1/s/${ok.body.token}/folders/${docs.id}/children`)) === 403, 'file drop visitors cannot list the folder');
  await apiCall(page, 'PATCH', `/links/${drop.body.id}`, { access: 'file_drop', expires_at: inDays(5), reason: 'Collect receipts until Friday' });
  check((await status(`/api/v1/s/${ok.body.token}`)) === 404, 'a changed link stops until approved again');
  const stale = await apiCall(page, 'POST', `/admin/links/${drop.body.id}/approve`, { revision: drop.body.revision });
  check(stale.status === 409, 'approving an outdated request is refused');
  await apiCall(page, 'DELETE', `/links/${drop.body.id}`);
  const revoked = (await apiCall(page, 'GET', `/items/${docs.id}/links`)).body.find((l) => l.id === drop.body.id);
  check(revoked.status === 'revoked', 'turn off a link');

  // A link reaches only its own folder, and only with its own access
  const dlink = await apiCall(page, 'POST', `/items/${docs.id}/links`, { access: 'download', expires_at: inDays(2), reason: 'Boundary check' });
  const t = (await apiCall(page, 'POST', `/admin/links/${dlink.body.id}/approve`, { revision: dlink.body.revision })).body.token;
  const adminRoot = (await apiCall(page, 'GET', '/folders/root/children')).body.items;
  const outsideFile = adminRoot.find((i) => i.kind === 'file');
  const outsideFolder = adminRoot.find((i) => i.kind === 'folder' && i.id !== docs.id);
  check((await status(`/api/v1/s/${t}/items/${outsideFile.id}/content`)) === 404
    && (await status(`/api/v1/s/${t}/folders/${outsideFolder.id}/children`)) === 404, 'a link cannot reach items outside its folder');
  const dlRename = await v.evaluate(async (url) => (await fetch(url, { method: 'POST', headers: { 'X-Drivik': '1', 'Content-Type': 'application/json' }, body: '{"name":"x.txt"}' })).status,
    `/api/v1/s/${t}/items/${plan.id}/rename`);
  check(dlRename === 403, 'a download link cannot rename');
  await apiCall(page, 'DELETE', `/links/${dlink.body.id}`);

  // Moving a user to Read-only freezes their files
  const priyaId = (await apiCall(page, 'GET', '/users/lookup?username=priya')).body.id;
  const clientWork = (await apiCall(p2, 'GET', '/folders/root/children')).body.items.find((i) => i.name === 'Client work');
  await apiCall(page, 'PATCH', `/admin/users/${priyaId}`, { role: 'readonly' });
  const ownRename = await apiCall(p2, 'POST', `/items/${clientWork.id}/rename`, { name: 'Renamed' });
  const adminRename = await apiCall(page, 'POST', `/items/${clientWork.id}/rename`, { name: 'Renamed' });
  const frozenActivity = await apiCall(page, 'GET', `/items/${clientWork.id}/activity`);
  await apiCall(page, 'PATCH', `/admin/users/${priyaId}`, { role: 'user' });
  check(frozenActivity.status === 200, "an admin sees the activity of a read-only user's files");
  check(ownRename.status === 403 && adminRename.status === 403, "nobody can change a read-only user's files");

  await page.goto(BASE + '/admin/access');
  await page.waitForSelector('td:has-text("Documents")');
  await shot(page, '29-admin-access');
  const shareAudit = await apiCall(page, 'GET', '/admin/audit?action=link.&limit=50');
  const actions = shareAudit.body.map((a) => a.action);
  check(['link.request', 'link.approve', 'link.download', 'link.password', 'link.update', 'link.revoke'].every((a) => actions.includes(a)), 'link activity is in the audit log');

  // Shrinking
  await page.evaluate(() => localStorage.setItem('drivik.shrink', 'medium'));
  await page.goto(BASE + '/drive');
  await page.waitForSelector('.folder:has-text("Backups")');
  await page.setInputFiles('#pick-files', ['Screenshot.png', 'Shared plan.txt'].map((f) => path.join(F, f)));
  await waitUploads(page);
  await page.evaluate(() => localStorage.removeItem('drivik.shrink'));
  await page.click('.uploads button[aria-label="Close uploads"]');
  const top = (await apiCall(page, 'GET', '/folders/root/children')).body.items;
  const png = top.find((i) => i.name === 'Screenshot.png');
  const txt = top.find((i) => i.name === 'Shared plan.txt');
  const pngSize = fs.statSync(path.join(F, 'Screenshot.png')).size;
  const pngState = await waitJob(page, png.id);
  check(pngState.job.status === 'done' && pngState.job.level === 'medium' && pngState.shrunk.original_size === pngSize, 'image shrunk after upload');
  const shrunkPng = (await apiCall(page, 'GET', `/items/${png.id}`)).body;
  check(shrunkPng.size < pngSize, 'shrunk image is smaller');
  check((await waitJob(page, txt.id)).job.status === 'no_gain', 'file with nothing to shrink is kept as it was');
  const versions = async (p, id) => (await apiCall(p, 'GET', `/items/${id}/versions`)).body;
  const original = (await versions(page, png.id)).find((v) => v.kind === 'original');
  check((await sha(page, `/items/${png.id}/versions/${original.id}/content`)) === hash('Screenshot.png'), 'original download matches upload');
  const reshrink = await apiCall(page, 'POST', `/items/${png.id}/shrink`, { level: 'high' });
  check(reshrink.status === 409 && reshrink.body.code === 'ALREADY_SHRUNK', 'a shrunk file is not shrunk again');
  await page.goto(BASE + '/drive');
  await page.click(`.card:has-text("${shrunkPng.name}")`);
  if (!(await page.$('.side'))) await page.click('button[aria-label="Toggle details"]');
  await page.waitForSelector('.ver:has-text("Original")');
  await shot(page, '30-shrunk-details');
  await page.click('.ver:has-text("Original") button[title="Restore"]');
  await page.click('.dialog button:has-text("Restore")');
  await page.waitForSelector('.snack:has-text("The earlier version is back")');
  const restored = (await apiCall(page, 'GET', `/items/${png.id}`)).body;
  check(restored.size === pngSize && restored.name === 'Screenshot.png', 'restore original');
  check((await sha(page, `/items/${png.id}/content`)) === hash('Screenshot.png'), 'restored file matches upload');
  await page.goto(BASE + '/admin/jobs');
  await page.click('button:has-text("Finished")');
  await page.waitForSelector('td:has-text("Shared plan.txt")');
  await shot(page, '31-jobs');
  const settings = (await apiCall(page, 'GET', '/admin/settings')).body;
  await apiCall(page, 'PUT', '/admin/settings', { ...settings, shrink_enabled: false });
  const off = await apiCall(page, 'POST', `/items/${png.id}/shrink`, {});
  await apiCall(page, 'PUT', '/admin/settings', { ...settings, shrink_enabled: true });
  check(off.status === 400 && off.body.code === 'SHRINK_OFF', 'admin can turn shrinking off');
  await apiCall(page, 'PUT', '/admin/settings', { ...settings, original_policy: 'replace' });
  await apiCall(page, 'POST', `/items/${png.id}/shrink`, { level: 'medium' });
  const replaced = await waitJob(page, png.id);
  const noOriginal = (await versions(page, png.id)).some((v) => v.kind === 'original');
  await apiCall(page, 'PUT', '/admin/settings', settings);
  check(replaced.job.status === 'done' && !replaced.shrunk.original_kept && !noOriginal, 'with Delete, the original is gone after shrinking');
  const kept = await page.evaluate(async (id) => (await fetch(`/api/v1/items/${id}/content`)).arrayBuffer().then((b) => b.byteLength), png.id);
  check(kept === replaced.job.output_size, 'the shrunk file still downloads');

  // Browsing: thumbnails, previews, stars, recent, activity and shortcuts
  const garden = (await apiCall(page, 'POST', '/folders', { parent_id: null, name: 'House and garden' })).body;
  await page.goto(BASE + '/drive/' + garden.id);
  await page.waitForSelector('text=This folder is empty');
  await page.setInputFiles('#pick-files', ['Garden.jpg', 'Manual.pdf', 'Clip.webm', 'Camcorder.mpg', 'Notes.md', 'Broken.jpg'].map((f) => path.join(F, f)));
  await waitUploads(page);
  await page.click('.uploads button[aria-label="Close uploads"]');
  await page.waitForFunction(() => ['Garden.jpg', 'Manual.pdf', 'Clip.webm', 'Camcorder.mpg'].every((n) =>
    document.querySelector(`.card[aria-label="${n}"] .thumb img`)?.naturalWidth > 0), null, { timeout: 30000 });
  check(true, 'thumbnails for a picture, a PDF and videos');
  const files = Object.fromEntries((await apiCall(page, 'GET', `/folders/${garden.id}/children`)).body.items.map((i) => [i.name, i]));
  const get = (p, u) => p.evaluate(async (url) => {
    const r = await fetch('/api/v1' + url);
    return { status: r.status, type: r.headers.get('content-type'), text: new TextDecoder('latin1').decode(await r.arrayBuffer()) };
  }, u);
  const broken = await apiCall(page, 'GET', `/items/${files['Broken.jpg'].id}/preview/info`);
  check(broken.body.view === 'none' && (await get(page, `/items/${files['Broken.jpg'].id}/thumbnail`)).status === 404, 'a damaged picture has no preview');

  await page.focus('.card[aria-label="Garden.jpg"]');
  await page.keyboard.press('Enter');
  await page.waitForFunction(() => document.querySelector('.viewer .pages img')?.naturalWidth > 1000);
  check(true, 'Enter opens a picture');
  await shot(page, '32-preview-picture');
  await page.keyboard.press('ArrowRight');
  await page.waitForFunction(() => document.querySelectorAll('.viewer .pages.many img').length === 3 && document.querySelector('.viewer .pages img').naturalWidth > 0);
  check(true, 'the arrow key opens the next file, a PDF with 3 pages');
  await shot(page, '33-preview-pdf');
  const manual = `/items/${files['Manual.pdf'].id}/preview`;
  const page3 = await get(page, manual + '/3');
  check(page3.status === 200 && page3.type === 'image/webp' && (await get(page, manual + '/4')).status === 404, 'PDF pages are pictures, and only existing pages');
  await page.keyboard.press('ArrowRight');
  await page.waitForSelector('.viewer pre:has-text("Prune the roses")');
  check((await page.textContent('.viewer pre')).includes('<script>') && (await page.title()) !== 'ran', 'text is shown as text');
  await page.keyboard.press('Escape');
  await page.waitForSelector('.viewer', { state: 'detached' });
  check((await page.evaluate(() => document.activeElement.getAttribute('aria-label'))) === 'Garden.jpg', 'Esc closes the preview and gives the focus back');
  await page.dblclick('.card[aria-label="Clip.webm"]');
  await page.waitForFunction(() => { const e = document.querySelector('.viewer video'); return e?.videoWidth === 640 && e.currentTime > 0; });
  await page.evaluate(() => { document.querySelector('.viewer video').currentTime = 3; });
  await page.waitForFunction(() => document.querySelector('.viewer video').currentTime > 3);
  check(true, 'a video plays and seeks');
  await page.click('.viewer [aria-label="Close preview"]');
  await page.waitForSelector('.viewer', { state: 'detached' });
  await page.dblclick('.card[aria-label="Camcorder.mpg"]');
  await page.waitForSelector('.viewer h2:has-text("can’t play")');
  check(!!(await page.$('.viewer a:has-text("Download")')), 'a video the browser cannot play offers a download');
  await page.goBack();
  await page.waitForSelector('.viewer', { state: 'detached' });
  check(page.url().endsWith(garden.id) && !!(await page.$('.card[aria-label="Clip.webm"]')), 'Back closes a preview and stays in the folder');

  await page.focus('.card[aria-label="Broken.jpg"]');
  await page.keyboard.press('ArrowRight');
  await page.keyboard.press('s');
  await page.waitForSelector('.card[aria-label="Camcorder.mpg"] .star');
  check(true, 'arrow keys move and S stars');
  await page.focus('.card[aria-label="Broken.jpg"]');
  await page.keyboard.press('F2');
  await page.fill('#nm', 'Damaged.jpg');
  await page.keyboard.press('Enter');
  await page.waitForSelector('.card[aria-label="Damaged.jpg"]');
  await page.focus('.card[aria-label="Damaged.jpg"]');
  await page.keyboard.press('Delete');
  await page.waitForSelector('.snack:has-text("moved to trash")');
  check(!(await apiCall(page, 'GET', `/folders/${garden.id}/children`)).body.items.some((i) => i.name === 'Damaged.jpg'), 'F2 renames and Delete moves to trash');
  await page.keyboard.press('?');
  await page.waitForSelector('.dialog:has-text("Keyboard shortcuts")');
  await page.keyboard.press('Escape');
  await page.keyboard.press('/');
  check(await page.evaluate(() => document.activeElement.name === 'q'), '/ goes to search');

  await apiCall(page, 'PUT', `/items/${garden.id}/star`);
  await page.click('.rail a[href="/starred"]');
  await page.waitForSelector('td:has-text("Camcorder.mpg")');
  check((await page.$$('tbody tr')).length === 2, 'Starred lists starred files and folders');
  await page.click('.rail a[href="/recent"]');
  await page.waitForSelector('tbody tr:first-child:has-text("Camcorder.mpg")');
  check((await page.textContent('tbody tr:nth-child(2)')).includes('Clip.webm'), 'Recent lists the last opened files first');
  await page.waitForFunction(() => !document.querySelector('.snack'));
  await shot(page, '34-recent');

  const once = (await apiCall(page, 'GET', '/admin/audit?action=file.preview&limit=200')).body.filter((a) => a.target === 'Manual.pdf');
  check(once.length === 1, 'a preview is audited once, not once per page');
  await apiCall(page, 'PUT', `/items/${garden.id}/shares/${priyaId}`, { role: 'viewer' });
  const pic = `/items/${files['Garden.jpg'].id}`;
  check((await get(p2, pic + '/thumbnail')).status === 200 && (await get(p2, pic + '/preview/1')).status === 200, 'a viewer sees thumbnails and previews');
  check((await get(p2, pic + '/activity')).status === 403, 'a viewer sees no activity');
  check((await get(p3, pic + '/preview/info')).status === 404 && (await get(p3, pic + '/thumbnail')).status === 404, 'others see no preview');
  await apiCall(p2, 'PUT', `${pic}/star`);
  const pStar = (await apiCall(p2, 'GET', '/starred')).body;
  check(pStar.length === 1 && pStar[0].can_write === false && pStar[0].parent_name === 'House and garden', 'stars work on shared files');
  await apiCall(page, 'PUT', `/items/${files['Notes.md'].id}/shares/${samUser.body.id}`, { role: 'viewer' });
  const samHit = (await apiCall(p3, 'GET', '/search?q=notes.md')).body[0];
  check(samHit.id === files['Notes.md'].id && samHit.parent_name === null, 'a shared file does not name the private folder it is in');
  await page.goto(BASE + '/drive/' + garden.id);
  await page.click('.card[aria-label="Garden.jpg"]');
  await page.waitForSelector('.activity .act:has-text("Priya Shah opened this")');
  check(true, 'the owner sees who opened a file');
  await shot(page, '35-activity');

  // An admin sees no thumbnails of files they were not given, and opening one is audited
  const priv = (await apiCall(p2, 'GET', '/folders/root/children')).body.items.find((i) => i.name === 'Family dinner.jpg');
  const peekThumb = await get(page, `/items/${priv.id}/thumbnail`);
  const peekOpen = await get(page, `/items/${priv.id}/preview/1`);
  const accessLog = (await apiCall(page, 'GET', '/admin/audit?action=admin.access&limit=50')).body;
  check(peekThumb.status === 404 && peekOpen.status === 200 && accessLog.some((a) => a.details.what === 'preview' && a.details.id === priv.id), 'an admin opening a private file is audited');

  // View-only links
  const wrong = await apiCall(page, 'POST', `/items/${garden.id}/links`, { access: 'view', expires_at: inDays(2), max_downloads: 3, reason: 'x' });
  check(wrong.status === 400, 'a view-only link has no download limit');
  const link = async (body) => {
    const l = (await apiCall(page, 'POST', `/items/${garden.id}/links`, { expires_at: inDays(2), reason: 'Show the garden', ...body })).body;
    return (await apiCall(page, 'POST', `/admin/links/${l.id}/approve`, { revision: l.revision })).body.token;
  };
  const vt = await link({ access: 'view' });
  await v.goto(`${BASE}/s/${vt}`);
  await v.click('tr:has-text("Garden.jpg")');
  await v.waitForFunction(() => document.querySelector('.viewer .pages img')?.naturalWidth > 1000);
  check(!(await v.$('a:has-text("Download")')) && !(await v.$('a[aria-label^="Download"]')), 'a view-only link opens files and has no download button');
  await shot(v, '36-view-only-link');
  check((await status(`/api/v1/s/${vt}${pic}/content`)) === 403, 'a view-only link refuses downloads');
  check((await status(`/api/v1/s/${vt}/items/${outsideFile.id}/preview/info`)) === 404, 'a link cannot preview items outside its folder');
  const lt = await link({ access: 'download', max_downloads: 2 });
  check((await status(`/api/v1/s/${lt}${pic}/preview/1`)) === 403, 'a link with a download limit has no previews');
  await v.setViewportSize({ width: 390, height: 800 });
  await v.goto(`${BASE}/s/${vt}`);
  await v.click('tr:has-text("Manual.pdf")');
  await v.waitForFunction(() => document.querySelector('.viewer .pages img')?.naturalWidth > 0);
  await v.click('.viewer [aria-label="Next file"]', { timeout: 5000 });
  await v.waitForSelector('.viewer pre');
  check(true, 'on a phone-sized screen, a preview steps to the next file');
  await page.setViewportSize({ width: 390, height: 800 });
  await page.goto(BASE + '/drive/' + garden.id);
  await page.waitForSelector('.card');
  check(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth && document.querySelector('.topbar').scrollWidth <= document.querySelector('.topbar').clientWidth), 'the page fits a phone-sized screen');
  await page.click('.card[aria-label="Garden.jpg"]');
  await page.waitForSelector('.viewer .pages img');
  await page.goBack();
  await page.waitForSelector('.viewer', { state: 'detached' });
  check(true, 'on a phone-sized screen, one tap opens a file');
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.click('.card[aria-label="Garden.jpg"]');
  await page.waitForSelector('.activity .act:has-text("A link visitor opened this")');
  check(true, 'the owner sees link visits');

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

  const dav = (user, password, method, file, { body, ...headers } = {}) =>
    page.request.fetch(BASE + '/dav' + encodeURI(file), {
      method,
      data: body,
      headers: { Authorization: 'Basic ' + Buffer.from(`${user}:${password}`).toString('base64'), ...headers },
    });
  check((await dav('alex', 'x', 'PROPFIND', '/')).status() === 404, 'WebDAV is off until an admin turns it on');
  await page.check('input[name="webdav_enabled"]');
  await page.click('button:has-text("Save settings")');
  await page.waitForFunction(async () => (await (await fetch('/api/v1/me/app-passwords')).json()).enabled);

  const newPassword = async (p, name, readOnly, shots) => {
    await p.goto(BASE + '/drive');
    await p.click('.avatar');
    await p.getByRole('menuitem', { name: 'App passwords', exact: true }).click();
    await p.fill('#ap-name', name);
    if (readOnly) await p.check('.dialog input[name="read_only"]');
    await p.click('.dialog button:has-text("Create password")');
    const password = await p.textContent('.dialog .secret');
    if (shots) await shot(p, '37-app-password');
    await p.click('.dialog button:has-text("Done")');
    await p.waitForSelector(`.dialog b:has-text("${name}")`);
    await p.click('.dialog button:has-text("Close")');
    return password;
  };
  const laptop = await newPassword(page, 'Work laptop', false, true);
  const tv = await newPassword(page, 'Living room TV', true);
  const phone = await newPassword(p2, 'Phone', false);
  check(laptop.length === 24, 'an app password is shown once');
  check((await dav('alex', ADMIN_PW, 'PROPFIND', '/')).status() === 401 && (await dav('priya', laptop, 'PROPFIND', '/')).status() === 401, 'WebDAV wants the app password of the same user');

  const letter = crypto.randomBytes(3_000_000);
  const sent = await dav('alex', laptop, 'PUT', '/My files/Letter.bin', { body: letter, 'Content-Type': 'application/octet-stream' });
  const received = await dav('alex', laptop, 'GET', '/My files/Letter.bin');
  check(sent.status() === 201 && letter.equals(await received.body()), 'a file sent over WebDAV comes back unchanged');
  check(received.headers()['content-security-policy'].startsWith('sandbox'), 'files opened from /dav cannot run scripts');
  const letterId = (await apiCall(page, 'GET', '/search?q=Letter.bin')).body[0].id;
  check((await dav('alex', tv, 'GET', '/My files/Letter.bin')).ok() && (await dav('alex', tv, 'DELETE', '/My files/Letter.bin')).status() === 405, 'a read-only app password only reads');

  await apiCall(page, 'PUT', `/items/${letterId}/shares/${priyaId}`, { role: 'viewer' });
  const sharedLetter = '/Shared with me/alex/Letter.bin';
  check((await dav('priya', phone, 'GET', sharedLetter)).ok() && (await dav('priya', phone, 'PUT', sharedLetter, { body: 'x' })).status() === 403, 'a viewer reads a shared file but cannot change it');
  await apiCall(page, 'PUT', `/items/${letterId}/shares/${priyaId}`, { role: 'editor' });
  check((await dav('priya', phone, 'PUT', sharedLetter, { body: 'from Priya' })).status() === 204 && (await dav('alex', laptop, 'GET', '/My files/Letter.bin').then((r) => r.text())) === 'from Priya', 'an editor replaces a shared file');
  check((await dav('priya', phone, 'DELETE', sharedLetter)).status() === 403 && (await dav('priya', phone, 'GET', '/My files/Letter.bin')).status() === 404, 'a shared file cannot be deleted, and private paths stay private');
  await dav('alex', laptop, 'PUT', '/My files/Letter.tmp', { body: 'saved again' });
  await dav('alex', laptop, 'MOVE', '/My files/Letter.tmp', { Destination: BASE + '/dav/My%20files/Letter.bin' });
  check((await dav('priya', phone, 'GET', sharedLetter).then((r) => r.text())) === 'saved again', 'saving through a temporary file keeps the shares');
  const lockBody = '<lockinfo xmlns="DAV:"><lockscope><exclusive/></lockscope><locktype><write/></locktype></lockinfo>';
  check((await dav('priya', phone, 'LOCK', sharedLetter, { body: lockBody })).ok() && (await dav('alex', laptop, 'PUT', '/My files/Letter.bin', { body: 'x' })).status() === 423, 'a file locked by one person cannot be changed by another');
  await dav('alex', laptop, 'MKCOL', '/My files/From laptop');
  await dav('alex', laptop, 'DELETE', '/My files/From laptop');
  const trashed = async (name) => (await apiCall(page, 'GET', '/trash')).body.filter((i) => i.name === name).map((i) => i.size);
  check((await trashed('From laptop')).length === 1, 'deleting over WebDAV goes to the trash');

  const put = async (user, password, file, body) => (await dav(user, password, 'PUT', file, { body })).status();
  const text = async (user, password, file) => (await dav(user, password, 'GET', file)).text();
  const copy = async (method, user, password, from, to) =>
    (await dav(user, password, method, from, { Destination: BASE + '/dav' + encodeURI(to) })).status();

  const alexId = (await apiCall(page, 'GET', '/me')).body.id;
  const both = [];
  for (const [p, user, password] of [[page, 'alex', laptop], [p2, 'priya', phone]]) {
    await dav(user, password, 'MKCOL', '/My files/Same name');
    await put(user, password, '/My files/Same name/whose.txt', user);
    const { id } = (await apiCall(p, 'GET', '/search?q=Same name')).body.find((i) => i.name === 'Same name');
    await apiCall(p, 'PUT', `/items/${id}/shares/${user === 'alex' ? priyaId : alexId}`, { role: 'editor' });
    both.push(id);
  }
  check((await text('alex', laptop, '/Shared with me/priya/Same name/whose.txt')) === 'priya' && (await text('priya', phone, '/Shared with me/alex/Same name/whose.txt')) === 'alex', 'shared items are in one folder per person');
  await apiCall(page, 'DELETE', `/items/${both[0]}/shares/${priyaId}`);
  check((await put('priya', phone, '/Shared with me/alex/Same name/whose.txt', 'x')) >= 400 && (await text('alex', laptop, '/My files/Same name/whose.txt')) === 'alex', 'a path stops working when its share ends');

  await put('alex', laptop, '/My files/Report.txt', 'important');
  await put('alex', laptop, '/My files/Report.txt', '');
  await put('alex', laptop, '/My files/Report.txt', 'new');
  const reportId = (await apiCall(page, 'GET', '/search?q=Report.txt')).body[0].id;
  const report = await versions(page, reportId);
  check(report.map((v) => v.size).join() === '3,9' && (await trashed('Report.txt')).length === 0, 'a save in two steps keeps the content before it, and not the empty step');
  await apiCall(page, 'PUT', `/items/${reportId}/shares/${priyaId}`, { role: 'viewer' });
  check((await apiCall(p2, 'GET', `/items/${reportId}/versions`)).status === 403 && (await apiCall(p2, 'POST', `/items/${reportId}/versions/${report[1].id}/restore`)).status === 403, 'viewers see no earlier versions');
  await page.goto(BASE + '/drive');
  await page.click('.card:has-text("Report.txt")');
  await page.click('.ver:has-text("9 B") button[title="Restore"]');
  await page.click('.dialog button:has-text("Restore")');
  await page.waitForSelector('.ver:has-text("Now"):has-text("9 B")');
  await shot(page, '39-versions');
  check((await text('alex', laptop, '/My files/Report.txt')) === 'important' && (await versions(page, reportId)).map((v) => v.size).join() === '9,3', 'restoring a version keeps the one it replaces');
  const limits = (await apiCall(page, 'GET', '/admin/settings')).body;
  await page.goto(BASE + '/admin/settings');
  await page.fill('input[name="version_keep_count"]', '2');
  await page.click('button:has-text("Save settings")');
  await page.click('.dialog button:has-text("Lower the limit")');
  await page.waitForSelector('.snack:has-text("Settings saved")');
  check((await apiCall(page, 'GET', '/admin/settings')).body.version_keep_count === 2, 'lowering a version limit asks first');
  for (const body of ['a', 'ab', 'abcd']) await put('alex', laptop, '/My files/Report.txt', body);
  check((await versions(page, reportId)).map((v) => v.size).join() === '4,2,1', 'only the newest earlier versions are kept');
  await apiCall(page, 'POST', `/items/${reportId}/versions/${(await versions(page, reportId))[2].id}/restore`);
  check((await versions(page, reportId)).map((v) => v.size).join() === '1,4,2', 'the oldest version can be restored when the list is full');
  await put('alex', laptop, '/My files/~Report.tmp', 'draft');
  await put('alex', laptop, '/My files/~Report.tmp', 'final text');
  await copy('MOVE', 'alex', laptop, '/My files/~Report.tmp', '/My files/Report.txt');
  await apiCall(page, 'POST', `/items/${reportId}/versions/${(await versions(page, reportId)).find((v) => v.size === 5).id}/restore`);
  check((await text('alex', laptop, '/My files/Report.txt')) === 'draft', 'a version saved under a temporary name gets the real name');
  await apiCall(page, 'PUT', '/admin/settings', { ...limits, version_keep_days: 0 });
  await put('alex', laptop, '/My files/Report.txt', 'new');
  check((await versions(page, reportId)).length === 1, 'an admin can turn earlier versions off');
  await apiCall(page, 'PUT', '/admin/settings', limits);

  const accented = 'M\u00fcller.txt';
  await put('alex', laptop, '/My files/' + accented.normalize('NFD'), 'from a Mac');
  check((await text('alex', laptop, '/My files/' + accented)) === 'from a Mac' && (await put('alex', laptop, '/My files/' + accented, 'x')) === 204, 'both ways to write an accented letter name the same file');

  await put('alex', laptop, '/My files/\u0130.txt', 'x');
  const refused = [
    await copy('COPY', 'alex', laptop, '/My files/\u0130.txt', '/My files/i.txt'),
    await copy('COPY', 'alex', laptop, '/My files/Same name', '/My files/Same name/inside'),
    await copy('MOVE', 'alex', laptop, '/My files/Same name', '/My files/Same name/inside'),
    await copy('MOVE', 'alex', laptop, '/My files/Same name/whose.txt', '/My files/Same name'),
    await copy('COPY', 'alex', laptop, '/', '/My files/all'),
  ];
  check(refused.every((s) => s === 403) && (await text('alex', laptop, '/My files/\u0130.txt')) === 'x' && (await text('alex', laptop, '/My files/Same name/whose.txt')) === 'alex', 'nothing is copied or moved onto or into itself');
  await dav('priya', phone, 'MKCOL', '/My files/Same name/box');
  await put('priya', phone, '/My files/Same name/box/keep.txt', 'keep');
  await dav('alex', laptop, 'MKCOL', '/My files/box');
  check((await copy('MOVE', 'alex', laptop, '/My files/box', '/Shared with me/priya/Same name/box')) === 403 && (await text('priya', phone, '/My files/Same name/box/keep.txt')) === 'keep', 'a folder does not replace one in another drive');

  await new Promise((resolve) => {
    const half = https.request(BASE + '/dav/My%20files/Half.bin', {
      method: 'PUT',
      rejectUnauthorized: false,
      headers: { Authorization: 'Basic ' + Buffer.from(`alex:${laptop}`).toString('base64'), 'Content-Length': 5_000_000 },
    });
    half.on('error', () => {}).on('close', resolve);
    half.write(Buffer.alloc(2_000_000), () => setTimeout(() => half.destroy(), 300));
  });
  await page.waitForTimeout(1000);
  const uploading = (await apiCall(page, 'GET', '/admin/overview')).body;
  check((await dav('alex', laptop, 'GET', '/My files/Half.bin')).status() === 404 && uploading.uploads_in_progress === 0, 'an upload that breaks off leaves nothing');

  await Promise.all(Array.from('abcdef', (c) => put('alex', laptop, '/My files/Report.txt', c.repeat(2_000_000))));
  const saved = await text('alex', laptop, '/My files/Report.txt');
  check(saved.length === 2_000_000 && new Set(saved).size === 1, 'saves at the same moment do not mix');
  const recent = (await apiCall(page, 'GET', '/recent')).body.filter((i) => i.name === 'whose.txt');
  check(recent.length === 1 && recent[0].owner_id === alexId, 'files a device saves are in Recent, files it only reads are not');

  await page.goto(BASE + '/admin/users');
  await page.click('tr:has-text("priya") button[aria-label^="Actions"]');
  await page.getByRole('menuitem', { name: 'Sessions', exact: true }).click();
  await page.waitForSelector('.dialog b:has-text("Phone")');
  check(true, 'an admin sees the app passwords of a user');
  await page.click('.dialog button:has-text("Done")');
  await page.goto(BASE + '/drive');
  await page.click('.avatar');
  await page.getByRole('menuitem', { name: 'App passwords', exact: true }).click();
  await page.waitForSelector('.dialog b:has-text("Living room TV")');
  await shot(page, '38-app-passwords');
  await page.click('[aria-label="Revoke Living room TV"]');
  await page.waitForSelector('.dialog b:has-text("Living room TV")', { state: 'detached' });
  check((await dav('alex', tv, 'PROPFIND', '/')).status() === 401 && (await dav('alex', laptop, 'PROPFIND', '/')).status() === 207, 'revoking one app password leaves the others');
  const phoneBefore = (await dav('priya', phone, 'PROPFIND', '/')).status();
  const newPw = 'another good password';
  await apiCall(p2, 'POST', '/auth/password', { current: 'priya long passphrase 42', new: newPw });
  check(phoneBefore === 207 && (await dav('priya', phone, 'PROPFIND', '/')).status() === 401, 'changing the account password revokes the app passwords');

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
  .finally(() => {
    fs.rmSync(F, { recursive: true, force: true });
    // An open browser would keep the process alive after a failure.
    process.exit();
  });
