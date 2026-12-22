/** Inline script run in <head> before paint to set the theme on <html>. */
export const themeScriptSource = `
(function() {
  var stored = null;
  try { stored = window.localStorage.getItem('theme'); } catch (e) {}
  var dark = stored === 'dark' || (stored !== 'light' && window.matchMedia('(prefers-color-scheme: dark)').matches);
  var root = document.documentElement;
  root.dataset.mode = dark ? 'dark' : 'light';
  root.classList.toggle('dark', dark);
  root.classList.toggle('light', !dark);
  root.style.colorScheme = dark ? 'dark' : 'light';
})();
`.trim();
