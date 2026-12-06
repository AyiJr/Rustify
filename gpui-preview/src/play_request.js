(() => {
  // One explicit native Play click; only the ordinary page-level play button.
  // No internal player APIs, credentials, ad controls, or retries after a click.
  const target = __TARGET_PATH__;
  if (location.origin !== 'https://open.spotify.com') return 'waiting';
  if (location.pathname.replace(/\/$/, '') !== target) return 'waiting';
  const root = document.querySelector('main, [role="main"]');
  if (!root) return 'waiting';
  const candidates = new Set();
  for (const el of root.querySelectorAll('[data-testid="play-button"]')) {
    const button = el.matches('button') ? el : el.querySelector('button');
    if (!button || button.disabled || button.getAttribute('aria-disabled') === 'true') continue;
    const r = button.getBoundingClientRect();
    const s = getComputedStyle(button);
    if (r.width <= 0 || r.height <= 0 || s.display === 'none' || s.visibility !== 'visible') continue;
    // Restrict to the page action bar or a top-level entity play button,
    // never a track row, recommendation card, or the global player bar.
    if (button.closest('[data-testid="tracklist-row"], [role="row"], [data-testid="card"]')) continue;
    const header = button.closest('[data-testid="action-bar-row"], [data-testid="entity-header"], [data-testid="playlist-page"], [data-testid="album-page"], [data-testid="track-page"]');
    if (!header && !button.closest('header')) continue;
    candidates.add(button);
  }
  if (candidates.size !== 1) return 'waiting';
  const button = [...candidates][0];
  const label = (button.getAttribute('aria-label') || button.getAttribute('title') || '').trim();
  if (/^(pause|jeda)(?:\s|$)/i.test(label)) return 'already-playing';
  if (!/^(play|putar|mainkan)(?:\s|$)/i.test(label)) return 'waiting';
  button.click();
  return 'clicked';
})()
