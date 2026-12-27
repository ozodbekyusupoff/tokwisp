// Behaviour every page shares: copy buttons, tab lists, menu close.
const said = document.getElementById('said');

document.addEventListener('click', async (e) => {
  const button = (e.target as Element).closest<HTMLButtonElement>('[data-copy]');
  if (!button) return;
  const show = (name: string) =>
    button.querySelectorAll<HTMLElement>('[data-idle],[data-done],[data-fail]').forEach((el) => (el.hidden = !(name in el.dataset)));
  let result = 'done';
  try {
    await navigator.clipboard.writeText(button.dataset.copy!);
  } catch {
    result = 'fail';
    const code = button.previousElementSibling;
    if (code) getSelection()?.selectAllChildren(code);
  }
  show(result);
  if (said) said.textContent = result === 'done' ? 'Copied to clipboard' : 'Copy failed. The command is selected.';
  setTimeout(() => { show('idle'); if (said) said.textContent = ''; }, 1800);
});

/** WAI-ARIA tabs: arrows move and select, Home and End jump. Fires "tab" on the list with the selected tab. */
export function tabs(list: HTMLElement) {
  const all = [...list.querySelectorAll<HTMLElement>('[role=tab]')];
  const select = (tab: HTMLElement, focus = false) => {
    for (const t of all) {
      const on = t === tab;
      t.setAttribute('aria-selected', String(on));
      t.tabIndex = on ? 0 : -1;
    }
    for (const id of new Set(all.map((t) => t.getAttribute('aria-controls')!))) {
      const panel = document.getElementById(id);
      if (panel) panel.hidden = id !== tab.getAttribute('aria-controls');
    }
    if (focus) tab.focus();
    if (list.scrollWidth > list.clientWidth) list.scrollTo({ left: tab.offsetLeft - list.offsetLeft - 24, behavior: 'smooth' });
    list.dispatchEvent(new CustomEvent('tab', { detail: tab }));
  };
  list.addEventListener('click', (e) => { const t = (e.target as Element).closest<HTMLElement>('[role=tab]'); if (t) select(t); });
  list.addEventListener('keydown', (e) => {
    const i = all.indexOf(document.activeElement as HTMLElement);
    if (i < 0) return;
    const to = { ArrowRight: i + 1, ArrowDown: i + 1, ArrowLeft: i - 1, ArrowUp: i - 1, Home: 0, End: all.length - 1 }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    select(all[(to + all.length) % all.length]!, true);
  });
}
document.querySelectorAll<HTMLElement>('[role=tablist]').forEach(tabs);

const menu = document.getElementById('menu');
// The release notice above the header can push it down, so the menu opens where the header ends now.
menu?.addEventListener('beforetoggle', () => { menu.style.top = `${menu.parentElement!.getBoundingClientRect().bottom}px`; });
menu?.addEventListener('click', (e) => { if ((e.target as Element).closest('a')) menu.hidePopover(); });
