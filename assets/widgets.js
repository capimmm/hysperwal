(function (list) {
  var H = window.__hw = window.__hw || { els: {}, media: null, timers: [] };
  var root = document.getElementById('hw-widgets');
  function clearTimers() { H.timers.forEach(clearInterval); H.timers = []; }
  if (!list || !list.length) {
    clearTimers();
    if (root) root.remove();
    H.els = {};
    return;
  }
  if (!document.getElementById('hw-style')) {
    var st = document.createElement('style');
    st.id = 'hw-style';
    st.textContent =
      '#hw-widgets{position:fixed;left:0;top:0;right:0;bottom:0;pointer-events:none;z-index:2147483000;overflow:hidden}' +
      '.hw{position:absolute;transform:translate(-50%,-50%);white-space:pre-wrap;line-height:1.08;color:#fff;' +
      'text-shadow:0 2px 18px rgba(0,0,0,.45);transition:left .45s cubic-bezier(.22,1,.36,1),top .45s cubic-bezier(.22,1,.36,1),font-size .3s,opacity .3s,color .3s}' +
      /* cartao: vidro fosco escuro, monocromatico (referencia iPad/Mac) */
      '.hw.g{padding:.55em .85em;border-radius:.7em;' +
      'background:linear-gradient(155deg,rgba(255,255,255,.15),rgba(255,255,255,.03) 55%),rgba(16,16,18,.55);' +
      'backdrop-filter:blur(30px) saturate(1.25);-webkit-backdrop-filter:blur(30px) saturate(1.25);' +
      'border:1px solid rgba(255,255,255,.13);box-shadow:0 22px 60px rgba(0,0,0,.42),inset 0 1px 0 rgba(255,255,255,.2);text-shadow:none}' +
      '.hw .sm{font-size:.3em;opacity:.7;letter-spacing:.14em;text-transform:uppercase;font-weight:650}' +
      /* calendario */
      '.hw-cal{display:grid;grid-template-columns:repeat(7,1.55em);gap:.1em;text-align:center;font-size:.28em;margin-top:.5em}' +
      '.hw-cal b{opacity:.45;font-weight:600;font-size:.82em}.hw-cal i{font-style:normal;border-radius:50%;line-height:1.55em;font-variant-numeric:tabular-nums}' +
      '.hw-cal i.t{background:#fff;color:#111;font-weight:800}' +
      /* aneis */
      '.hw-rings{display:flex;gap:.5em;align-items:flex-start}.hw-ringbox{text-align:center}' +
      '.hw-ring{width:1.9em;height:1.9em;display:block;overflow:visible}.hw-ring .rv{transition:stroke-dashoffset 1s cubic-bezier(.22,1,.36,1)}' +
      '.hw-ringbox .sm{display:block;margin-top:.35em}' +
      /* contagem */
      '.hw-cd{display:flex;align-items:baseline;gap:.2em}.hw-cd b{font-size:1.5em;font-weight:700;letter-spacing:-.03em;font-variant-numeric:tabular-nums}.hw-cd span{font-size:.4em;opacity:.7;font-weight:600}.hw-cdt{font-size:.34em;opacity:.7;margin-top:.15em;font-variant-numeric:tabular-nums}' +
      /* musica */
      '.hw-music{display:flex;gap:.5em;align-items:center;min-width:7.5em;text-align:left}' +
      '.hw-art{width:1.7em;height:1.7em;border-radius:.34em;background:linear-gradient(135deg,#666,#2a2a2c) center/cover;flex:none;box-shadow:0 8px 22px rgba(0,0,0,.45),inset 0 0 0 1px rgba(255,255,255,.1)}' +
      '.hw-mt{font-size:.36em;font-weight:700;max-width:11em;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}' +
      '.hw-ma{font-size:.28em;opacity:.7;max-width:14em;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}' +
      '.hw-bar{height:.1em;border-radius:1em;background:rgba(255,255,255,.2);overflow:hidden;margin:.14em 0 .3em}' +
      '.hw-bar span{display:block;height:100%;background:#fff;border-radius:1em;transition:width 1s cubic-bezier(.22,1,.36,1)}' +
      '.hw-eq{display:flex;gap:.04em;align-items:flex-end;height:.3em;margin-top:.1em}' +
      '.hw-eq u{width:.05em;background:#fff;border-radius:1em;height:30%;animation:hweq 1s ease-in-out infinite;animation-play-state:paused}' +
      '.hw-eq u:nth-child(2){animation-delay:.2s}.hw-eq u:nth-child(3){animation-delay:.4s}.hw-eq u:nth-child(4){animation-delay:.1s}' +
      '.hw-play .hw-eq u{animation-play-state:running}@keyframes hweq{0%,100%{height:25%}50%{height:100%}}' +
      '.hw-img{display:block;border-radius:.5em;object-fit:cover;border:1px solid rgba(255,255,255,.14);box-shadow:0 22px 60px rgba(0,0,0,.45)}' +
      '.hw-hand{transition:transform .35s cubic-bezier(.4,2.2,.5,1);transform-origin:50px 50px}';
    document.head.appendChild(st);
  }
  if (!root) {
    root = document.createElement('div');
    root.id = 'hw-widgets';
    (document.body || document.documentElement).appendChild(root);
  }
  var ids = {};
  list.forEach(function (w, idx) {
    ids[w.id] = 1;
    var e = H.els[w.id];
    var shape = [w.kind, w.glass, w.kind === 'image' && w.src].join('|');
    if (e && e.shape !== shape) { e.el.remove(); e = null; }
    var fresh = !e;
    if (fresh) {
      var el = document.createElement('div');
      el.className = 'hw';
      root.appendChild(el);
      e = H.els[w.id] = { el: el, shape: shape, w: w, parts: {} };
      build(e, w);
    }
    e.w = w;
    var s = e.el.style;
    s.left = w.x + '%'; s.top = w.y + '%'; s.fontSize = w.size + 'px'; s.color = w.color; s.opacity = w.opacity;
    s.fontFamily = '"' + w.font + '","Segoe UI",system-ui,sans-serif';
    s.fontWeight = w.bold ? 700 : (w.kind === 'clock' || w.kind === 'date' ? 300 : 500);
    s.fontStyle = w.italic ? 'italic' : 'normal';
    s.textAlign = w.align;
    e.el.classList.toggle('g', !!w.glass);
    if (w.kind === 'text') e.el.textContent = w.text || '';
    if (w.kind === 'image' && e.parts.img) {
      e.parts.img.style.width = (w.size * 3) + 'px'; e.parts.img.style.height = (w.size * 2) + 'px';
    }
    if (fresh) enter(e, w, idx);
  });
  Object.keys(H.els).forEach(function (id) { if (!ids[id]) { H.els[id].el.remove(); delete H.els[id]; } });

  function enter(e, w, idx) {
    if (w.anim === 'none' || !e.el.animate) return;
    var r = e.el.getBoundingClientRect(), W = innerWidth, Hh = innerHeight;
    var dl = w.x / 100 * W, dr = W - dl, dt = w.y / 100 * Hh, db = Hh - dt;
    var m = Math.min(dl, dr, dt, db), ox = 0, oy = 0;
    if (w.anim === 'slide') {
      if (m === dl) ox = -(dl + r.width / 2 + 60); else if (m === dr) ox = dr + r.width / 2 + 60;
      else if (m === dt) oy = -(dt + r.height / 2 + 60); else oy = db + r.height / 2 + 60;
    }
    var from = { transform: 'translate(-50%,-50%) translate(' + ox + 'px,' + oy + 'px) scale(' + (w.anim === 'pop' ? .6 : .92) + ')', opacity: 0, filter: 'blur(8px)' };
    var to = { transform: 'translate(-50%,-50%) translate(0,0) scale(1)', opacity: w.opacity, filter: 'blur(0)' };
    e.el.animate([from, to], { duration: 1100, delay: 120 + idx * 110, easing: 'cubic-bezier(.22,1,.36,1)', fill: 'backwards' });
  }

  function pad(n) { return n < 10 ? '0' + n : '' + n; }
  var C18 = 2 * Math.PI * 18;
  function ring(txt) {
    return '<svg viewBox="0 0 44 44" class="hw-ring"><circle cx="22" cy="22" r="18" fill="none" stroke="currentColor" stroke-opacity=".18" stroke-width="4"/>' +
      '<circle class="rv" cx="22" cy="22" r="18" fill="none" stroke="currentColor" stroke-width="4" stroke-linecap="round" stroke-dasharray="' + C18 + '" stroke-dashoffset="' + C18 + '" transform="rotate(-90 22 22)"/>' +
      '<text class="rt" x="22" y="25.6" text-anchor="middle" font-size="10.5" font-weight="700" fill="currentColor">' + (txt || '') + '</text></svg>';
  }
  function setRing(svg, pct, txt) {
    var rv = svg.querySelector('.rv'); rv.style.strokeDashoffset = (C18 * (1 - Math.max(0, Math.min(1, pct)))).toFixed(2);
    svg.querySelector('.rt').textContent = txt;
  }
  function build(e, w) {
    var el = e.el, P = e.parts;
    if (w.kind === 'analog') {
      var ticks = '', nums = '', k, a, x, y;
      for (k = 0; k < 60; k++) ticks += '<line x1="50" y1="' + (k % 5 ? 4.6 : 4) + '" x2="50" y2="' + (k % 5 ? 6 : 7.4) + '" stroke="currentColor" stroke-opacity="' + (k % 5 ? .32 : .75) + '" stroke-width="' + (k % 5 ? .6 : 1.1) + '" transform="rotate(' + k * 6 + ' 50 50)"/>';
      for (k = 1; k <= 12; k++) { a = k * Math.PI / 6; x = 50 + 36 * Math.sin(a); y = 50 - 36 * Math.cos(a); nums += '<text x="' + x.toFixed(2) + '" y="' + (y + .5).toFixed(2) + '" text-anchor="middle" dominant-baseline="central" font-size="8.6" font-weight="600" fill="currentColor">' + k + '</text>'; }
      el.innerHTML = '<svg viewBox="0 0 100 100" style="width:3.3em;height:3.3em;display:block;overflow:visible"><circle cx="50" cy="50" r="49" fill="rgba(14,14,16,.74)" stroke="rgba(255,255,255,.16)" stroke-width="1"/>' + ticks + nums +
        '<line class="hw-hand" id="hh" x1="50" y1="50" x2="50" y2="29" stroke="currentColor" stroke-width="4" stroke-linecap="round"/>' +
        '<line class="hw-hand" id="hm" x1="50" y1="50" x2="50" y2="15" stroke="currentColor" stroke-width="2.8" stroke-linecap="round"/>' +
        '<line class="hw-hand" id="hs" x1="50" y1="59" x2="50" y2="11" stroke="#ff9f43" stroke-width="1.3" stroke-linecap="round"/><circle cx="50" cy="50" r="3.3" fill="#ff9f43"/><circle cx="50" cy="50" r="1.3" fill="#111"/></svg>';
      P.hh = el.querySelector('#hh'); P.hm = el.querySelector('#hm'); P.hs = el.querySelector('#hs');
    } else if (w.kind === 'calendar') {
      P.title = document.createElement('div'); P.title.className = 'sm'; P.grid = document.createElement('div'); P.grid.className = 'hw-cal';
      el.appendChild(P.title); el.appendChild(P.grid);
    } else if (w.kind === 'countdown') {
      P.label = document.createElement('div'); P.label.className = 'sm'; P.val = document.createElement('div');
      el.appendChild(P.label); el.appendChild(P.val);
    } else if (w.kind === 'progress') {
      el.innerHTML = '<div class="hw-rings"><div class="hw-ringbox">' + ring('') + '<span class="sm">Dia</span></div><div class="hw-ringbox">' + ring('') + '<span class="sm">Ano</span></div></div>';
      var rs = el.querySelectorAll('.hw-ring'); P.rd = rs[0]; P.ry = rs[1];
    } else if (w.kind === 'battery') {
      el.innerHTML = '<div class="hw-ringbox">' + ring('') + '<span class="sm">Bateria</span></div>';
      P.rb = el.querySelector('.hw-ring'); P.bat = null;
      if (navigator.getBattery) navigator.getBattery().then(function (b) { P.bat = b; tick(); }).catch(function () {});
    } else if (w.kind === 'music') {
      el.innerHTML = '<div class="hw-music"><div class="hw-art"></div><div><div class="hw-mt">Nada tocando</div><div class="hw-ma">—</div><div class="hw-bar" style="width:8em;font-size:.4em"><span></span></div><div class="hw-eq"><u></u><u></u><u></u><u></u></div></div></div>';
      P.art = el.querySelector('.hw-art'); P.mt = el.querySelector('.hw-mt'); P.ma = el.querySelector('.hw-ma'); P.bar = el.querySelector('.hw-bar span'); P.mus = el.querySelector('.hw-music');
    } else if (w.kind === 'image') {
      var im = document.createElement('img'); im.className = 'hw-img'; im.src = w.src || ''; im.onerror = function () { im.style.opacity = .25; };
      el.appendChild(im); P.img = im;
    }
  }

  function tick() {
    var now = new Date();
    Object.keys(H.els).forEach(function (id) {
      var e = H.els[id], w = e.w, P = e.parts, el = e.el;
      if (w.kind === 'clock') {
        var h = now.getHours(), suf = '';
        if (!w.h24) { suf = h >= 12 ? ' PM' : ' AM'; h = h % 12 || 12; }
        el.textContent = (w.h24 ? pad(h) : h) + ':' + pad(now.getMinutes()) + (w.seconds ? ':' + pad(now.getSeconds()) : '') + suf;
      } else if (w.kind === 'date') {
        el.textContent = now.toLocaleDateString('pt-BR', { weekday: 'long', day: 'numeric', month: 'long' });
      } else if (w.kind === 'analog' && P.hh) {
        var sec = now.getSeconds(), mi = now.getMinutes() + sec / 60, hr = (now.getHours() % 12) + mi / 60;
        P.hs.style.transform = 'rotate(' + sec * 6 + 'deg)'; P.hm.style.transform = 'rotate(' + mi * 6 + 'deg)'; P.hh.style.transform = 'rotate(' + hr * 30 + 'deg)';
      } else if (w.kind === 'calendar' && P.grid) {
        var key = now.getFullYear() + '-' + now.getMonth() + '-' + now.getDate();
        if (P.key !== key) {
          P.key = key;
          P.title.textContent = now.toLocaleDateString('pt-BR', { month: 'long' }) + ' ' + now.getFullYear();
          var first = new Date(now.getFullYear(), now.getMonth(), 1), off = (first.getDay() + 6) % 7, n = new Date(now.getFullYear(), now.getMonth() + 1, 0).getDate();
          var html = 'SEG TER QUA QUI SEX SÁB DOM'.split(' ').map(function (d) { return '<b>' + d[0] + '</b>'; }).join(''), d;
          for (d = 0; d < off; d++) html += '<i></i>';
          for (d = 1; d <= n; d++) html += '<i' + (d === now.getDate() ? ' class="t"' : '') + '>' + d + '</i>';
          P.grid.innerHTML = html;
        }
      } else if (w.kind === 'countdown' && P.val) {
        P.label.textContent = w.text || 'Contagem regressiva';
        var diff = new Date(w.target).getTime() - now.getTime();
        if (!w.target || isNaN(diff)) P.val.innerHTML = '<div class="hw-cd"><b>—</b></div>';
        else if (diff <= 0) P.val.innerHTML = '<div class="hw-cd"><b>Chegou!</b></div>';
        else {
          var d2 = Math.floor(diff / 864e5), hh = Math.floor(diff % 864e5 / 36e5), mm = Math.floor(diff % 36e5 / 6e4);
          P.val.innerHTML = '<div class="hw-cd"><b>' + d2 + '</b><span>' + (d2 === 1 ? 'dia' : 'dias') + '</span></div><div class="hw-cdt">' + pad(hh) + 'h ' + pad(mm) + 'm' + (d2 === 0 ? ' ' + pad(Math.floor(diff % 6e4 / 1e3)) + 's' : '') + '</div>';
        }
      } else if (w.kind === 'progress' && P.rd) {
        var day = (now.getHours() * 3600 + now.getMinutes() * 60 + now.getSeconds()) / 86400;
        var y0 = new Date(now.getFullYear(), 0, 1), y1 = new Date(now.getFullYear() + 1, 0, 1), yr = (now - y0) / (y1 - y0);
        setRing(P.rd, day, Math.round(day * 100) + '%'); setRing(P.ry, yr, Math.round(yr * 100) + '%');
      } else if (w.kind === 'battery' && P.rb) {
        if (P.bat) setRing(P.rb, P.bat.level, Math.round(P.bat.level * 100) + '%' + (P.bat.charging ? '⚡' : '')); else setRing(P.rb, w.preview || 0, w.preview ? Math.round(w.preview * 100) + '%' : '—');
      } else if (w.kind === 'music' && P.mt) {
        var m = H.media;
        if (m) {
          P.mt.textContent = m.title || 'Nada tocando'; P.ma.textContent = m.artist || '—';
          P.mus.classList.toggle('hw-play', !!m.playing);
          el.classList.toggle('hw-play', !!m.playing);
          if (m.art) P.art.style.backgroundImage = 'url(' + m.art + ')';
          var pos = m.pos + (m.playing ? (Date.now() - m.at) / 1000 : 0);
          P.bar.style.width = m.dur > 0 ? Math.min(100, pos / m.dur * 100).toFixed(1) + '%' : '0%';
        }
      }
    });
  }
  window.__HW_MEDIA = function (m) {
    var keepArt = H.media && H.media.art;
    H.media = { title: m.title, artist: m.artist, playing: m.playing, pos: m.pos, dur: m.dur, at: Date.now(), art: m.art || (m.title === (H.media && H.media.title) ? keepArt : '') };
    tick();
  };
  clearTimers();
  tick();
  var fast = list.some(function (w) { return w.seconds || w.kind === 'analog' || w.kind === 'countdown' || w.kind === 'music' || w.kind === 'progress' || w.kind === 'battery'; });
  H.timers.push(setInterval(tick, fast ? 1000 : 15000));
})
