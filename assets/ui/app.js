(() => {
  const ipc = (payload) => {
    if (window.ipc && typeof window.ipc.postMessage === 'function') {
      window.ipc.postMessage(JSON.stringify(payload));
    }
  };

  let state = {
    config: null,
    monitors: [],
    stream_port: 0,
    telemetry: {
      status_label: 'Renderizando',
      is_paused: false,
      fps: 60,
      ram_mb: 22,
      backend: 'Motor GPU WebGL / Video',
    },
  };
  let currentFilter = 'all';
  let homeQuery = '';
  let homeSort = 'recent';
  let uiWaveSpeed = 1.0;

  // ===== Controles da Janela (arrastar, minimizar, maximizar, fechar, redimensionar) =====
  const janela = document.getElementById('janela');
  const dragBar = document.getElementById('drag-bar');

  dragBar.addEventListener('mousedown', (e) => {
    if (e.target.closest('.botoes, .notch-tools, button, input, select, textarea, a, .hw-select, .hw-pop')) return;
    if (e.button === 0) ipc({ type: 'drag' });
  });
  dragBar.addEventListener('dblclick', (e) => {
    if (e.target.closest('.botoes, .notch-tools, button, input, select, textarea, a, .hw-select, .hw-pop')) return;
    ipc({ type: 'maximize' });
  });

  document.getElementById('minimizar').onclick = () => ipc({ type: 'minimize' });
  document.getElementById('maximizar').onclick = () => ipc({ type: 'maximize' });
  document.getElementById('fechar').onclick = () => ipc({ type: 'close' });
  document.getElementById('btn-quick-mute').onclick = () => ipc({ type: 'toggle_mute' });
  document.getElementById('btn-mute-big').onclick = () => ipc({ type: 'toggle_mute' });
  document.getElementById('btn-quick-pause').onclick = () => ipc({ type: 'toggle_pause' });
  document.getElementById('btn-toggle-pause-big').onclick = () => ipc({ type: 'toggle_pause' });


  // ===== Fundo Animado WebGL Preto e Branco (base exata do usuário) =====
  const canvas = null;
  const gl = null; // fundo animado removido (pesava em RAM/GPU)
  // O app fecha na bandeja: la ele nao pode gastar GPU (isso causava engasgos no wallpaper).
  let uiActive = true;
  let uiBgOn = true;
  let staticDrawn = false;
  // Preferencias de desempenho do app (so este app, guardadas neste PC).
  const uiPrefs = { bg: false, anim: true, glass: true, pix: false, cell: 4, tint: '#ffffff', gain: 34 };
  try { Object.assign(uiPrefs, JSON.parse(localStorage.getItem('hw_ui_prefs2') || '{}')); } catch (_) {}
  uiPrefs.bg = false; uiPrefs.glass = true; // visual unico (vidro/textura fixos)
  function applyUiPrefs() {
    const r = document.documentElement;
    r.dataset.uiAnim = uiPrefs.anim ? 'on' : 'off';
    r.dataset.uiGlass = uiPrefs.glass ? 'on' : 'off';
    uiBgOn = !!uiPrefs.bg;
    staticDrawn = false;
    startUiLoop();
    try { localStorage.setItem('hw_ui_prefs2', JSON.stringify(uiPrefs)); } catch (_) {}
    const set = (id, v) => { const el = document.getElementById(id); if (el) el.checked = v; };
    set('chk-ui-pix', uiPrefs.pix);
    const g = (id) => document.getElementById(id);
    if (g('inp-ui-tint')) g('inp-ui-tint').value = uiPrefs.tint;
    if (g('rng-ui-gain')) g('rng-ui-gain').value = uiPrefs.gain;
    document.querySelectorAll('#ui-cell-seg .seg-btn').forEach((b) => b.classList.toggle('active', +b.dataset.cell === uiPrefs.cell));
    document.querySelectorAll('#ui-tint-swatches .swatch').forEach((b) => b.classList.toggle('active', b.dataset.c === uiPrefs.tint));
    set('chk-ui-bg', uiPrefs.bg); set('chk-ui-anim', uiPrefs.anim); set('chk-ui-glass', uiPrefs.glass);
  }
  let startUiLoop = () => {};
  window.__HYSPERWAL_UI_ACTIVE = (a) => {
    uiActive = !!a;
    if (typeof releaseMedia === 'function') releaseMedia(!uiActive);
    if (uiActive) startUiLoop();
  };
  if (gl) {
    const vertice = `attribute vec2 p; void main(){ gl_Position = vec4(p,0.,1.); }`;
    const pixel = `
      precision highp float;
      uniform vec2 tela;
      uniform float t;
      uniform float cellsz;
      uniform float dith;
      uniform float gain;
      uniform vec3 tint;

      float hash(vec2 p){ return fract(sin(dot(p, vec2(127.1,311.7))) * 43758.5453); }
      float ruido(vec2 p){
        vec2 i = floor(p), f = fract(p);
        f = f*f*(3.-2.*f);
        return mix(mix(hash(i), hash(i+vec2(1,0)), f.x),
                   mix(hash(i+vec2(0,1)), hash(i+vec2(1,1)), f.x), f.y);
      }

      void main(){
        vec2 cel = floor(gl_FragCoord.xy / cellsz);
        vec2 uv = (cel * cellsz + cellsz * .5) / tela;
        float a = ruido(uv*vec2(1.8,2.2) + vec2(t*.55, t*.22));
        float b = ruido(uv*vec2(2.6,3.0) - vec2(t*.42, -t*.30) + a);
        float y = uv.y + .13 + (a-.5)*.50 + (b-.5)*.36
                + sin(uv.x*4.0 + t*1.30)*.085
                + sin(uv.x*7.0 - t*0.90)*.040;

        float c = mix(.015, .20, smoothstep(.08, .42, y));
        c = mix(c, .50, smoothstep(.38, .68, y));
        c = mix(c, .94, smoothstep(.66, 1.02, y));

        float fq = fract(y*7.0);
        float ln = smoothstep(.0,.025,fq)*(1.-smoothstep(.025,.06,fq));
        c += ln*.085*smoothstep(.05,.45,c+.12);

        vec2 bq = cel;
        float b2a = fract(bq.x*.5 + bq.y*bq.y*.75);
        vec2 bh = floor(bq*.5);
        float b2b = fract(bh.x*.5 + bh.y*bh.y*.75);
        float bay = b2b*.25 + b2a - .5;
        c = mix(c, floor(clamp(c, 0., 1.) * 9. + .5 + bay * .8) / 9., dith);
        c = c * gain + .015;
        gl_FragColor = vec4(vec3(c) * tint, 1.);
      }`;

    const compilar = (tipo, codigo) => {
      const s = gl.createShader(tipo);
      gl.shaderSource(s, codigo);
      gl.compileShader(s);
      return s;
    };
    const prog = gl.createProgram();
    gl.attachShader(prog, compilar(gl.VERTEX_SHADER, vertice));
    gl.attachShader(prog, compilar(gl.FRAGMENT_SHADER, pixel));
    gl.linkProgram(prog);
    gl.useProgram(prog);

    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const p = gl.getAttribLocation(prog, 'p');
    gl.enableVertexAttribArray(p);
    gl.vertexAttribPointer(p, 2, gl.FLOAT, false, 0, 0);

    const uTela = gl.getUniformLocation(prog, 'tela');
    const uT = gl.getUniformLocation(prog, 't');
    const uCell = gl.getUniformLocation(prog, 'cellsz');
    const uDith = gl.getUniformLocation(prog, 'dith');
    const uGain = gl.getUniformLocation(prog, 'gain');
    const uTint = gl.getUniformLocation(prog, 'tint');
    const tintRgb = () => {
      const h = (uiPrefs.tint || '#ffffff').replace('#', '');
      const v = [0, 2, 4].map((i) => parseInt(h.substr(i, 2), 16) / 255);
      const m = Math.max(...v, 0.01);
      return v.map((x) => x / m);
    };

    let simT = 0;
    let lastNow = performance.now();
    let lastDraw = 0;
    let rafUi = null;

    const desenhar = (now) => {
      if (!uiActive || document.hidden) {
        rafUi = null;
        return;
      }
      rafUi = requestAnimationFrame(desenhar);
      if (now - lastDraw < 41) return; // ~24 fps basta para o fundo (fica atras de vidro)
      lastDraw = now;
      if (!uiBgOn) { // fundo parado: desenha um quadro e para de gastar GPU
        if (staticDrawn) { cancelAnimationFrame(rafUi); rafUi = null; return; }
        staticDrawn = true;
      }
      const dt = Math.min(0.08, (now - lastNow) / 1000);
      lastNow = now;
      simT += dt * uiWaveSpeed;

      const d = 0.6; // fundo borrado: meia resolucao economiza GPU
      const w = Math.max(1, Math.round(canvas.clientWidth * d));
      const h = Math.max(1, Math.round(canvas.clientHeight * d));
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
        gl.viewport(0, 0, w, h);
      }
      gl.uniform2f(uTela, w, h);
      gl.uniform1f(uT, simT);
      gl.uniform1f(uCell, uiPrefs.pix ? uiPrefs.cell : 1);
      gl.uniform1f(uDith, uiPrefs.pix ? 1 : 0);
      gl.uniform1f(uGain, (uiPrefs.gain || 50) / 100);
      const tr = tintRgb(); gl.uniform3f(uTint, tr[0], tr[1], tr[2]);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    };
    startUiLoop = () => {
      if (!rafUi) {
        lastNow = performance.now();
        rafUi = requestAnimationFrame(desenhar);
      }
    };
    startUiLoop();
  }

  // ===== Navegação Liquid Glass com Lente Deslizante =====
  const dock = document.getElementById('liquid-dock');
  const lens = document.getElementById('dock-lens');
  const dockBtns = Array.from(dock.querySelectorAll('.dock-item'));
  const panels = Array.from(document.querySelectorAll('.tab-panel'));

  // ===== Escala automatica: tudo do menu/topo acompanha o tamanho da janela =====
  function applyScale() {
    const u = Math.max(0.86, Math.min(1.22, Math.min(innerWidth / 1180, innerHeight / 720)));
    const k = Math.round(u * 8) / 8;
    const rs = uiPrefs.rail === 'sm' ? 0.88 : uiPrefs.rail === 'lg' ? 1.16 : 1;
    const ev = (v, m) => 2 * Math.round(v * k * (m || 1) / 2); // sempre par e inteiro
    const r = document.documentElement.style;
    r.setProperty('--k', k.toFixed(3));
    r.setProperty('--top-h', `${ev(52)}px`); r.setProperty('--altura-topo', `${ev(52)}px`);
    r.setProperty('--rail-w', `${ev(68, rs)}px`); r.setProperty('--item', `${ev(44, rs)}px`);
    r.setProperty('--icon', `${ev(22, rs)}px`); r.setProperty('--fav', `${ev(40, rs)}px`); r.setProperty('--gap', `${Math.round(6 * k * rs)}px`);
  }
  applyScale();
  addEventListener('resize', applyScale);

  const snap = (v) => { const d = window.devicePixelRatio || 1; return Math.round(v * d) / d; };
  let prevActive = null;
  function updateLens(btn, animate) {
    if (!btn) return;
    const prev = prevActive; prevActive = btn;
    const off = document.documentElement.matches('[data-ui-anim="off"]');
    if (!animate || !prev || prev === btn || off || !dock.animate) return;
    const dr = dock.getBoundingClientRect(), a = prev.getBoundingClientRect(), b = btn.getBoundingClientRect();
    dock.querySelectorAll('.dock-ghost').forEach((g) => g.remove());
    const g = document.createElement('div');
    g.className = 'dock-ghost';
    g.style.cssText = `left:${a.left - dr.left}px;top:${a.top - dr.top}px;width:${a.width}px;height:${a.height}px`;
    dock.insertBefore(g, dock.firstChild);
    dock.classList.add('sliding');
    const ta = a.top - dr.top, tb = b.top - dr.top, hi = Math.min(ta, tb), span = Math.abs(tb - ta) + a.height;
    const done = () => { g.remove(); dock.classList.remove('sliding'); };
    g.animate([
      { top: `${ta}px`, height: `${a.height}px` },
      { top: `${hi}px`, height: `${span}px`, offset: 0.4 },
      { top: `${tb}px`, height: `${b.height}px` },
    ], { duration: 480, easing: 'cubic-bezier(.3,1.12,.35,1)', fill: 'forwards' }).onfinish = done;
    setTimeout(done, 700);
  }
  window.lensRefresh = () => updateLens(document.querySelector('.dock-item.active'), false);
  if (window.ResizeObserver) new ResizeObserver(() => updateLens(document.querySelector('.dock-item.active'), false)).observe(dock);
  if (document.fonts && document.fonts.ready) document.fonts.ready.then(() => updateLens(document.querySelector('.dock-item.active'), false));

  // ===== Nome do item: a "borda" expande ate o nome e viaja ate o proximo botao =====
  const hov = document.createElement('div');
  hov.className = 'dock-hover';
  hov.innerHTML = '<span></span>';
  dock.insertBefore(hov, lens.nextSibling);
  let hovOn = false, hovBtn = null;
  function moveHover(btn) {
    const label = btn.dataset.label || (btn.querySelector('span') && btn.querySelector('span').textContent) || '';
    if (!label) return;
    const dr = dock.getBoundingClientRect(), br = btn.getBoundingClientRect();
    const txt = hov.firstElementChild;
    const changed = txt.textContent !== label;
    if (changed) txt.textContent = label;
    const tw = txt.offsetWidth;
    hov.classList.toggle('act', btn.classList.contains('active'));
    if (!hovOn) { hov.style.transition = 'none'; }
    hov.style.height = `${snap(br.height)}px`;
    hov.style.borderRadius = `${Math.round(br.height * 0.34)}px`;
    hov.style.transform = `translate(${snap(br.left - dr.left)}px, ${snap(br.top - dr.top)}px)`;
    hov.style.width = `${Math.round(br.width + tw + 28)}px`;
    txt.style.left = `${Math.round(br.width + 14)}px`;
    if (!hovOn) { void hov.offsetWidth; hov.style.transition = ''; hovOn = true; hov.classList.add('on'); }
    if (changed && hovBtn && txt.animate) txt.animate([{ opacity: 0, filter: 'blur(5px)' }, { opacity: 1, filter: 'blur(0)' }], { duration: 220, easing: 'ease-out' });
    hovBtn = btn;
  }
  dock.addEventListener('mouseover', (e) => { const b = e.target.closest('.dock-item, .fav-t, .rail-add'); if (b && b !== hovBtn) moveHover(b); });
  dock.addEventListener('mouseleave', () => { hovOn = false; hovBtn = null; hov.classList.remove('on'); hov.style.width = ''; });

  const TAB_TITLES = { gallery: 'Galeria', library: 'Biblioteca', visual: 'Ajustes', widgets: 'Widgets', performance: 'Desempenho', system: 'Sistema' };
  let tabSwap = 0;
  function setTab(target) {
    document.documentElement.dataset.tab = target;
    const nt = document.getElementById('notch'); if (nt) nt.classList.remove('sorting');
    const box = document.getElementById('notch-title');
    if (!box) return;
    const spans = box.querySelectorAll('span');
    spans.forEach((x, i) => { if (i < spans.length - 1) x.remove(); });
    let sp = box.firstElementChild;
    if (!sp) { sp = document.createElement('span'); box.appendChild(sp); }
    const txt = TAB_TITLES[target] || '';
    const id = ++tabSwap;
    if (sp.textContent === txt) return;
    sp.getAnimations().forEach((a) => a.cancel());
    if (!sp.animate || document.documentElement.matches('[data-ui-anim="off"]')) { sp.textContent = txt; return; }
    const out = sp.animate([{ opacity: 1, transform: 'none', filter: 'blur(0)' }, { opacity: 0, transform: 'translateY(-10px)', filter: 'blur(8px)' }], { duration: 130, easing: 'ease-in', fill: 'forwards' });
    out.onfinish = () => {
      if (id !== tabSwap) return;
      out.cancel();
      sp.textContent = txt;
      sp.animate([{ opacity: 0, transform: 'translateY(12px)', filter: 'blur(8px)' }, { opacity: 1, transform: 'none', filter: 'blur(0)' }], { duration: 320, easing: 'cubic-bezier(.16,1,.3,1)' });
    };
  }
  document.documentElement.dataset.tab = 'gallery';

  dockBtns.forEach((b) => { const t = b.getAttribute('title'); if (t) { b.dataset.label = b.dataset.label || t; b.removeAttribute('title'); } });
  dockBtns.forEach((btn) => {
    btn.addEventListener('click', () => {
      dockBtns.forEach((b) => b.classList.remove('active'));
      btn.classList.add('active');
      updateLens(btn, true);
      setTab(btn.dataset.target);

      const target = btn.dataset.target;
      panels.forEach((p) => {
        p.classList.toggle('active', p.dataset.tab === target);
      });
      if (target === 'library') ensureLibraryLoaded();
      if (target === 'widgets') setTimeout(renderWidgetPreview, 60);
    });
  });

  window.addEventListener('resize', () => {
    updateLens(dock.querySelector('.dock-item.active'));
  });
  setTimeout(() => updateLens(dock.querySelector('.dock-item.active')), 40);

  // logos (um unico arquivo embutido, copiado para as outras imagens)
  (() => {
    const src = document.querySelector('.hero-art .glyph');
    if (src) { document.querySelectorAll('img[data-glyph]').forEach((i) => { i.src = src.src; }); document.documentElement.style.setProperty('--glyph', `url("${src.src}")`); }
  })();
  function animateCounts(root) {
    root.querySelectorAll('.count').forEach((el) => {
      const to = +el.dataset.to || 0;
      if (animateCounts.last === to || document.documentElement.dataset.uiAnim === 'off') { el.textContent = to; return; }
      animateCounts.last = to;
      const t0 = performance.now();
      const step = (t) => {
        const k = Math.min(1, (t - t0) / 900);
        el.textContent = Math.round(to * (1 - Math.pow(1 - k, 3)));
        if (k < 1) requestAnimationFrame(step);
      };
      requestAnimationFrame(step);
    });
  }

  // ===== Filtros da Galeria =====
  document.getElementById('media-filters').addEventListener('click', (e) => {
    const btn = e.target.closest('.filter-pill');
    if (!btn) return;
    document.querySelectorAll('#media-filters .filter-pill').forEach((b) => b.classList.remove('active'));
    btn.classList.add('active');
    moveIndicator();
    currentFilter = btn.dataset.filter;
    renderGallery();
  });

  function moveIndicator() {
    const ind = document.getElementById('pill-ind');
    const act = document.querySelector('#media-filters .filter-pill.active');
    if (!ind || !act) return;
    ind.style.width = `${act.offsetWidth}px`;
    ind.style.transform = `translateX(${act.offsetLeft}px)`;
  }
  window.addEventListener('resize', moveIndicator);
  setTimeout(moveIndicator, 60);
  (function initSort() {
    const sel = document.getElementById('home-sort'), btn = document.getElementById('sort-btn'), list = document.getElementById('notch-sort');
    const notch = document.getElementById('notch'), lab = document.getElementById('sort-label');
    if (!sel || !btn || !list || !notch) return;
    [...sel.options].forEach((o, i) => {
      const b = document.createElement('button');
      b.type = 'button'; b.className = `sort-opt${o.value === sel.value ? ' on' : ''}`; b.dataset.v = o.value; b.textContent = o.textContent; b.style.setProperty('--i', i);
      list.appendChild(b);
    });
    const close = () => { notch.classList.remove('sorting'); btn.setAttribute('aria-expanded', 'false'); };
    btn.addEventListener('click', (e) => { e.stopPropagation(); const on = !notch.classList.contains('sorting'); notch.classList.toggle('sorting', on); btn.setAttribute('aria-expanded', String(on)); });
    list.addEventListener('click', (e) => {
      const b = e.target.closest('.sort-opt'); if (!b) return;
      sel.value = b.dataset.v; sel.dispatchEvent(new Event('change', { bubbles: true }));
      lab.textContent = b.textContent; list.querySelectorAll('.sort-opt').forEach((x) => x.classList.toggle('on', x === b)); close();
    });
    document.addEventListener('mousedown', (e) => { if (!e.target.closest('.notch')) close(); });
    addEventListener('keydown', (e) => { if (e.key === 'Escape') close(); });
  })();
  document.getElementById('home-sort').addEventListener('change', (e) => { homeSort = e.target.value; renderGallery(); });

  // Hero: o glifo acompanha o mouse (parallax leve)
  (() => {
    const art = document.getElementById('hero-art');
    if (!art) return;
    const hero = art.closest('.hero-paper');
    hero.addEventListener('pointermove', (e) => {
      const r = hero.getBoundingClientRect();
      const x = (e.clientX - r.left) / r.width - 0.5, y = (e.clientY - r.top) / r.height - 0.5;
      art.style.setProperty('--px', `${x * 18}px`);
      art.style.setProperty('--py', `${y * 12}px`);
      art.style.setProperty('--rx', `${y * -8}deg`);
      art.style.setProperty('--ry', `${x * 10}deg`);
    });
    hero.addEventListener('pointerleave', () => { ['--px', '--py', '--rx', '--ry'].forEach((k) => art.style.setProperty(k, '0')); });
  })();

  document.getElementById('btn-import').onclick = () => ipc({ type: 'pick_files' });

  // ===== Drag & Drop Visual =====
  const dropOverlay = document.getElementById('drop-overlay');
  window.__HYSPERWAL_DRAG_HOVER = (show) => {
    dropOverlay.classList.toggle('hidden', !show);
  };

  // ===== Controles Visuais =====
  document.getElementById('fit-selector').addEventListener('click', (e) => {
    const btn = e.target.closest('.seg-btn');
    if (!btn || !state.config) return;
    state.config.visual.fit_mode = btn.dataset.fit;
    sendVisualUpdate();
  });

  document.getElementById('monitor-selector').addEventListener('click', (e) => {
    const btn = e.target.closest('.seg-btn');
    if (!btn || !state.config) return;
    const val = btn.dataset.mon;
    state.config.visual.monitor_index = val === 'all' ? null : parseInt(val, 10);
    sendVisualUpdate();
  });

  const bindRange = (id, onInput, onCommit) => {
    const el = document.getElementById(id);
    el.addEventListener('input', () => onInput(parseFloat(el.value)));
    el.addEventListener('change', () => onCommit(parseFloat(el.value)));
  };

  bindRange('rng-brightness', (v) => {
    document.getElementById('val-brightness').textContent = `${Math.round(v)}%`;
    if (state.config) state.config.visual.brightness = v;
  }, () => sendVisualUpdate());

  bindRange('rng-contrast', (v) => {
    document.getElementById('val-contrast').textContent = `${Math.round(v)}%`;
    if (state.config) state.config.visual.contrast = v;
  }, () => sendVisualUpdate());

  bindRange('rng-saturate', (v) => {
    document.getElementById('val-saturate').textContent = `${Math.round(v)}%`;
    if (state.config) state.config.visual.saturate = v;
  }, () => sendVisualUpdate());

  bindRange('rng-blur', (v) => {
    document.getElementById('val-blur').textContent = `${Math.round(v)} px`;
    if (state.config) state.config.visual.blur_px = v;
  }, () => sendVisualUpdate());

  bindRange('rng-speed', (v) => {
    const spd = v / 100;
    document.getElementById('val-speed').textContent = `${spd.toFixed(2)}x`;
    if (state.config) state.config.visual.playback_speed = spd;
  }, () => sendVisualUpdate());

  bindRange('rng-volume', (v) => {
    document.getElementById('val-volume').textContent = `${Math.round(v)}%`;
    if (state.config) state.config.visual.volume = Math.round(v);
  }, () => sendVisualUpdate());

  document.getElementById('btn-reset-visual').onclick = () => {
    if (!state.config) return;
    state.config.visual = {
      fit_mode: 'cover',
      brightness: 100,
      contrast: 100,
      saturate: 100,
      blur_px: 0,
      playback_speed: 1.0,
      volume: 40,
      muted: false,
      monitor_index: 0,
    };
    syncInputsFromConfig();
    sendVisualUpdate();
  };

  // ===== Controles de Desempenho =====
  document.getElementById('occlusion-modes').addEventListener('click', (e) => {
    const btn = e.target.closest('.choice-pill');
    if (!btn || !state.config) return;
    state.config.performance.pause_on_window = btn.dataset.mode;
    syncInputsFromConfig();
    sendPerformanceUpdate();
  });

  bindRange('rng-threshold', (v) => {
    document.getElementById('val-threshold').textContent = `${Math.round(v)}%`;
    if (state.config) state.config.performance.cover_threshold_percent = Math.round(v);
  }, () => sendPerformanceUpdate());

  document.getElementById('fps-selector').addEventListener('click', (e) => {
    const btn = e.target.closest('.seg-btn');
    if (!btn || !state.config) return;
    state.config.performance.max_fps = parseInt(btn.dataset.fps, 10);
    syncInputsFromConfig();
    sendPerformanceUpdate();
  });

  const bindCheck = (id, fn) => {
    document.getElementById(id).addEventListener('change', (e) => fn(e.target.checked));
  };
  bindCheck('chk-keep-ui', (c) => { if (state.config) { state.config.performance.keep_playing_when_ui_focused = c; sendPerformanceUpdate(); }});
  bindCheck('chk-battery', (c) => { if (state.config) { state.config.performance.pause_on_battery = c; sendPerformanceUpdate(); }});
  bindCheck('chk-battery-saver', (c) => { if (state.config) { state.config.performance.pause_on_battery_saver = c; sendPerformanceUpdate(); }});
  bindCheck('chk-lock', (c) => { if (state.config) { state.config.performance.pause_on_lock = c; sendPerformanceUpdate(); }});
  bindCheck('chk-auto', (c) => { if (state.config) { state.config.performance.auto_performance = c; sendPerformanceUpdate(); }});
  bindCheck('chk-low-mem', (c) => { if (state.config) { state.config.performance.low_memory_mode = c; sendPerformanceUpdate(); }});

  // ===== Controles de Sistema =====
  bindCheck('chk-autostart', (c) => { if (state.config) { state.config.system.start_with_windows = c; sendSystemUpdate(); }});
  bindCheck('chk-tray-close', (c) => { if (state.config) { state.config.system.minimize_to_tray_on_close = c; sendSystemUpdate(); }});
  bindCheck('chk-round', (c) => { if (state.config) { state.config.system.round_window = c; sendSystemUpdate(); window.__HYSPERWAL_TOAST('Reinicie o Hysperwal para aplicar'); }});
  bindCheck('chk-start-min', (c) => { if (state.config) { state.config.system.start_minimized = c; sendSystemUpdate(); }});

  bindCheck('chk-share', (c) => { if (state.config) { state.config.system.share_community_live = c; sendSystemUpdate(); }});
  document.getElementById('inp-nick').addEventListener('change', (e) => {
    if (!state.config) return;
    state.config.system.community_nickname = (e.target.value.trim() || 'Usuario').slice(0, 24);
    sendSystemUpdate();
  });


  document.getElementById('btn-restore-desktop').onclick = () => ipc({ type: 'restore_desktop' });
  document.getElementById('btn-quit-app').onclick = () => ipc({ type: 'quit_app' });

  function sendVisualUpdate() {
    if (!state.config) return;
    ipc({ type: 'update_visual', visual: state.config.visual });
    syncInputsFromConfig();
  }
  function sendPerformanceUpdate() {
    if (!state.config) return;
    ipc({ type: 'update_performance', performance: state.config.performance });
  }
  function sendSystemUpdate() {
    if (!state.config) return;
    ipc({ type: 'update_system', system: state.config.system });
  }

  const ORIGIN_LABEL_STATIC = { steam: 'Steam', community: 'Comunidade', hysperwal: 'HySper Wal' };
  const originLabel = (o) => {
    if (ORIGIN_LABEL_STATIC[o]) return ORIGIN_LABEL_STATIC[o];
    if (o && o.startsWith('src_') && state.config) {
      const sc = state.config.system.sources.find((x) => `src_${x.id}` === o);
      return sc ? sc.name : 'Fonte API';
    }
    return '';
  };

  function kindLabel(kind) {
    switch (kind) {
      case 'shader': return 'Shader';
      case 'video': return 'Vídeo';
      case 'animated_image': return 'GIF / Animado';
      case 'image': return 'Imagem';
      case 'html': return 'Web / HTML';
      default: return kind;
    }
  }

  function formatBytes(b) {
    if (!b) return 'Integrado';
    if (b < 1024 * 1024) return `${(b / 1024).toFixed(0)} KB`;
    return `${(b / (1024 * 1024)).toFixed(1)} MB`;
  }

  function mediaUrlForItem(item) {
    return `http://127.0.0.1:${state.stream_port}/media/${encodeURIComponent(item.id)}`;
  }


const ICO = {"heart": "M24 15.9L24.1 15L24.4 14.1L25.1 12.6L25.8 11.5L26.3 10.9L27.3 9.8L28.6 8.9L29.3 8.5L30.9 7.8L32.6 7.5L33.5 7.5L34.3 7.5L35.2 7.6L36.1 7.8L37 8.1L37.8 8.4L38.6 8.9L39.4 9.4L40.1 9.9L40.8 10.6L41.4 11.3L41.9 12L42.4 12.8L42.8 13.6L43.1 14.4L43.3 15.3L43.5 16.2L43.5 17.1L43.5 18L43.3 18.9L43.1 19.9L42.8 20.8L41.9 22.6L40.8 24.3L39.4 26L37.8 27.6L35.2 30L30.1 34.4L28.6 35.8L27.3 37.1L26.3 38.4L25.1 40L24.4 41.4L24.1 42L24 42.7L23.9 42L23.6 41.4L22.9 40L21.7 38.4L20.7 37.1L19.4 35.8L17.9 34.4L12.8 30L10.2 27.6L8.6 26L7.2 24.3L6.1 22.6L5.2 20.8L4.9 19.9L4.7 18.9L4.5 18L4.5 17.1L4.5 16.2L4.7 15.3L4.9 14.4L5.2 13.6L5.6 12.8L6.1 12L6.6 11.3L7.2 10.6L7.9 9.9L8.6 9.4L9.4 8.9L10.2 8.4L11 8.1L11.9 7.8L12.8 7.6L13.7 7.5L14.5 7.5L15.4 7.5L17.1 7.8L18.7 8.5L19.4 8.9L20.7 9.8L21.7 10.9L22.2 11.5L22.9 12.6L23.6 14.1L23.9 15Z", "spark": "M18 18L7 22.4L6.6 22.7L6.3 23.1L6.1 23.6L6.1 24.4L6.3 24.9L6.5 25.2L7 25.6L18 30L22.4 41L22.8 41.5L23.5 41.9L24.2 41.9L24.7 41.8L25.2 41.5L25.6 41L30 30L41 25.6L41.5 25.2L41.9 24.5L41.9 23.8L41.8 23.3L41.5 22.8L41 22.4L30 18L25.6 7L25.2 6.5L24.5 6.1L23.8 6.1L23.3 6.2L22.7 6.6L22.4 7Z", "monitor": "M7.6 7.1L7.2 7.2L6.4 7.5L5.6 8L5.3 8.3L4.8 9L4.3 9.8L4.1 10.6L4 11.1L4 28.9L4.1 29.4L4.3 30.2L4.8 31L5.3 31.7L6 32.2L6.8 32.7L7.2 32.8L8.1 33L8.5 33L39.5 33L39.9 33L40.8 32.8L41.6 32.5L42.4 32L43 31.4L43.2 31L43.7 30.2L43.8 29.8L44 28.9L44 28.5L44 11.1L43.8 10.2L43.7 9.8L43.2 9L42.7 8.3L42 7.8L41.6 7.5L40.8 7.2L40.4 7.1L39.5 7L8.5 7ZM15.1 37L14.7 37.2L14.3 37.5L14.1 38L14 38.4L14 41.9L14.2 42.3L14.3 42.5L14.6 42.8L15 42.9L15.4 43L32.7 43L33.1 42.9L33.5 42.7L33.8 42.4L33.9 42L34 41.6L34 38.1L33.8 37.7L33.7 37.5L33.4 37.2L33 37.1L32.6 37Z", "share": "M18.5 28.2L18.6 28.9L19 29.5L19.5 29.8L20.1 30L27.7 30L28.4 29.9L28.8 29.6L29.3 29L29.5 28.6L29.5 28.2L29.5 16L32.7 16L33.2 15.9L33.7 15.7L34 15.3L34.3 14.9L34.4 14.6L34.5 14.2L34.4 13.7L34.2 13.4L33.9 12.9L25.3 4.3L24.8 4L24.4 3.8L23.8 3.8L23.5 3.8L23.2 4L22.7 4.3L14.1 12.9L13.8 13.4L13.6 13.8L13.6 14.6L13.8 15L14.1 15.5L14.7 15.9L15.3 16L18.5 16ZM7.1 36L6.6 36.2L6 36.6L5.4 37.2L5.2 37.6L5 38.3L5 41.4L5 41.9L5.2 42.4L5.6 43L6 43.4L6.4 43.7L7.1 44L7.6 44L40.7 44L41.4 43.8L41.8 43.6L42.2 43.2L42.7 42.6L43 41.9L43 41.4L43 38.6L42.9 37.8L42.7 37.4L42.2 36.8L41.6 36.3L40.9 36L40.4 36L7.6 36Z", "folder": "M7.5 11L6.5 11.2L5.9 11.4L5.3 11.8L4.8 12.3L4.4 12.9L4.2 13.5L4 14.2L4 36.8L4.2 37.5L4.4 38.1L4.8 38.7L5.3 39.2L6.2 39.7L6.8 39.9L7.5 40L40.5 40L41.2 39.9L42.1 39.6L42.7 39.2L43.2 38.7L43.7 37.8L43.9 37.2L44 36.5L44 20.5L43.9 19.8L43.6 18.9L43.2 18.3L42.7 17.8L41.8 17.3L41.2 17.1L40.5 17L24 17L19.8 12L19.3 11.6L18.7 11.3L18 11.1L17.4 11Z", "trash": "M18.3 5L17.7 5.3L17.4 5.6L17.1 6L17 6.6L17 8.4L17.1 8.9L17.2 9.2L17.5 9.5L17.7 9.7L18.1 9.9L18.6 10L29.6 10L30 9.9L30.4 9.6L30.7 9.3L30.9 8.9L31 8.4L31 6.6L30.9 6.1L30.8 5.8L30.5 5.5L30.3 5.3L29.9 5.1L29.4 5ZM7.6 11.2L7.2 11.4L6.8 11.8L6.4 12.2L6.2 12.6L6 13.3L6 14.7L6.1 15.2L6.3 15.6L6.8 16.2L7.2 16.6L7.6 16.8L8.3 17L39.7 17L40.4 16.8L40.8 16.6L41.2 16.2L41.6 15.8L41.8 15.4L42 14.7L42 13.1L41.8 12.6L41.6 12.2L41.2 11.8L40.6 11.3L40.2 11.1L39.7 11L8.6 11L8.1 11ZM12 21.4L11.2 21.9L10.7 22.7L10.4 23.6L10.3 24.5L11.8 40.4L12 41L12.3 41.6L12.9 42.3L13.4 42.6L14 42.9L14.9 43L33.1 43L33.7 42.9L34.3 42.8L35.1 42.3L35.6 41.8L36 41L36.3 40.1L37.7 24.5L37.6 23.6L37.4 23L37 22.2L36.5 21.7L35.7 21.2L35.1 21.1L34.5 21L13.5 21L12.9 21.1ZM17.7 26.6L17.8 26.2L18.2 25.8L18.7 25.6L19.1 25.6L19.5 25.7L20 26L20.3 26.5L20.4 26.9L20.4 38.1L20.2 38.7L20 39L19.7 39.2L19.1 39.4L18.6 39.3L18.1 39.1L17.8 38.7L17.6 38.1L17.6 27ZM22.6 26.7L22.8 26.2L23.2 25.8L23.7 25.6L24.1 25.6L24.5 25.7L25 26L25.3 26.5L25.4 26.9L25.4 38.1L25.2 38.7L25 39L24.7 39.2L24.1 39.4L23.6 39.3L23.1 39.1L22.8 38.7L22.6 38.1ZM27.6 26.7L27.8 26.2L28.2 25.8L28.7 25.6L29.1 25.6L29.5 25.7L30 26L30.3 26.5L30.4 26.9L30.4 38.1L30.2 38.7L30 39L29.7 39.2L29.1 39.4L28.6 39.3L28.1 39.1L27.8 38.7L27.6 38.1Z", "plus": "M8 21L8 27L18.7 27L19.2 27.1L19.7 27.3L20.1 27.6L20.6 28.1L20.9 28.8L21 29.5L21 40L27 40L27 29.3L27.1 28.8L27.3 28.3L27.6 27.9L28.1 27.4L28.8 27.1L29.5 27L40 27L40 21L29.3 21L28.8 20.9L28.3 20.7L27.9 20.4L27.4 19.9L27.1 19.2L27 18.5L27 8L21 8L21 18.7L20.9 19.2L20.7 19.7L20.4 20.1L19.9 20.6L19.2 20.9L18.5 21Z"};
  const ico = (n, c = '') => `<svg class="ic ${c}" viewBox="0 0 48 48" aria-hidden="true"><path fill-rule="evenodd" d="${ICO[n]}"/></svg>`;

  // ===== Midia sob demanda: so carrega/decodifica o que esta perto da tela (libera RAM e deixa o scroll leve) =====
  const thumbQueue = [];
  let thumbBusy = 0;
  function pumpThumbs() {
    while (thumbBusy < 2 && thumbQueue.length) {
      const job = thumbQueue.shift(); thumbBusy++;
      job().then(() => { thumbBusy--; pumpThumbs(); });
    }
  }
  // Decodifica a imagem, reduz para o tamanho do card e descarta o original:
  // 4K em cada card custava dezenas de MB; agora fica uma miniatura de poucas centenas de KB.
  function thumbJob(cv) {
    return async () => {
      if (cv.dataset.want !== '1' || cv.dataset.state === 'ok') return;
      try {
        const im = new Image(); im.decoding = 'async'; im.src = cv.dataset.src;
        await im.decode();
        const maxW = +cv.dataset.max || 520;
        const sc = Math.min(1, maxW / im.naturalWidth);
        const w = Math.max(1, Math.round(im.naturalWidth * sc)), h = Math.max(1, Math.round(im.naturalHeight * sc));
        const bmp = window.createImageBitmap ? await createImageBitmap(im, { resizeWidth: w, resizeHeight: h, resizeQuality: 'medium' }) : im;
        if (cv.dataset.want === '1') { cv.width = w; cv.height = h; cv.getContext('2d').drawImage(bmp, 0, 0, w, h); cv.dataset.state = 'ok'; }
        if (bmp.close) bmp.close();
        im.src = '';
      } catch (_) { cv.dataset.state = 'err'; }
    };
  }
  function wantThumb(cv) { cv.dataset.want = '1'; if (cv.dataset.state !== 'ok') { thumbQueue.push(thumbJob(cv)); pumpThumbs(); } }
  function dropThumb(cv) { cv.dataset.want = '0'; if (cv.dataset.state === 'ok') { cv.width = 0; cv.height = 0; cv.dataset.state = ''; } }
  const mediaIO = ('IntersectionObserver' in window) ? new IntersectionObserver((es) => {
    for (const e of es) {
      const m = e.target;
      if (m.tagName === 'CANVAS') { if (e.isIntersecting) wantThumb(m); else dropThumb(m); continue; }
      if (e.isIntersecting) { if (m.dataset.src && !m.getAttribute('src')) m.src = m.dataset.src; }
      else if (m.getAttribute('src')) { m.pause(); m.removeAttribute('src'); m.load(); }
    }
  }, { root: document.querySelector('.viewport'), rootMargin: '600px 0px' }) : null;
  function lazyMedia(el, url) {
    el.dataset.src = url;
    if (mediaIO) mediaIO.observe(el);
    else if (el.tagName === 'CANVAS') wantThumb(el);
    else el.src = url;
  }
  function releaseMedia(hide) {
    document.querySelectorAll('.wp-thumb canvas, .fav-t canvas').forEach((cv) => { if (hide) dropThumb(cv); });
    document.querySelectorAll('.wp-thumb video').forEach((v) => { if (hide && v.getAttribute('src')) { v.pause(); v.removeAttribute('src'); v.load(); } });
    if (!hide) {
      if (mediaIO) document.querySelectorAll('.wp-thumb canvas, .wp-thumb video').forEach((el) => { mediaIO.unobserve(el); mediaIO.observe(el); });
      document.querySelectorAll('.fav-t canvas').forEach((cv) => wantThumb(cv));
    }
  }

  // ===== Favoritos no menu lateral =====
  const favNodes = new Map();
  let pendingFly = null;
  let firstFavRender = true;
  function markFly(item) {
    if (item.favorite) return;
    const e = cardCache.get(item.id);
    const th = e && e.card.querySelector('.wp-thumb');
    if (!th) return;
    pendingFly = { id: item.id, rect: th.getBoundingClientRect(), media: th.querySelector('canvas, video, .wp-shader-thumb') };
    setTimeout(() => { pendingFly = null; }, 2500);
  }
  function buildFavNode(item) {
    const b = document.createElement('button');
    b.className = 'fav-t'; b.type = 'button'; b.dataset.label = item.title; b.dataset.id = item.id; b.setAttribute('aria-label', item.title);
    let m;
    if (item.kind === 'image' || item.kind === 'animated_image') {
      m = document.createElement('canvas'); m.dataset.src = mediaUrlForItem(item); m.dataset.max = '120'; wantThumb(m);
    } else if (item.kind === 'video') {
      m = document.createElement('video'); m.src = `${mediaUrlForItem(item)}#t=0.1`; m.muted = true; m.preload = 'metadata'; m.playsInline = true;
    } else {
      m = document.createElement('div'); m.className = `wp-shader-thumb ${item.kind === 'shader' ? item.source : 'aurora_dark'}`;
    }
    b.appendChild(m);
    b.onclick = () => {
      if (b.classList.contains('active')) return;
      window.__HYSPERWAL_TOAST(`Aplicando “${item.title}”...`);
      ipc({ type: 'select_wallpaper', id: item.id });
    };
    return b;
  }
  function flyTo(n, fly) {
    const from = fly.rect, to = n.getBoundingClientRect();
    if (!from.width || !to.width) return;
    n.style.visibility = 'hidden';
    const g = document.createElement('div');
    g.className = 'fav-fly';
    g.style.cssText = `left:${from.left}px;top:${from.top}px;width:${from.width}px;height:${from.height}px`;
    const srcEl = fly.media || n.firstElementChild;
    let cl;
    if (srcEl.tagName === 'CANVAS') { cl = document.createElement('canvas'); cl.width = srcEl.width || 1; cl.height = srcEl.height || 1; try { cl.getContext('2d').drawImage(srcEl, 0, 0); } catch (_) {} } else cl = srcEl.cloneNode(true);
    g.appendChild(cl);
    document.body.appendChild(g);
    const dx = to.left + to.width / 2 - (from.left + from.width / 2);
    const dy = to.top + to.height / 2 - (from.top + from.height / 2);
    const s = to.width / from.width;
    const arc = -Math.min(140, Math.abs(dx) * 0.3 + 50);
    const done = () => { g.remove(); n.style.visibility = ''; n.classList.remove('pop'); void n.offsetWidth; n.classList.add('pop'); };
    if (!g.animate) { done(); return; }
    g.animate([
      { transform: 'translate(0,0) scale(1)', borderRadius: '22px', offset: 0 },
      { transform: `translate(${dx * 0.5}px,${dy * 0.5 + arc}px) scale(${(1 + s) / 2 * 0.85})`, borderRadius: '18px', offset: 0.55 },
      { transform: `translate(${dx}px,${dy}px) scale(${s})`, borderRadius: `${16 / s}px`, offset: 1 },
    ], { duration: 640, easing: 'cubic-bezier(.5,0,.2,1)', fill: 'forwards' }).onfinish = done;
  }
  function renderFavRail() {
    const box = document.getElementById('rail-favs');
    if (!box || !state.config) return;
    const activeId = state.config.active_wallpaper_id;
    const favs = state.config.items.filter((i) => i.favorite);
    const ids = new Set(favs.map((i) => i.id));
    for (const [id, n] of favNodes) {
      if (ids.has(id)) continue;
      favNodes.delete(id);
      n.classList.add('leaving');
      const an = n.animate ? n.animate([{ opacity: 1, transform: 'scale(1)', filter: 'blur(0)' }, { opacity: 0, transform: 'scale(.5)', filter: 'blur(8px)' }], { duration: 240, easing: 'ease-in' }) : null;
      if (an) an.onfinish = () => n.remove(); else n.remove();
    }
    const nodes = [];
    const flights = [];
    favs.forEach((item, idx) => {
      let n = favNodes.get(item.id);
      if (!n) {
        n = buildFavNode(item);
        favNodes.set(item.id, n);
        if (pendingFly && pendingFly.id === item.id) flights.push([n, pendingFly]);
        else { n.classList.add('enter'); n.style.animationDelay = `${firstFavRender ? idx * 70 : 0}ms`; }
        n._new = true;
      }
      const now = item.id === activeId;
      if (n.classList.contains('active') !== now) {
        n.classList.toggle('active', now);
        if (now && !n._new) { n.classList.remove('pop'); void n.offsetWidth; n.classList.add('pop'); }
      }
      n._new = false;
      nodes.push(n);
    });
    let ref = box.firstElementChild;
    nodes.forEach((n) => {
      while (ref && ref.classList.contains('leaving')) ref = ref.nextElementSibling;
      if (ref === n) ref = ref.nextElementSibling; else box.insertBefore(n, ref);
    });
    if (favs.length) firstFavRender = false;
    if (flights.length) { pendingFly = null; requestAnimationFrame(() => flights.forEach(([n, f]) => flyTo(n, f))); }
  }
  document.getElementById('rail-add')?.addEventListener('click', () => document.getElementById('btn-import')?.click());

  function renderGallery() {
    const grid = document.getElementById('wallpaper-grid');
    if (!state.config) return;
    const activeId = state.config.active_wallpaper_id;
    let items = state.config.items.filter((it) => currentFilter === 'all' || it.kind === currentFilter);
    const hs = document.getElementById('home-bento');
    if (hs) {
      const act = state.config.items.find((i) => i.id === activeId);
      const kinds = { shader: 'Shader', video: 'Vídeo', image: 'Imagem', animated_image: 'GIF', html: 'Página' };
      const favs = state.config.items.filter((i) => i.favorite).length;
      const mine = state.config.items.filter((i) => !i.builtin).length;
      const sig = JSON.stringify([state.config.items.length, favs, mine, act && act.id]);
      if (hs.dataset.sig !== sig) {
        hs.dataset.sig = sig;
        hs.innerHTML = `<div class="tile accent"><span class="tl">Na galeria</span><b class="count" data-to="${state.config.items.length}">${state.config.items.length}</b><small>${mine} seus · ${state.config.items.length - mine} integrados</small></div>
          <div class="tile wide"><span class="tl"><i class="live"></i>Em uso agora</span><strong>${act ? escapeHtml(act.title.length > 34 ? act.title.slice(0, 33) + '…' : act.title) : 'Nenhum'}</strong><small>${act ? (kinds[act.kind] || act.kind) : 'Escolha um wallpaper abaixo'}</small></div>
          <div class="tile"><span class="tl">Favoritos</span><b class="count" data-to="${favs}">${favs}</b><small>${favs ? 'marcados com ★' : 'toque em ☆ num card'}</small></div>`;
        animateCounts(hs);
      }
    }
    if (currentFilter === 'fav') items = state.config.items.filter((it) => it.favorite);
    if (currentFilter === 'hist') items = state.config.items.filter((it) => !it.builtin && it.origin && it.origin !== 'local').sort((a, b) => b.added_at - a.added_at);
    if (homeQuery) items = items.filter((it) => it.title.toLowerCase().includes(homeQuery));
    if (homeSort === 'name') items = [...items].sort((a, b) => a.title.localeCompare(b.title, 'pt-BR'));
    else if (homeSort === 'size') items = [...items].sort((a, b) => (b.file_size_bytes || 0) - (a.file_size_bytes || 0));
    else if (homeSort === 'fav') items = [...items].sort((a, b) => (b.favorite ? 1 : 0) - (a.favorite ? 1 : 0));

    // Renderizacao com chave: cartoes que nao mudaram sao reaproveitados (sem recarregar miniaturas,
    // sem piscar). Antes todo o grid era recriado a cada troca de wallpaper.
    const seen = new Set();
    const nodes = [];
    for (const item of items) {
      const sig = JSON.stringify([item.title, item.kind, item.source, item.file_size_bytes, item.origin, item.shared, item.favorite, item.builtin]);
      let entry = cardCache.get(item.id);
      if (!entry || entry.sig !== sig) {
        entry = { sig, card: buildCard(item) };
        cardCache.set(item.id, entry);
      }
      const isActive = item.id === activeId;
      entry.card.classList.remove('applying');
      if (entry.active !== isActive || entry.shared !== !!item.shared) {
        entry.active = isActive; entry.shared = !!item.shared;
        entry.card.classList.toggle('active', isActive);
        const bd = entry.card.querySelector('.wp-badges');
        bd.innerHTML = `<span class="wp-type-pill">${bd.dataset.kind}</span>${
          isActive ? '<span class="wp-active-pill">Ativo</span>'
            : (item.shared ? '<span class="wp-share-pill">Compartilhado</span>' : '')}`;
      }
      seen.add(item.id);
      nodes.push(entry.card);
    }
    for (const id of Array.from(cardCache.keys())) if (!seen.has(id)) cardCache.delete(id);
    const same = grid.children.length === nodes.length && nodes.every((n, i) => grid.children[i] === n);
    if (!same) grid.replaceChildren(...nodes);
    document.getElementById('gallery-empty')?.classList.toggle('hidden', nodes.length > 0);
  }

  const cardCache = new Map();
  function buildCard(item) {
    const card = document.createElement('div');
    card.className = 'wp-card';
    card.dataset.id = item.id;
    card.onclick = () => {
      if (card.classList.contains('active')) return;
      card.classList.add('applying');
      window.__HYSPERWAL_TOAST(`Aplicando “${item.title}”...`);
      ipc({ type: 'select_wallpaper', id: item.id });
    };
    const thumb = document.createElement('div');
    thumb.className = 'wp-thumb';
    if (item.kind === 'shader') {
      const sh = document.createElement('div');
      sh.className = `wp-shader-thumb ${item.source}`;
      thumb.appendChild(sh);
    } else if (item.kind === 'image' || item.kind === 'animated_image') {
      const cv = document.createElement('canvas');
      cv.dataset.max = '560';
      lazyMedia(cv, mediaUrlForItem(item));
      thumb.appendChild(cv);
      if (item.kind === 'animated_image') {
        let live = null;
        card.addEventListener('mouseenter', () => { live = document.createElement('img'); live.className = 'wp-live'; live.src = mediaUrlForItem(item); thumb.appendChild(live); });
        card.addEventListener('mouseleave', () => { if (live) { live.remove(); live = null; } });
      }
    } else if (item.kind === 'video') {
      const vid = document.createElement('video');
      vid.muted = true; vid.loop = true; vid.playsInline = true; vid.preload = 'metadata';
      lazyMedia(vid, `${mediaUrlForItem(item)}#t=0.1`);
      card.addEventListener('mouseenter', () => vid.play().catch(() => {}));
      card.addEventListener('mouseleave', () => { vid.pause(); });
      thumb.appendChild(vid);
    } else {
      const sh = document.createElement('div');
      sh.className = 'wp-shader-thumb aurora_dark';
      thumb.appendChild(sh);
    }
    const badges = document.createElement('div');
    badges.className = 'wp-badges';
    badges.dataset.kind = kindLabel(item.kind);
    thumb.appendChild(badges);
    const info = document.createElement('div');
    info.className = 'wp-info';
    info.innerHTML = `<div class="wp-title" title="${escapeHtml(item.title)}">${escapeHtml(item.title)}</div><div class="wp-sub">${formatBytes(item.file_size_bytes)}${originLabel(item.origin) ? ' • ' + escapeHtml(originLabel(item.origin)) : ''}</div>`;
    const tool = (cls, name, tip, fn) => {
      const b = document.createElement('button');
      b.type = 'button'; b.className = cls; b.title = tip; b.setAttribute('aria-label', tip);
      b.innerHTML = ico(name);
      b.onclick = (ev) => { ev.stopPropagation(); fn(b); };
      return b;
    };
    if (!item.builtin) {
      thumb.appendChild(tool(`wp-fav${item.favorite ? ' on' : ''}`, 'heart', item.favorite ? 'Remover dos favoritos' : 'Favoritar', (b) => {
        markFly(item); b.classList.remove('pop'); void b.offsetWidth; b.classList.add('pop');
        ipc({ type: 'toggle_favorite', id: item.id });
      }));
      const tools = document.createElement('div');
      tools.className = 'wp-tools';
      if (item.kind === 'image') {
        tools.appendChild(tool('wp-tool', 'spark', 'Melhorar qualidade (cria uma cópia HD)', () => {
          window.__HYSPERWAL_TOAST('Melhorando a imagem... pode levar alguns segundos');
          ipc({ type: 'enhance_image', id: item.id, strength: 50 });
        }));
        tools.appendChild(tool('wp-tool', 'monitor', 'Usar como papel de parede do Windows (estático)', () => ipc({ type: 'set_windows_wallpaper', id: item.id })));
      }
      if (item.kind !== 'html') {
        tools.appendChild(tool(`wp-tool${item.shared ? ' on' : ''}`, 'share', item.shared ? 'Deixar de compartilhar' : 'Compartilhar com a comunidade (quando online)', () => ipc({ type: 'set_shared', id: item.id, shared: !item.shared })));
      }
      tools.appendChild(tool('wp-tool', 'folder', 'Abrir pasta do arquivo', () => ipc({ type: 'reveal_file', id: item.id })));
      tools.appendChild(tool('wp-tool danger', 'trash', 'Remover da biblioteca', () => ipc({ type: 'remove_wallpaper', id: item.id })));
      info.appendChild(tools);
    }
    thumb.appendChild(info);
    card.appendChild(thumb);
    return card;
  }

  function renderPreviewBox() {
    if (!state.config) return;
    const item = state.config.items.find((i) => i.id === state.config.active_wallpaper_id);
    const box = document.getElementById('live-preview-box');
    const titleEl = document.getElementById('active-title');
    const kindEl = document.getElementById('active-kind-label');

    Array.from(box.querySelectorAll('img, video, .wp-shader-thumb')).forEach((n) => n.remove());
    if (!item) {
      titleEl.textContent = 'Nenhum selecionado';
      kindEl.textContent = '—';
      return;
    }
    titleEl.textContent = item.title;
    kindEl.textContent = kindLabel(item.kind);

    if (item.kind === 'shader') {
      const sh = document.createElement('div');
      sh.className = `wp-shader-thumb ${item.source}`;
      box.prepend(sh);
    } else if (item.kind === 'image' || item.kind === 'animated_image') {
      const img = document.createElement('img');
      img.src = mediaUrlForItem(item);
      box.prepend(img);
    } else if (item.kind === 'video') {
      const vid = document.createElement('video');
      vid.src = mediaUrlForItem(item);
      vid.muted = true;
      vid.loop = true;
      vid.autoplay = true;
      box.prepend(vid);
    }
  }

  function syncInputsFromConfig() {
    const cfg = state.config;
    if (!cfg) return;

    // Monitores
    const monSel = document.getElementById('monitor-selector');
    monSel.innerHTML = '';
    for (const m of state.monitors) {
      const b = document.createElement('button');
      b.className = `seg-btn${cfg.visual.monitor_index === m.index ? ' active' : ''}`;
      b.dataset.mon = String(m.index);
      b.textContent = `Monitor ${m.index + 1}`;
      monSel.appendChild(b);
    }
    if (state.monitors.length > 1) {
      const allBtn = document.createElement('button');
      allBtn.className = `seg-btn${cfg.visual.monitor_index === null ? ' active' : ''}`;
      allBtn.dataset.mon = 'all';
      allBtn.textContent = 'Estender Todos';
      monSel.appendChild(allBtn);
    }

    document.querySelectorAll('#fit-selector .seg-btn').forEach((b) => {
      b.classList.toggle('active', b.dataset.fit === cfg.visual.fit_mode);
    });

    document.getElementById('rng-brightness').value = cfg.visual.brightness;
    document.getElementById('val-brightness').textContent = `${Math.round(cfg.visual.brightness)}%`;
    document.getElementById('rng-contrast').value = cfg.visual.contrast;
    document.getElementById('val-contrast').textContent = `${Math.round(cfg.visual.contrast)}%`;
    document.getElementById('rng-saturate').value = cfg.visual.saturate;
    document.getElementById('val-saturate').textContent = `${Math.round(cfg.visual.saturate)}%`;
    document.getElementById('rng-blur').value = cfg.visual.blur_px;
    document.getElementById('val-blur').textContent = `${Math.round(cfg.visual.blur_px)} px`;
    document.getElementById('rng-speed').value = Math.round(cfg.visual.playback_speed * 100);
    document.getElementById('val-speed').textContent = `${cfg.visual.playback_speed.toFixed(2)}x`;
    document.getElementById('rng-volume').value = cfg.visual.volume;
    document.getElementById('val-volume').textContent = `${cfg.visual.volume}%`;

    // Performance
    document.querySelectorAll('#occlusion-modes .choice-pill').forEach((b) => {
      b.classList.toggle('active', b.dataset.mode === cfg.performance.pause_on_window);
    });
    document.getElementById('cover-threshold-wrap').style.display =
      cfg.performance.pause_on_window === 'window_covering' ? 'flex' : 'none';
    document.getElementById('rng-threshold').value = cfg.performance.cover_threshold_percent;
    document.getElementById('val-threshold').textContent = `${cfg.performance.cover_threshold_percent}%`;

    document.querySelectorAll('#fps-selector .seg-btn').forEach((b) => {
      b.classList.toggle('active', parseInt(b.dataset.fps, 10) === cfg.performance.max_fps);
    });

    document.getElementById('chk-keep-ui').checked = cfg.performance.keep_playing_when_ui_focused;
    document.getElementById('chk-battery').checked = cfg.performance.pause_on_battery;
    document.getElementById('chk-battery-saver').checked = cfg.performance.pause_on_battery_saver;
    document.getElementById('chk-lock').checked = cfg.performance.pause_on_lock;
    document.getElementById('chk-low-mem').checked = cfg.performance.low_memory_mode;

    uiWaveSpeed = cfg.performance.ui_wave_speed ?? 1.0;

    renderAuto();
    const nick = document.getElementById('inp-nick');
    if (document.activeElement !== nick) nick.value = cfg.system.community_nickname || '';
    renderSources();
    renderWidgets();
    document.getElementById('lib-path').textContent = state.library_path || '—';
    document.getElementById('chk-share').checked = cfg.system.share_community_live;
    renderCommunityCard();

    // Sistema
    document.getElementById('chk-autostart').checked = cfg.system.start_with_windows;
    document.getElementById('chk-round').checked = cfg.system.round_window !== false;
    document.documentElement.style.setProperty('--raio-janela', '0px');
    document.getElementById('chk-tray-close').checked = cfg.system.minimize_to_tray_on_close;
    document.getElementById('chk-start-min').checked = cfg.system.start_minimized;
  }

  function updateTelemetryUI(t) {
    state.telemetry = t;
    const dot = document.getElementById('header-dot');
    const pill = document.getElementById('header-status-pill');
    const iconPause = document.getElementById('icon-pause');
    const iconPlay = document.getElementById('icon-play');
    const pauseBig = document.getElementById('pause-big-label');

    dot.classList.toggle('paused', !!t.is_paused);
    pill.textContent = t.status_label;
    iconPause.classList.toggle('hidden', !!t.is_paused);
    iconPlay.classList.toggle('hidden', !t.is_paused);
    pauseBig.textContent = t.is_paused ? 'Retomar Wallpaper' : 'Pausar Wallpaper';
    const muted = !!t.muted;
    document.getElementById('icon-sound-on').classList.toggle('hidden', muted);
    document.getElementById('icon-sound-off').classList.toggle('hidden', !muted);
    document.getElementById('btn-quick-mute').classList.toggle('muted', muted);
    document.getElementById('mute-big-label').textContent = muted ? 'Ativar som' : 'Silenciar';

    document.getElementById('active-backend-badge').textContent = t.backend;
    document.getElementById('stat-fps').textContent = String(t.fps);
    document.getElementById('stat-engine').textContent = t.status_label;
    document.getElementById('stat-ram').textContent = String(Math.round(t.ram_mb));
    document.getElementById('stat-backend').textContent = t.backend;

    document.getElementById('stat-pause-title').textContent = t.is_paused
      ? t.status_label
      : 'Renderizando com Desempenho Máximo';
    document.getElementById('stat-pause-desc').textContent = t.is_paused
      ? 'Uso de GPU e CPU do wallpaper reduzido a 0%.'
      : 'Monitorando janelas na frente, bateria e bloqueio automaticamente.';

    const fpsRatio = Math.min(1, t.fps / 60);
    document.getElementById('ring-fps').style.strokeDashoffset = String(201 * (1 - fpsRatio));
    const ramRatio = Math.min(1, t.ram_mb / 250);
    document.getElementById('ring-ram').style.strokeDashoffset = String(201 * (1 - ramRatio));
  }

  function escapeHtml(s) {
    return s.replace(/[&<>"']/g, (m) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[m]));
  }

  // ===== Aviso rapido =====
  let toastTimer = null;
  window.__HYSPERWAL_TOAST = (msg) => {
    const n = document.getElementById('notch');
    const m = n && n.querySelector('.nt-msg');
    if (!m) return;
    const busy = /(\.\.\.|…)\s*$/.test(msg);
    m.textContent = msg.replace(/(\.\.\.|…)\s*$/, '');
    n.classList.toggle('busy', busy);
    n.style.setProperty('--tw', `${Math.min(640, Math.max(300, 120 + msg.length * 8.6))}px`);
    n.classList.add('toasting');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => n.classList.remove('toasting'), busy ? 3800 : 2800);
  };

  // ===== Desempenho automatico =====
  function renderAuto() {
    const cfg = state.config;
    const hw = state.hardware;
    if (!cfg || !hw) return;
    const auto = !!cfg.performance.auto_performance;
    document.getElementById('chk-auto').checked = auto;
    document.getElementById('perf-manual').classList.toggle('locked', auto);
    document.getElementById('auto-title').textContent = auto
      ? 'Automático ligado: o app escolhe tudo para este PC'
      : 'Automático desligado: ajuste manualmente abaixo';
    document.getElementById('auto-desc').textContent = hw.tier_label;
    const chips = document.getElementById('auto-chips');
    chips.innerHTML = '';
    const p = cfg.performance;
    const list = auto ? [
      p.max_fps === 0 ? 'FPS máximo' : `Até ${p.max_fps} FPS`,
      `Pausa com janela cobrindo ${p.cover_threshold_percent}%`,
      p.low_memory_mode ? 'Memória econômica' : 'Memória normal',
      hw.on_battery ? 'Na bateria: FPS reduzido' : (hw.has_battery ? 'Na tomada' : 'Desktop'),
      `GPU: ${hw.gpu_integrated ? 'integrada' : 'dedicada'} ${hw.gpu_vram_gb > 0 ? '(' + hw.gpu_vram_gb + ' GB)' : ''}`,
    ] : ['Ligue o automático para otimizar sozinho'];
    for (const t of list) {
      const c = document.createElement('span');
      c.className = 'chip';
      c.textContent = t;
      chips.appendChild(c);
    }
  }

  // ===== Biblioteca (online, Steam e comunidade) =====
  const lib = { src: 'hysperwal', peers: [], peerSig: '', query: '', page: 1, requestId: 0, steam: [], loaded: false, seen: new Set(), busy: false, end: false };
  const libGrid = document.getElementById('lib-grid');
  const libNotice = document.getElementById('lib-notice');
  const libMore = document.getElementById('lib-more');
  const searchForm = document.getElementById('lib-search-form');
  const queryInput = document.getElementById('lib-query');
  const communityCard = document.getElementById('community-card');
  const steamAll = document.getElementById('steam-import-all');
  const categoryFilter = document.getElementById('f-cat');
  const hysperwalCategories = ['Anime', 'Natureza', 'Jogos', 'Abstrato', 'Minimalista', 'Espaço', 'Cidade', 'Carros', 'Outros'];
  const dlButtons = {};

  const safeName = (s) => String(s).replace(/[^A-Za-z0-9_-]/g, '_').slice(0, 60);
  const safeCommunity = (s) => String(s).replace(/[^A-Za-z0-9]/g, '_').slice(0, 48);
  const inLibrary = (id) => !!(state.config && state.config.items.some((i) => i.id === id));

  function showNotice(text, isErr, retry) {
    libNotice.textContent = text;
    libNotice.classList.toggle('err', !!isErr);
    libNotice.classList.remove('hidden');
    if (retry) {
      const b = document.createElement('button');
      b.className = 'glass-btn subtle';
      b.textContent = 'Tentar de novo';
      b.onclick = () => { libGrid.innerHTML = ''; loadLib(1); };
      libNotice.appendChild(b);
    }
  }
  function showSkeleton() {
    libGrid.innerHTML = '';
    for (let i = 0; i < 8; i++) {
      const d = document.createElement('div');
      d.className = 'wp-card skeleton';
      d.innerHTML = '<div class="wp-thumb"></div><div class="wp-footer"><div class="sk-line"></div></div>';
      libGrid.appendChild(d);
    }
  }
  function clearSkeleton() { libGrid.querySelectorAll('.skeleton').forEach((n) => n.remove()); }
  function hideNotice() { libNotice.classList.add('hidden'); }

  function makeLibCard(o) {
    const card = document.createElement('div');
    card.className = 'wp-card lib-card';
    const thumb = document.createElement('div');
    thumb.className = 'wp-thumb';
    const ph = () => {
      const d = document.createElement('div');
      d.className = 'ph';
      d.textContent = o.video ? '🎞' : '🖼';
      thumb.appendChild(d);
    };
    if (o.thumb) {
      const img = document.createElement('img');
      img.referrerPolicy = 'no-referrer';
      img.loading = 'lazy';
      img.decoding = 'async';
      img.src = o.thumb;
      img.onerror = () => { img.remove(); ph(); };
      thumb.appendChild(img);
    } else {
      ph();
    }
    const badge = document.createElement('div');
    badge.className = 'wp-badges';
    badge.innerHTML = `<span class="wp-type-pill">${o.video ? 'Vídeo' : 'Imagem'}</span>`;
    thumb.appendChild(badge);

    const footer = document.createElement('div');
    footer.className = 'wp-footer';
    const meta = document.createElement('div');
    meta.className = 'wp-meta';
    meta.innerHTML = `<div class="wp-title" title="${escapeHtml(o.title)}">${escapeHtml(o.title)}</div><div class="wp-sub">${escapeHtml(o.info || '')}</div>`;
    const btn = document.createElement('button');
    btn.className = 'dl-btn';
    btn.innerHTML = '<i class="bar"></i><span></span>';
    const label = btn.querySelector('span');
    label.textContent = o.btn;
    btn.disabled = !!o.disabled;
    btn.onclick = (ev) => {
      ev.stopPropagation();
      if (btn.disabled) return;
      btn.disabled = true;
      label.textContent = o.busy || 'Baixando...';
      o.onClick();
    };
    if (o.key) dlButtons[o.key] = btn;
    footer.appendChild(meta);
    footer.appendChild(btn);
    card.appendChild(thumb);
    card.appendChild(footer);
    return card;
  }

  function addOnlineCards(provider, entries) {
    for (const e of entries) {
      const libId = `${provider}_${safeName(e.id)}`;
      const have = inLibrary(libId);
      libGrid.appendChild(makeLibCard({
        thumb: e.thumb, title: e.title, info: e.info, video: e.kind === 'video',
        btn: have ? 'Na biblioteca ✓' : 'Baixar', disabled: have, key: e.id,
        onClick: () => ipc(provider === 'hysperwal'
          ? { type: 'supabase_download', id: e.id }
          : { type: 'online_download', provider, entry: e }),
      }));
    }
  }

  function loadLib(page) {
    lib.page = page;
    if (lib.src.startsWith('src_')) {
      if (page === 1) { lib.seen = new Set(); lib.end = false; showSkeleton(); }
      lib.busy = true;
      libMore.classList.add('hidden');
      ipc({ type: 'source_search', id: lib.src.slice(4), query: lib.query, page });
    } else if (lib.src === 'hysperwal') {
      if (page === 1) { lib.seen = new Set(); lib.end = false; }
      lib.busy = true;
      if (page === 1) { hideNotice(); showSkeleton(); } else showNotice('Carregando mais wallpapers...');
      libMore.classList.add('hidden');
      ipc({
        type: 'supabase_search',
        query: lib.query,
        page,
        request_id: ++lib.requestId,
        category: categoryFilter.value,
        resolution: document.getElementById('f-res').value,
        ratio: document.getElementById('f-ratio').value,
      });
    } else if (lib.src === 'steam') {
      showNotice('Procurando wallpapers do Wallpaper Engine na sua Steam...');
      ipc({ type: 'steam_scan' });
    } else {
      showNotice('Procurando PCs online na sua rede (leva uns 5 segundos)...');
      ipc({ type: 'community_refresh' });
    }
  }

  function selectSource(src) {
    lib.src = src;
    lib.query = '';
    queryInput.value = '';
    libGrid.innerHTML = '';
    libMore.classList.add('hidden');
    hideNotice();
    document.querySelectorAll('#lib-sources .filter-pill').forEach((b) => b.classList.toggle('active', b.dataset.src === src));
    searchForm.classList.toggle('hidden', src === 'steam');
    document.getElementById('lib-id-form').classList.toggle('hidden', src !== 'hysperwal');
    communityCard.classList.toggle('hidden', src !== 'community');
    steamAll.classList.toggle('hidden', src !== 'steam');
    queryInput.placeholder = src === 'community' ? 'Filtrar por nome do wallpaper ou da pessoa...' : 'Buscar wallpapers (ex: cyberpunk, floresta)...';
    document.getElementById('lib-filters').classList.toggle('hidden', src !== 'hysperwal');
    categoryFilter.replaceChildren(new Option('Categoria: todas', ''), ...hysperwalCategories.map((name) => new Option(name, name)));
    loadLib(1);
  }

  function ensureLibraryLoaded() {
    if (!lib.loaded) {
      lib.loaded = true;
      selectSource(lib.src);
    }
  }

  document.getElementById('lib-sources').addEventListener('click', (e) => {
    const b = e.target.closest('.filter-pill');
    if (b && b.id === 'btn-add-source') {
      document.getElementById('source-card').classList.toggle('hidden');
      return;
    }
    if (b && b.dataset.src) selectSource(b.dataset.src);
  });
  searchForm.addEventListener('submit', (e) => {
    e.preventDefault();
    lib.query = queryInput.value.trim();
    if (lib.src === 'community') { renderPeers(); return; }
    libGrid.innerHTML = '';
    loadLib(1);
  });
  libMore.onclick = () => loadLib(lib.page + 1);
  ['f-res', 'f-ratio', 'f-cat'].forEach((id) => document.getElementById(id).addEventListener('change', () => {
    libGrid.innerHTML = '';
    loadLib(1);
  }));
  // Rolagem infinita: carrega a proxima pagina quando o botao "Carregar mais" aparece na tela.
  try {
    new IntersectionObserver((en) => {
      if (en[0].isIntersecting && !lib.busy && !lib.end && (lib.src === 'hysperwal' || lib.src.startsWith('src_')) && lib.loaded) loadLib(lib.page + 1);
    }, { rootMargin: '400px' }).observe(libMore);
  } catch (_) {}

  window.__HYSPERWAL_ONLINE_RESULTS = (p) => {
    if (p.provider !== lib.src || p.query !== lib.query || p.page !== lib.page) return; // resposta atrasada
    if (p.provider === 'hysperwal' && p.request_id !== lib.requestId) return;
    lib.busy = false;
    clearSkeleton();
    if (!p.ok) {
      const retry = p.provider === 'hysperwal' ? ' Clique em Buscar para tentar novamente.' : '';
      showNotice((p.error || 'Falha ao buscar.') + retry, true, true);
      return;
    }
    hideNotice();
    // Filtro (proporção/resolução) pode esvaziar a página: busca as próximas sozinho (até 6 seguidas).
    if (p.provider === 'hysperwal' && p.items.length === 0 && p.has_more && (lib.skips = (p.page === 1 ? 0 : (lib.skips || 0)) + 1) <= 6) {
      showNotice('Procurando wallpapers com esse filtro...');
      loadLib(p.page + 1);
      return;
    }
    if (p.items.length === 0 && p.page === 1) {
      showNotice(p.has_more ? 'Nenhum resultado nesta página. Role para carregar mais.' : 'Nada encontrado para essa busca.');
    }
    const fresh = p.items.filter((e) => !lib.seen.has(e.id) && lib.seen.add(e.id));
    addOnlineCards(p.provider, fresh);
    lib.end = p.provider === 'hysperwal' ? !p.has_more : p.items.length === 0;
    if (p.items.length) libNotice.classList.add('hidden');
    libMore.classList.toggle('hidden', lib.end);
  };

  window.__HYSPERWAL_DL_PROGRESS = (id, pct) => {
    const b = dlButtons[id];
    if (!b) return;
    b.querySelector('.bar').style.width = `${pct}%`;
    b.querySelector('span').textContent = pct ? `Baixando ${pct}%` : 'Baixando...';
  };
  window.__HYSPERWAL_DL_DONE = (id, ok, err) => {
    const b = dlButtons[id];
    if (b) {
      b.querySelector('.bar').style.width = ok ? '100%' : '0';
      b.querySelector('span').textContent = ok ? 'Na biblioteca ✓' : 'Tentar de novo';
      b.disabled = !!ok;
    }
    window.__HYSPERWAL_TOAST(ok ? 'Adicionado à sua galeria' : `Falhou: ${err}`);
  };

  // Steam
  window.__HYSPERWAL_STEAM = (list) => {
    lib.steam = list;
    if (lib.src !== 'steam') return;
    libGrid.innerHTML = '';
    if (!list.length) {
      showNotice('Nenhum wallpaper do Wallpaper Engine encontrado. Os que você assina na Steam Workshop aparecem aqui. Só os tipos Vídeo e Web são compatíveis.');
      return;
    }
    const ok = list.filter((e) => e.supported).length;
    showNotice(`${list.length} wallpaper(s) encontrados, ${ok} compatível(is).`);
    for (const e of list) {
      const have = inLibrary(`steam_${e.id}`);
      libGrid.appendChild(makeLibCard({
        thumb: `http://127.0.0.1:${state.stream_port}/media/${encodeURIComponent(e.preview_key)}`,
        title: e.title, info: `Workshop • ${e.kind || '?'}`, video: e.kind === 'video',
        btn: have ? 'Na biblioteca ✓' : (e.supported ? 'Importar' : 'Tipo não suportado'),
        disabled: have || !e.supported, busy: 'Importando...',
        onClick: () => ipc({ type: 'steam_import', ids: [e.id] }),
      }));
    }
  };
  steamAll.onclick = () => {
    const ids = lib.steam.filter((e) => e.supported && !inLibrary(`steam_${e.id}`)).map((e) => e.id);
    if (!ids.length) { window.__HYSPERWAL_TOAST('Nada novo para importar'); return; }
    ipc({ type: 'steam_import', ids });
  };

  // Comunidade
  function renderCommunityCard() {
    const cfg = state.config;
    if (!cfg) return;
    const on = !!cfg.system.share_community_live;
    document.getElementById('community-addr').textContent = on ? (state.community_address || '—') : 'Desligado';
    document.getElementById('community-state').textContent = on
      ? 'Você está visível para quem estiver na mesma rede/VPN. Só os itens marcados com ⇪ na galeria são compartilhados.'
      : 'Ligue o compartilhamento para aparecer para os outros. Para ver os outros, não precisa ligar.';
    document.getElementById('btn-share-toggle').textContent = on ? 'Desligar compartilhamento' : 'Ligar compartilhamento';
  }
  document.getElementById('btn-share-toggle').onclick = () => {
    if (!state.config) return;
    state.config.system.share_community_live = !state.config.system.share_community_live;
    sendSystemUpdate();
  };
  document.getElementById('btn-community-refresh').onclick = () => { lib.peerSig = ''; showNotice('Procurando de novo...'); ipc({ type: 'community_refresh' }); };
  document.getElementById('community-connect-form').addEventListener('submit', (e) => {
    e.preventDefault();
    const v = document.getElementById('community-ip').value.trim();
    if (!/^[A-Za-z0-9.\-]+:\d{2,5}$/.test(v)) { window.__HYSPERWAL_TOAST('Use o formato IP:porta'); return; }
    libGrid.innerHTML = '';
    showNotice('Conectando...');
    ipc({ type: 'community_connect', addr: v });
  });
  function renderPeers() {
    const peers = lib.peers;
    libGrid.innerHTML = '';
    const q = lib.query.toLowerCase();
    const sorted = [...peers].sort((a, b) => Number(!!a.error) - Number(!!b.error));
    const online = sorted.filter((p) => !p.error);
    if (!peers.length) {
      showNotice('Ninguém online na sua rede agora. Peça para um amigo ligar o compartilhamento (aba Sistema) ou conecte por IP:porta.');
      return;
    }
    let shown = 0;
    for (const p of sorted) {
      const items = p.items.filter((it) => !q || it.title.toLowerCase().includes(q) || p.nick.toLowerCase().includes(q));
      const title = document.createElement('div');
      title.className = 'peer-title';
      title.innerHTML = `<span class="peer-dot ${p.error ? 'off' : 'on'}"></span> ${escapeHtml(p.nick)} <small>${escapeHtml(p.addr)} • ${p.error ? 'offline' : items.length + ' wallpaper(s)'}</small>`;
      if (!p.error && items.length === 0 && q) continue;
      libGrid.appendChild(title);
      for (const it of items) {
        shown++;
        const have = inLibrary(`community_${safeCommunity(it.id)}`);
        libGrid.appendChild(makeLibCard({
          thumb: it.kind === 'image' ? `http://${p.addr}/c/file/${encodeURIComponent(it.id)}` : '',
          title: it.title, info: `${formatBytes(it.size)} • ${p.nick}`, video: it.kind === 'video',
          btn: have ? 'Na biblioteca ✓' : 'Baixar', disabled: have, key: it.id,
          onClick: () => ipc({ type: 'community_download', addr: p.addr, nick: p.nick, item: it }),
        }));
      }
    }
    const total = online.reduce((n, p) => n + p.items.length, 0);
    showNotice(`${online.length} pessoa(s) online • ${total} wallpaper(s) disponíveis${q ? ` • ${shown} com o filtro` : ''} • atualiza sozinho`);
  }
  window.__HYSPERWAL_COMMUNITY = (peers) => {
    if (lib.src !== 'community') return;
    const sig = JSON.stringify(peers.map((p) => [p.addr, p.nick, !!p.error, p.items.map((i) => i.id)]));
    if (sig === lib.peerSig && libGrid.children.length) return; // nada mudou: sem piscar
    lib.peerSig = sig;
    lib.peers = peers;
    renderPeers();
  };
  // Atualiza a comunidade sozinho enquanto a aba esta aberta.
  setInterval(() => {
    const open = document.querySelector('.tab-panel.active')?.dataset.tab === 'library';
    if (open && lib.src === 'community' && !document.hidden) ipc({ type: 'community_refresh' });
  }, 20000);


  // ===== Fontes por API (testadas antes de adicionar) =====
  const srcResult = document.getElementById('source-result');
  const srcVal = () => ({
    name: document.getElementById('src-name').value.trim(),
    url: document.getElementById('src-url').value.trim(),
    header_name: document.getElementById('src-hname').value.trim(),
    header_value: document.getElementById('src-hvalue').value,
  });
  function srcBusy(b) {
    ['src-test', 'src-add'].forEach((id) => { document.getElementById(id).disabled = b; });
    srcResult.className = 'source-result' + (b ? ' busy' : ' hidden');
    if (b) srcResult.textContent = 'Testando a fonte... (conexão, JSON e links de imagem)';
  }
  document.getElementById('src-test').onclick = () => {
    const v = srcVal();
    if (!v.url) { window.__HYSPERWAL_TOAST('Cole o endereço da API'); return; }
    srcBusy(true);
    ipc({ type: 'source_test', url: v.url, header_name: v.header_name, header_value: v.header_value });
  };
  document.getElementById('source-form').addEventListener('submit', (e) => {
    e.preventDefault();
    const v = srcVal();
    if (!v.name || !v.url) { window.__HYSPERWAL_TOAST('Preencha nome e endereço'); return; }
    srcBusy(true);
    ipc({ type: 'source_add', ...v });
  });
  window.__HYSPERWAL_SOURCE_TEST = (r) => {
    srcBusy(false);
    srcResult.className = `source-result ${r.ok ? 'ok' : 'err'}`;
    srcResult.textContent = r.ok ? `✓ Funciona: ${r.count} itens encontrados (ex.: “${r.sample}”). Agora é só adicionar.` : `✗ Não funcionou: ${r.error}`;
  };
  window.__HYSPERWAL_SOURCE_ADDED = (r) => {
    srcBusy(false);
    srcResult.className = `source-result ${r.ok ? 'ok' : 'err'}`;
    if (r.ok) {
      srcResult.textContent = `✓ “${r.name}” testada e adicionada (${r.count} itens). Ela já aparece ao lado de Comunidade.`;
      ['src-name', 'src-url', 'src-hname', 'src-hvalue'].forEach((id) => { document.getElementById(id).value = ''; });
      window.__HYSPERWAL_TOAST('Fonte adicionada');
    } else {
      srcResult.textContent = `✗ Não adicionada: ${r.error}`;
    }
  };
  function renderSources() {
    if (!state.config) return;
    const list = state.config.system.sources || [];
    const sig = JSON.stringify(list.map((x) => [x.id, x.name]));
    if (sig === renderSources.sig) return;
    renderSources.sig = sig;
    const pills = document.getElementById('lib-custom-pills');
    pills.replaceChildren(...list.map((x) => {
      const b = document.createElement('button');
      b.className = `filter-pill${lib.src === `src_${x.id}` ? ' active' : ''}`;
      b.dataset.src = `src_${x.id}`;
      b.textContent = x.name;
      return b;
    }));
    const box = document.getElementById('source-list');
    box.replaceChildren(...list.map((x) => {
      const row = document.createElement('div');
      row.className = 'source-item';
      row.innerHTML = `<div><strong>${escapeHtml(x.name)}</strong><small>${escapeHtml(x.url)}</small></div>`;
      const del = document.createElement('button');
      del.className = 'glass-btn subtle';
      del.textContent = 'Remover';
      del.onclick = () => { if (lib.src === `src_${x.id}`) selectSource('hysperwal'); ipc({ type: 'source_remove', id: x.id }); };
      row.appendChild(del);
      return row;
    }));
  }

  // ===== Colar ID =====
  const idInput = document.getElementById('lib-id');
  function handleIdInput() {
    const raw = idInput.value.trim();
    if (!raw) return;
    if (/^https?:\/\//i.test(raw) && !/steamcommunity\.com/i.test(raw)) {
      window.__HYSPERWAL_TOAST('Baixando imagem do link...');
      ipc({ type: 'link_import', url: raw });
      idInput.value = '';
      return;
    }
    const hw = raw.match(/HW-[0-9A-Fa-f]{8}/);
    if (hw) {
      const id = hw[0].toUpperCase();
      window.__HYSPERWAL_TOAST(`Baixando ${id}...`);
      ipc({ type: 'supabase_download', id });
      idInput.value = '';
      return;
    }
    const st = raw.match(/(?:[?&]id=|^)(\d{6,20})\b/);
    if (st) {
      const id = st[1];
      if (lib.steam.some((e) => e.id === id && e.supported)) {
        ipc({ type: 'steam_import', ids: [id] });
        window.__HYSPERWAL_TOAST('Importando do seu Wallpaper Engine...');
      } else {
        ipc({ type: 'open_url', url: `steam://url/CommunityFilePage/${id}` });
        window.__HYSPERWAL_TOAST('Abri na Steam. Assine lá; depois de baixar, ele aparece na aba Steam.');
      }
      idInput.value = '';
      return;
    }
    window.__HYSPERWAL_TOAST('ID não reconhecido. Use o formato HW-XXXXXXXX.');
  }
  document.getElementById('btn-link').addEventListener('click', () => {
    document.querySelector('[data-target="library"]').click();
    setTimeout(() => { const i = document.getElementById('lib-id'); if (i) { i.focus(); window.__HYSPERWAL_TOAST('Cole o link do Pinterest ou da imagem no campo de ID'); } }, 150);
  });
  document.getElementById('lib-id-form').addEventListener('submit', (e) => { e.preventDefault(); handleIdInput(); });
  idInput.addEventListener('paste', () => setTimeout(handleIdInput, 0));
  window.__HYSPERWAL_STEAM_PRESENT = (n) => {
    document.getElementById('pill-steam').classList.toggle('hidden', !n);
    if (n) ipc({ type: 'steam_scan' });
  };

  // ===== Widgets =====
  let widgetTimer = null;
  let widgetBusyUntil = 0;
  const wLabel = { clock: 'Relógio', analog: 'Relógio analógico', date: 'Data', text: 'Texto', calendar: 'Calendário', countdown: 'Contagem regressiva', progress: 'Progresso', music: 'Música', battery: 'Bateria', image: 'Imagem' };
  const wFonts = ['Segoe UI Variable Display', 'Segoe UI', 'Georgia', 'Consolas', 'Impact', 'Comic Sans MS', 'Palatino Linotype', 'Trebuchet MS'];
  const wDefaults = {
    clock: { size: 120, y: 45 }, analog: { size: 90, y: 45, glass: true }, date: { size: 36, y: 62 }, text: { size: 40, y: 80, text: 'Olá!' },
    calendar: { size: 48, y: 50, glass: true }, countdown: { size: 44, y: 50, glass: true, text: 'Meu evento' },
    progress: { size: 44, y: 50, glass: true }, music: { size: 44, y: 82, glass: true }, battery: { size: 44, y: 50, glass: true }, image: { size: 80, y: 50 },
  };
  function sendWidgets() {
    if (!state.config) return;
    clearTimeout(widgetTimer);
    widgetBusyUntil = Date.now() + 1500;
    widgetTimer = setTimeout(() => ipc({ type: 'update_widgets', enabled: !!state.config.widgets_enabled, widgets: state.config.widgets }), 200);
  }
  let hwStage = null;
  function renderWidgetPreview() {
    const box = document.getElementById('widget-preview');
    if (!box || !state.config || !window.__HW_RENDER) return;
    if (!hwStage || !box.contains(hwStage)) {
      box.innerHTML = '';
      hwStage = document.createElement('div');
      hwStage.style.cssText = 'position:absolute;left:0;top:0;width:1920px;height:1080px;transform-origin:0 0';
      box.appendChild(hwStage);
    }
    hwStage.style.transform = `scale(${(box.clientWidth || 360) / 1920})`;
    const act = state.config.items.find((i) => i.id === state.config.active_wallpaper_id);
    box.style.backgroundImage = act && (act.kind === 'image' || act.kind === 'animated_image') ? `url("${mediaUrlForItem(act)}")` : '';
    const list = state.config.widgets.map((w) => ({ ...w, anim: 'none', preview: 0.74 }));
    if (!list.length) { if (window.__hw) window.__hw.els = {}; hwStage.innerHTML = ''; return; }
    if (!hwStage.querySelector('#hw-widgets')) { const r = document.createElement('div'); r.id = 'hw-widgets'; hwStage.appendChild(r); if (window.__hw) window.__hw.els = {}; }
    window.__HW_RENDER(list);
  }
  function renderWidgets() {
    if (!state.config) return;
    document.getElementById('chk-widgets').checked = !!state.config.widgets_enabled;
    const ws = state.config.widgets;
    if (!ws.some((w) => w.id === renderWidgets.sel)) renderWidgets.sel = ws.length ? ws[0].id : null;
    const chips = document.getElementById('widget-chips');
    const chipSig = JSON.stringify(ws.map((w) => [w.id, w.kind, renderWidgets.sel]));
    if (chipSig !== renderWidgets.chipSig) {
      renderWidgets.chipSig = chipSig;
      chips.replaceChildren(...ws.map((w, i) => {
        const b = document.createElement('button');
        b.type = 'button';
        b.className = 'wchip' + (w.id === renderWidgets.sel ? ' active' : '');
        b.dataset.id = w.id;
        b.textContent = `${i + 1}. ${wLabel[w.kind] || w.kind}`;
        return b;
      }));
      document.getElementById('card-widget-edit').classList.toggle('empty', !ws.length);
    }
    const sig = JSON.stringify(state.config.widgets.map((w) => w.id));
    const list = document.getElementById('widget-list');
    if (sig !== renderWidgets.sig) {
      renderWidgets.sig = sig;
      list.replaceChildren(...state.config.widgets.map((w) => {
        const row = document.createElement('div');
        row.className = 'widget-row';
        row.dataset.id = w.id;
        const rng = (f, label, min, max, step) => `<label class="wr-rng"><span>${label}</span><input type="range" data-f="${f}" min="${min}" max="${max}" step="${step || 1}" value="${w[f]}"></label>`;
        const chk = (f, label) => `<label><input type="checkbox" data-f="${f}" ${w[f] ? 'checked' : ''}> ${label}</label>`;
        const textual = ['text', 'clock', 'date'].includes(w.kind);
        let extra = '';
        if (w.kind === 'text') extra += `<textarea class="text-field" data-f="text" rows="3" maxlength="400" placeholder="Seu texto (Enter para nova linha)">${escapeHtml(w.text)}</textarea>`;
        if (w.kind === 'countdown') extra += `<input class="text-field" data-f="text" maxlength="60" placeholder="Nome do evento" value="${escapeHtml(w.text)}"><input class="text-field" type="datetime-local" data-f="target" value="${escapeHtml(w.target || '')}">`;
        if (w.kind === 'image') extra += `<input class="text-field" data-f="text" placeholder="Link https://… da imagem" value="${escapeHtml(w.text)}"><button class="glass-btn" data-pick-img type="button">Escolher arquivo…</button>`;
        if (w.kind === 'music') extra += '<p class="hint">Mostra a música tocando (Spotify, YouTube Music, navegador…) com capa e barra de progresso.</p>';
        if (textual) extra += `<select class="text-field" data-f="font">${wFonts.map((f) => `<option ${f === w.font ? 'selected' : ''}>${f}</option>`).join('')}</select>
          <div class="wr-checks">${chk('bold', 'Negrito')}${chk('italic', 'Itálico')}<select class="text-field" data-f="align">${['left', 'center', 'right'].map((a) => `<option value="${a}" ${a === w.align ? 'selected' : ''}>${{ left: 'Esquerda', center: 'Centro', right: 'Direita' }[a]}</option>`).join('')}</select></div>`;
        if (w.kind === 'clock') extra += `<div class="wr-checks">${chk('seconds', 'Segundos')}${chk('h24', '24 horas')}</div>`;
        const sum = { clock: 'hora', analog: 'ponteiros', date: 'data', text: (w.text || '').slice(0, 18), calendar: 'mês', countdown: (w.text || '').slice(0, 18), progress: 'dia / ano', music: 'tocando agora', image: 'foto' }[w.kind] || '';
        row.classList.toggle('open', renderWidgets.sel === w.id);
        row.innerHTML = `<div class="wr-head" data-toggle><strong>${wLabel[w.kind] || w.kind}</strong><span class="wr-sum">${escapeHtml(sum)}</span><input type="color" data-f="color" value="${w.color}"><button class="icon-mini-btn danger" data-del title="Remover">×</button><svg class="wr-chev" viewBox="0 0 14 14"><path d="M3 5l4 4 4-4"/></svg></div>
          <div class="wr-collapse"><div class="wr-body">
          ${extra}
          <div class="wr-checks">${chk('glass', 'Cartão de vidro')}<select class="text-field" data-f="anim">${[['slide', 'Entra de fora da tela'], ['pop', 'Surge (zoom)'], ['fade', 'Aparece (fade)'], ['none', 'Sem animação']].map(([v, n]) => `<option value="${v}" ${v === w.anim ? 'selected' : ''}>${n}</option>`).join('')}</select></div>
          ${rng('size', 'Tamanho', 16, 300)}${rng('x', 'Horizontal', 0, 100, 0.5)}${rng('y', 'Vertical', 0, 100, 0.5)}${rng('opacity', 'Opacidade', 0.2, 1, 0.05)}
          </div></div>`;
        return row;
      }));
      if (!state.config.widgets.length) list.innerHTML = '<p class="hint">Nenhum widget ainda. Adicione um relógio, calendário, música, imagem…</p>';
    }
    document.querySelectorAll('#widget-list .widget-row').forEach((r) => r.classList.toggle('open', r.dataset.id === renderWidgets.sel));
    renderWidgetPreview();
  }
  document.getElementById('widget-chips').addEventListener('click', (e) => {
    const b = e.target.closest('.wchip');
    if (!b) return;
    renderWidgets.sel = b.dataset.id;
    renderWidgets.chipSig = null;
    renderWidgets();
  });
  document.getElementById('chk-widgets').addEventListener('change', (e) => {
    if (!state.config) return;
    state.config.widgets_enabled = e.target.checked;
    sendWidgets();
    window.__HYSPERWAL_TOAST(e.target.checked ? 'Widgets ligados' : 'Widgets desligados');
  });
  document.querySelectorAll('[data-add-widget]').forEach((b) => b.addEventListener('click', () => {
    if (!state.config) return;
    const kind = b.dataset.addWidget;
    const n = state.config.widgets.length;
    const d = wDefaults[kind] || {};
    state.config.widgets.push({
      id: `w${Date.now().toString(36)}`, kind, text: d.text || '', x: 50, y: (d.y || 50) + (kind === 'clock' ? 0 : n % 3 * 3),
      size: d.size || 40, color: '#ffffff', opacity: 0.95, seconds: false, h24: true, font: 'Segoe UI Variable Display',
      bold: false, italic: false, align: 'center', glass: !!d.glass, anim: 'slide', target: '',
    });
    state.config.widgets_enabled = true;
    renderWidgets.sel = state.config.widgets[state.config.widgets.length - 1].id;
    renderWidgets.sig = null;
    renderWidgets.chipSig = null;
    renderWidgets();
    sendWidgets();
  }));
  document.getElementById('widget-list').addEventListener('input', (e) => {
    const row = e.target.closest('.widget-row');
    const f = e.target.dataset.f;
    if (!row || !f || !state.config) return;
    const w = state.config.widgets.find((x) => x.id === row.dataset.id);
    if (!w) return;
    w[f] = e.target.type === 'checkbox' ? e.target.checked : (e.target.type === 'range' ? parseFloat(e.target.value) : e.target.value);
    renderWidgetPreview();
    sendWidgets();
  });
  document.getElementById('widget-list').addEventListener('click', (e) => {
    const row = e.target.closest('.widget-row');
    if (!row) return;
    if (e.target.closest('[data-pick-img]')) { ipc({ type: 'widget_pick_image', id: row.dataset.id }); return; }
    if (!e.target.closest('[data-del]')) return;
    state.config.widgets = state.config.widgets.filter((x) => x.id !== row.dataset.id);
    renderWidgets.sig = null;
    renderWidgets.chipSig = null;
    renderWidgets();
    sendWidgets();
  });
  // Resposta do seletor de imagem do widget.
  window.__HYSPERWAL_WIDGET_IMAGE = (id, path) => {
    const w = state.config && state.config.widgets.find((x) => x.id === id);
    if (!w) return;
    w.text = path;
    renderWidgets.sig = null;
    renderWidgets();
    sendWidgets();
  };


  // ===== Busca da galeria =====
  document.getElementById('home-search').addEventListener('input', (e) => {
    homeQuery = e.target.value.trim().toLowerCase();
    renderGallery();
  });

  // ===== Menu de contexto (botao direito) =====
  let ctxEl = null;
  function closeCtx() { if (ctxEl) { ctxEl.remove(); ctxEl = null; } }
  function openCtx(x, y, entries) {
    closeCtx();
    ctxEl = document.createElement('div');
    ctxEl.className = 'ctx-menu';
    for (const en of entries) {
      if (en === '-') { ctxEl.appendChild(document.createElement('hr')); continue; }
      const b = document.createElement('button');
      b.type = 'button';
      if (en.danger) b.className = 'danger';
      b.innerHTML = `<span class="ic">${en.ic}</span>${en.label}`;
      b.onclick = () => { closeCtx(); en.run(); };
      ctxEl.appendChild(b);
    }
    document.body.appendChild(ctxEl);
    const r = ctxEl.getBoundingClientRect();
    ctxEl.style.left = `${Math.min(x, innerWidth - r.width - 8)}px`;
    ctxEl.style.top = `${Math.min(y, innerHeight - r.height - 8)}px`;
  }
  document.addEventListener('contextmenu', (e) => {
    if (e.target.closest('input[type=text], input[type=password], input:not([type]), textarea')) return; // colar/copiar continua nativo
    e.preventDefault();
    const card = e.target.closest('#wallpaper-grid .wp-card');
    const item = card && state.config && state.config.items.find((i) => i.id === card.dataset.id);
    if (!item) { closeCtx(); return; }
    const entries = [
      { ic: '▶', label: item.id === state.config.active_wallpaper_id ? 'Em uso agora' : 'Usar como wallpaper', run: () => { if (item.id !== state.config.active_wallpaper_id) { card.classList.add('applying'); ipc({ type: 'select_wallpaper', id: item.id }); } } },
      { ic: item.favorite ? '★' : '☆', label: item.favorite ? 'Tirar dos favoritos' : 'Favoritar', run: () => { markFly(item); ipc({ type: 'toggle_favorite', id: item.id }); } },
    ];
    if (item.kind === 'image') {
      entries.push({ ic: '✦', label: 'Melhorar qualidade (HD)', run: () => { window.__HYSPERWAL_TOAST('Melhorando a imagem... pode levar alguns segundos'); ipc({ type: 'enhance_image', id: item.id, strength: 50 }); } });
      entries.push({ ic: '🖼', label: 'Definir no Windows', run: () => ipc({ type: 'set_windows_wallpaper', id: item.id }) });
    }
    if (!item.builtin) {
      if (item.kind !== 'html') entries.push({ ic: '⇪', label: item.shared ? 'Parar de compartilhar' : 'Compartilhar na rede', run: () => ipc({ type: 'set_shared', id: item.id, shared: !item.shared }) });
      entries.push('-');
      entries.push({ ic: '↗', label: 'Abrir pasta do arquivo', run: () => ipc({ type: 'reveal_file', id: item.id }) });
      entries.push({ ic: '×', label: 'Remover da biblioteca', danger: true, run: () => ipc({ type: 'remove_wallpaper', id: item.id }) });
    }
    openCtx(e.clientX, e.clientY, entries);
  });
  document.addEventListener('mousedown', (e) => { if (ctxEl && !e.target.closest('.ctx-menu')) closeCtx(); });
  document.addEventListener('keydown', (e) => { if (e.key === 'Escape') { closeCtx(); closeSelects(); } });
  document.getElementById('viewport').addEventListener('scroll', closeCtx, { passive: true });
  window.addEventListener('blur', closeCtx);

  // ===== Seletor proprio: o card expande para baixo com as opcoes =====
  const CHEV = '<svg viewBox="0 0 14 14"><path d="M3 5l4 4 4-4"/></svg>';
  let popEl = null, popOwner = null;
  function closeSelects(except) {
    if (popEl && popOwner !== except) {
      const el = popEl, ow = popOwner;
      popEl = null; popOwner = null;
      ow && ow.classList.remove('open');
      el.classList.remove('show');
      setTimeout(() => el.remove(), 220);
    }
  }
  function enhanceSelect(sel) {
    if (sel.dataset.hw) return;
    sel.dataset.hw = '1';
    sel.classList.add('hw-native');
    const wrap = document.createElement('div');
    wrap.className = 'hw-select';
    wrap.innerHTML = `<button type="button" class="hw-sel-btn"><span class="hw-sel-label"></span>${CHEV}</button>`;
    sel.after(wrap);
    const label = wrap.querySelector('.hw-sel-label');
    const refresh = () => {
      const cur = sel.options[sel.selectedIndex];
      label.textContent = cur ? cur.textContent : '';
      if (popEl && popOwner === wrap) popEl.querySelectorAll('div').forEach((d) => d.classList.toggle('sel', d.dataset.v === sel.value));
    };
    const desc = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value');
    Object.defineProperty(sel, 'value', { configurable: true, get() { return desc.get.call(this); }, set(v) { desc.set.call(this, v); refresh(); } });
    wrap.querySelector('.hw-sel-btn').addEventListener('click', (e) => {
      e.stopPropagation();
      if (popOwner === wrap) { closeSelects(); return; }
      closeSelects();
      const r = wrap.getBoundingClientRect();
      const pop = document.createElement('div');
      pop.className = 'hw-pop';
      for (const o of sel.options) {
        const d = document.createElement('div');
        d.dataset.v = o.value;
        d.textContent = o.textContent;
        if (o.value === sel.value) d.className = 'sel';
        pop.appendChild(d);
      }
      document.body.appendChild(pop);
      const h = Math.min(pop.scrollHeight, 260);
      const below = innerHeight - r.bottom - 10;
      pop.style.left = `${r.left}px`;
      pop.style.width = `${r.width}px`;
      pop.style.maxHeight = `${Math.max(120, Math.min(260, below))}px`;
      pop.style.top = `${r.bottom - 1}px`;
      if (below < Math.min(h, 160) && r.top > below) { pop.style.top = ''; pop.style.bottom = `${innerHeight - r.top - 1}px`; pop.classList.add('up'); }
      pop.addEventListener('click', (ev) => {
        const d = ev.target.closest('div[data-v]');
        if (!d) return;
        desc.set.call(sel, d.dataset.v);
        refresh();
        closeSelects();
        sel.dispatchEvent(new Event('input', { bubbles: true }));
        sel.dispatchEvent(new Event('change', { bubbles: true }));
      });
      requestAnimationFrame(() => pop.classList.add('show'));
      popEl = pop; popOwner = wrap;
      wrap.classList.add('open');
    });
    new MutationObserver(refresh).observe(sel, { childList: true, subtree: true });
    sel.addEventListener('change', refresh);
    refresh();
  }
  const enhanceAll = (root) => (root || document).querySelectorAll('select:not([data-hw])').forEach(enhanceSelect);
  enhanceAll();
  new MutationObserver((muts) => { for (const m of muts) for (const n of m.addedNodes) if (n.nodeType === 1) { if (n.matches && n.matches('select')) enhanceSelect(n); else enhanceAll(n); } }).observe(document.body, { childList: true, subtree: true });
  document.addEventListener('mousedown', (e) => { if (!e.target.closest('.hw-select') && !e.target.closest('.hw-pop')) closeSelects(); });
  document.getElementById('viewport').addEventListener('scroll', () => closeSelects(), { passive: true });

  // ===== Pastas, links legais e desempenho do app =====
  document.getElementById('btn-open-folder').onclick = () => ipc({ type: 'open_library_folder' });
  document.addEventListener('click', (e) => {
    const a = e.target.closest('a[data-link]');
    if (!a) return;
    e.preventDefault();
    ipc({ type: 'open_url', url: a.dataset.link });
  });
  // ===== Aparencia: cor principal, tom do painel, cantos, tamanho do menu =====
  const ACCENTS = ['#e4f55b', '#ff8a65', '#8fb4ff', '#c9a7ff', '#6ee7b7', '#ffc247', '#efede6'];
  const TONES = { black: ['#0b0b0c', '#161617', '#1d1d1e'], graphite: ['#101112', '#1c1d1f', '#242628'], blue: ['#0a0c10', '#12161d', '#181d26'], warm: ['#0e0c0a', '#1a1714', '#221e1a'] };
  const ROUNDS = { sharp: ['10px', '10px', '14px', 0.16], soft: ['30px', '22px', '28px', 0.34], round: ['40px', '30px', '36px', 0.5] };
  if (!uiPrefs.accent) uiPrefs.accent = '#e4f55b';
  if (!uiPrefs.tone) uiPrefs.tone = 'black';
  if (!uiPrefs.round) uiPrefs.round = 'soft';
  if (!uiPrefs.rail) uiPrefs.rail = 'md';
  const saveLook = () => { try { localStorage.setItem('hw_ui_prefs2', JSON.stringify(uiPrefs)); } catch (_) {} };
  const lum = (h) => { const n = parseInt(h.slice(1), 16); const f = (v) => { v /= 255; return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4; }; return 0.2126 * f(n >> 16 & 255) + 0.7152 * f(n >> 8 & 255) + 0.0722 * f(n & 255); };
  function applyLook() {
    const r = document.documentElement.style;
    const acc = /^#[0-9a-f]{6}$/i.test(uiPrefs.accent) ? uiPrefs.accent : '#e4f55b';
    r.setProperty('--acc', acc); r.setProperty('--acc-ink', lum(acc) > 0.36 ? '#14140f' : '#ffffff');
    const t = TONES[uiPrefs.tone] || TONES.black; r.setProperty('--frame', t[0]); r.setProperty('--paper', t[1]); r.setProperty('--paper-2', t[2]);
    const rd = ROUNDS[uiPrefs.round] || ROUNDS.soft; r.setProperty('--panel-r', rd[0]); r.setProperty('--r-card', rd[1]); r.setProperty('--r-hero', rd[2]); r.setProperty('--r-item', String(rd[3]));
    applyScale();
    document.querySelectorAll('#accent-swatches .swatch').forEach((b) => b.classList.toggle('on', b.dataset.c.toLowerCase() === acc.toLowerCase()));
    const ic = document.getElementById('inp-accent'); if (ic) ic.value = acc;
    const ih = document.getElementById('inp-accent-hex'); if (ih && document.activeElement !== ih) ih.value = acc;
    [['tone-selector', uiPrefs.tone], ['round-selector', uiPrefs.round], ['rail-selector', uiPrefs.rail]].forEach(([id, v]) => document.querySelectorAll(`#${id} .seg-btn`).forEach((b) => b.classList.toggle('active', b.dataset.v === v)));
    if (typeof lensRefresh === 'function') lensRefresh();
  }
  (function initLook() {
    const sw = document.getElementById('accent-swatches');
    if (!sw) return;
    ACCENTS.forEach((c) => { const b = document.createElement('button'); b.type = 'button'; b.className = 'swatch'; b.dataset.c = c; b.style.background = c; b.setAttribute('aria-label', c); sw.appendChild(b); });
    sw.addEventListener('click', (e) => { const b = e.target.closest('.swatch'); if (!b) return; uiPrefs.accent = b.dataset.c; saveLook(); applyLook(); });
    document.getElementById('inp-accent').addEventListener('input', (e) => { uiPrefs.accent = e.target.value; saveLook(); applyLook(); });
    document.getElementById('inp-accent-hex').addEventListener('input', (e) => { let v = e.target.value.trim(); if (v && v[0] !== '#') v = `#${v}`; if (/^#[0-9a-f]{6}$/i.test(v)) { uiPrefs.accent = v; saveLook(); applyLook(); } });
    [['tone-selector', 'tone'], ['round-selector', 'round'], ['rail-selector', 'rail']].forEach(([id, key]) => document.getElementById(id).addEventListener('click', (e) => { const b = e.target.closest('.seg-btn'); if (!b) return; uiPrefs[key] = b.dataset.v; saveLook(); applyLook(); }));
    document.getElementById('btn-look-reset').addEventListener('click', () => { uiPrefs.accent = '#e4f55b'; uiPrefs.tone = 'black'; uiPrefs.round = 'soft'; uiPrefs.rail = 'md'; saveLook(); applyLook(); window.__HYSPERWAL_TOAST('Aparência restaurada'); });
    applyLook();
  })();
  document.getElementById('chk-ui-anim')?.addEventListener('change', (e) => { uiPrefs.anim = e.target.checked; applyUiPrefs(); });
  applyUiPrefs();

  window.__HYSPERWAL_STATE = (payload) => {
    if (state.config && payload.config && Date.now() < widgetBusyUntil) {
      payload.config.widgets = state.config.widgets;
      payload.config.widgets_enabled = state.config.widgets_enabled;
    }
    state = payload;
    renderGallery();
    renderFavRail();
    renderPreviewBox();
    syncInputsFromConfig();
    updateTelemetryUI(state.telemetry);
  };

  window.__HYSPERWAL_TELEMETRY = (t) => {
    updateTelemetryUI(t);
  };

  window.__HYSPERWAL_MAXIMIZED = (max) => {
    janela.classList.toggle('maximizada', !!max);
  };

  ipc({ type: 'ready' });
})();
