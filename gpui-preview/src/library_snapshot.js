(() => {
  // Runs only after a user explicitly requests a snapshot of the visible player.
  // No API calls, storage, cookies, private player objects, or hidden pages.
  if (location.origin !== 'https://open.spotify.com') return {ok:false};
  const pattern = /^\/(playlist|album|artist|track|show|episode)\/[a-zA-Z0-9]{22}$/;
  const allowed = p => pattern.test(p) || p === '/collection/tracks';
  function pathFor(el) {
    const raw = el.getAttribute('href') || el.getAttribute('data-uri') || '';
    if (raw.startsWith('spotify:')) {
      const parts = raw.split(':');
      const p = parts.length === 3 ? '/' + parts[1] + '/' + parts[2] : '';
      return allowed(p) ? p : null;
    }
    try {
      const u = new URL(raw, location.origin);
      return u.origin === location.origin && allowed(u.pathname) ? u.pathname : null;
    } catch (_) { return null; }
  }
  function visible(el) {
    const r = el.getBoundingClientRect();
    if (r.width <= 0 || r.height <= 0 || r.right <= 0 || r.bottom <= 0 || r.left >= innerWidth || r.top >= innerHeight) return false;
    for (let p = el; p && p !== document.documentElement; p = p.parentElement) {
      const s = getComputedStyle(p);
      if (s.display === 'none' || s.visibility === 'hidden' || s.opacity === '0') return false;
      if (p !== el && /(auto|scroll|hidden|clip)/.test(s.overflowY)) {
        const b = p.getBoundingClientRect(); if (r.bottom <= b.top || r.top >= b.bottom) return false;
      }
    }
    return true;
  }
  const roots = Array.from(document.querySelectorAll('#Desktop_LeftSidebar_Id, [data-testid="left-sidebar"], [data-testid="your-library"], aside, nav'));
  const lib = new Map(), page = new Map();
  for (const el of document.querySelectorAll('a[href], [data-uri]')) {
    if (lib.size + page.size >= 160) break;
    const path = pathFor(el); if (!path || !visible(el)) continue;
    const title = (el.innerText || el.getAttribute('aria-label') || el.getAttribute('title') || '').trim().split('\n')[0].replace(/\s+/g,' ').slice(0,160);
    if (!title) continue;
    const target = roots.some(root => root.contains(el)) ? lib : page;
    if (!target.has(path)) target.set(path, {path,title});
  }
  return {ok:true, library:Array.from(lib.values()), page:Array.from(page.values())};
})()
