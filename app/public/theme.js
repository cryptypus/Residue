// Before anything is drawn, so that nothing flashes in other colours.
(function () {
  var theme = localStorage.getItem('theme') === 'light' ? 'light' : 'graphite';
  try { theme = JSON.parse(localStorage.getItem('look') || '{}').theme || theme; } catch (_) { /* The usual one. */ }
  document.documentElement.dataset.theme = theme;
})();
