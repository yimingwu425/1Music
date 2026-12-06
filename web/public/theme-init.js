(function () {
  try {
    var saved = localStorage.getItem('1music.appearance');
    if (saved === 'light' || saved === 'dark') {
      document.documentElement.dataset.theme = saved;
    }
  } catch (e) {
    // ignore storage errors
  }
})();
