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
  let uiWaveSpeed = 1.0;

  // ===== Controles da Janela (arrastar, minimizar, maximizar, fechar, redimensionar) =====
  const janela = document.getElementById('janela');
  const dragBar = document.getElementById('drag-bar');
  const wallpaperViewer = document.getElementById('wallpaper-viewer');
  const viewerMedia = document.getElementById('viewer-media');
  let viewerItemId = null;
  let viewerTrigger = null;

  dragBar.addEventListener('mousedown', (e) => {
    if (e.target.closest('.botoes')) return;
    if (e.button === 0) ipc({ type: 'drag' });
  });
  dragBar.addEventListener('dblclick', (e) => {
    if (e.target.closest('.botoes')) return;
    ipc({ type: 'maximize' });
  });

  document.getElementById('minimizar').onclick = () => ipc({ type: 'minimize' });
  document.getElementById('maximizar').onclick = () => ipc({ type: 'maximize' });
  document.getElementById('fechar').onclick = () => ipc({ type: 'close' });
  document.getElementById('btn-quick-mute').onclick = () => ipc({ type: 'toggle_mute' });
  document.getElementById('btn-mute-big').onclick = () => ipc({ type: 'toggle_mute' });
  document.getElementById('btn-quick-pause').onclick = () => ipc({ type: 'toggle_pause' });
  document.getElementById('btn-toggle-pause-big').onclick = () => ipc({ type: 'toggle_pause' });
  document.getElementById('viewer-close').onclick = closeWallpaperViewer;
  wallpaperViewer.addEventListener('click', (event) => {
    if (event.target === wallpaperViewer) closeWallpaperViewer();
  });
  document.addEventListener('keydown', (event) => {
    if (wallpaperViewer.classList.contains('hidden')) return;
    if (event.key === 'Escape') {
      closeWallpaperViewer();
      return;
    }
    if (event.key === 'Tab') {
      const buttons = Array.from(wallpaperViewer.querySelectorAll('button:not(.hidden):not([disabled])'));
      const first = buttons[0];
      const last = buttons[buttons.length - 1];
      if (event.shiftKey && document.activeElement === first) {
        event.preventDefault();
        last.focus();
      } else if (!event.shiftKey && document.activeElement === last) {
        event.preventDefault();
        first.focus();
      }
    }
  });
  document.getElementById('viewer-apply').onclick = () => {
    if (!viewerItemId) return;
    ipc({ type: 'select_wallpaper', id: viewerItemId });
    closeWallpaperViewer();
  };
  document.getElementById('viewer-windows').onclick = () => {
    if (viewerItemId) ipc({ type: 'set_windows_wallpaper', id: viewerItemId });
  };
  document.getElementById('viewer-favorite').onclick = () => {
    if (viewerItemId) ipc({ type: 'toggle_favorite', id: viewerItemId });
  };
  document.getElementById('viewer-reveal').onclick = () => {
    if (viewerItemId) ipc({ type: 'reveal_file', id: viewerItemId });
  };

  document.getElementById('resize-grip').addEventListener('mousedown', (e) => {
    if (e.button === 0) ipc({ type: 'resize' });
  });

  // ===== Specular Mouse Tracking nos Cards Liquid Glass =====
  document.addEventListener('mousemove', (e) => {
    const card = e.target.closest('.glass-card, .wp-card, .viewer-shell');
    if (!card) return;
    const r = card.getBoundingClientRect();
    card.style.setProperty('--mx', `${e.clientX - r.left}px`);
    card.style.setProperty('--my', `${e.clientY - r.top}px`);
  });

  // ===== Fundo Animado WebGL Preto e Branco (base exata do usuário) =====
  const canvas = document.getElementById('fundo');
  const gl = canvas.getContext('webgl', { antialias: false, powerPreference: 'low-power' });
  // O app fecha na bandeja: la ele nao pode gastar GPU (isso causava engasgos no wallpaper).
  let uiActive = true;
  let startUiLoop = () => {};
  window.__HYSPERWAL_UI_ACTIVE = (a) => {
    uiActive = !!a;
    if (uiActive) startUiLoop();
  };
  if (gl) {
    const vertice = `attribute vec2 p; void main(){ gl_Position = vec4(p,0.,1.); }`;
    const pixel = `
      precision highp float;
      uniform vec2 tela;
      uniform float t;

      float hash(vec2 p){ return fract(sin(dot(p, vec2(127.1,311.7))) * 43758.5453); }
      float ruido(vec2 p){
        vec2 i = floor(p), f = fract(p);
        f = f*f*(3.-2.*f);
        return mix(mix(hash(i), hash(i+vec2(1,0)), f.x),
                   mix(hash(i+vec2(0,1)), hash(i+vec2(1,1)), f.x), f.y);
      }

      void main(){
        vec2 uv = gl_FragCoord.xy / tela;
        float a = ruido(uv*vec2(1.8,2.2) + vec2(t*.55, t*.22));
        float b = ruido(uv*vec2(2.6,3.0) - vec2(t*.42, -t*.30) + a);
        float y = uv.y + .13 + (a-.5)*.50 + (b-.5)*.36
                + sin(uv.x*4.0 + t*1.30)*.085
                + sin(uv.x*7.0 - t*0.90)*.040;

        float c = mix(.015, .20, smoothstep(.08, .42, y));
        c = mix(c, .50, smoothstep(.38, .68, y));
        c = mix(c, .94, smoothstep(.66, 1.02, y));

        c += (hash(gl_FragCoord.xy) - .5) / 128.;
        gl_FragColor = vec4(vec3(c), 1.);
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

  function updateLens(btn) {
    if (!btn) return;
    const dockRect = dock.getBoundingClientRect();
    const btnRect = btn.getBoundingClientRect();
    const left = btnRect.left - dockRect.left - 5;
    lens.style.width = `${btnRect.width}px`;
    lens.style.transform = `translateX(${left}px)`;
  }

  dockBtns.forEach((btn) => {
    btn.addEventListener('click', () => {
      dockBtns.forEach((b) => b.classList.remove('active'));
      btn.classList.add('active');
      updateLens(btn);

      const target = btn.dataset.target;
      panels.forEach((p) => {
        p.classList.toggle('active', p.dataset.tab === target);
      });
      if (target === 'library') ensureLibraryLoaded();
    });
  });

  window.addEventListener('resize', () => {
    updateLens(dock.querySelector('.dock-item.active'));
  });
  setTimeout(() => updateLens(dock.querySelector('.dock-item.active')), 40);

  // ===== Filtros da Galeria =====
  document.getElementById('media-filters').addEventListener('click', (e) => {
    const btn = e.target.closest('.filter-pill');
    if (!btn) return;
    document.querySelectorAll('.filter-pill').forEach((b) => b.classList.remove('active'));
    btn.classList.add('active');
    currentFilter = btn.dataset.filter;
    renderGallery();
  });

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
  bindCheck('chk-start-min', (c) => { if (state.config) { state.config.system.start_minimized = c; sendSystemUpdate(); }});

  bindCheck('chk-share', (c) => { if (state.config) { state.config.system.share_community_live = c; sendSystemUpdate(); }});
  document.getElementById('inp-nick').addEventListener('change', (e) => {
    if (!state.config) return;
    state.config.system.community_nickname = (e.target.value.trim() || 'Usuario').slice(0, 24);
    sendSystemUpdate();
  });
  document.getElementById('inp-wallhaven').addEventListener('change', (e) => {
    ipc({ type: 'set_api_key', provider: 'wallhaven', key: e.target.value.trim() });
    e.target.value = '';
    window.__HYSPERWAL_TOAST('Chave do Wallhaven salva (cifrada)');
  });

  bindRange('rng-ui-wave', (v) => {
    uiWaveSpeed = v / 100;
    document.getElementById('val-ui-wave').textContent = `${uiWaveSpeed.toFixed(1)}x`;
    if (state.config) state.config.performance.ui_wave_speed = uiWaveSpeed;
  }, () => sendPerformanceUpdate());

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

  const ORIGIN_LABEL = { steam: 'Steam', wallhaven: 'Wallhaven', community: 'Comunidade', hysperwal: 'HySper Wal' };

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

  function closeWallpaperViewer() {
    wallpaperViewer.classList.add('hidden');
    wallpaperViewer.setAttribute('aria-hidden', 'true');
    viewerMedia.replaceChildren();
    viewerItemId = null;
    const trigger = viewerTrigger;
    viewerTrigger = null;
    if (trigger && trigger.isConnected) trigger.focus();
  }

  function syncWallpaperViewer() {
    if (!viewerItemId || !state.config) return;
    const item = state.config.items.find((entry) => entry.id === viewerItemId);
    if (!item) {
      closeWallpaperViewer();
      return;
    }
    document.getElementById('viewer-favorite').textContent = item.favorite ? '★ Favoritado' : '☆ Favoritar';
    document.getElementById('viewer-apply').textContent =
      item.id === state.config.active_wallpaper_id ? 'Wallpaper em uso' : 'Usar como wallpaper';
    document.getElementById('viewer-stage-kind').textContent =
      item.id === state.config.active_wallpaper_id ? 'ATIVO' : kindLabel(item.kind).toUpperCase();
  }

  function openWallpaperViewer(item, trigger) {
    viewerItemId = item.id;
    viewerTrigger = trigger;
    document.getElementById('viewer-title').textContent = item.title;
    document.getElementById('viewer-kind').textContent = `${kindLabel(item.kind)} / PRÉVIA`;
    document.getElementById('viewer-meta').textContent =
      `${formatBytes(item.file_size_bytes)}${ORIGIN_LABEL[item.origin] ? ` · ${ORIGIN_LABEL[item.origin]}` : ''}`;
    document.getElementById('viewer-stage-title').textContent = `HYSPERWAL / ${item.title}`.toUpperCase();
    const windowsButton = document.getElementById('viewer-windows');
    const revealButton = document.getElementById('viewer-reveal');
    windowsButton.classList.toggle('hidden', item.kind !== 'image');
    revealButton.classList.toggle('hidden', !!item.builtin);
    viewerMedia.replaceChildren();

    if (item.kind === 'shader') {
      const shader = document.createElement('div');
      shader.className = `wp-shader-thumb ${item.source}`;
      viewerMedia.appendChild(shader);
    } else if (item.kind === 'image' || item.kind === 'animated_image') {
      const image = document.createElement('img');
      image.src = mediaUrlForItem(item);
      image.alt = item.title;
      image.decoding = 'async';
      viewerMedia.appendChild(image);
    } else if (item.kind === 'video') {
      const video = document.createElement('video');
      video.src = mediaUrlForItem(item);
      video.muted = true;
      video.loop = true;
      video.autoplay = true;
      video.controls = true;
      video.playsInline = true;
      viewerMedia.appendChild(video);
    } else {
      const preview = document.createElement('div');
      preview.className = 'viewer-html-preview';
      preview.innerHTML = '<strong>Wallpaper interativo</strong><span>Ative para visualizar no desktop.</span>';
      viewerMedia.appendChild(preview);
    }

    syncWallpaperViewer();
    wallpaperViewer.classList.remove('hidden');
    wallpaperViewer.setAttribute('aria-hidden', 'false');
    document.getElementById('viewer-close').focus();
  }

  function renderGallery() {
    const grid = document.getElementById('wallpaper-grid');
    if (!state.config) return;
    const activeId = state.config.active_wallpaper_id;
    let items = state.config.items.filter((it) => currentFilter === 'all' || it.kind === currentFilter);
    if (currentFilter === 'fav') items = state.config.items.filter((it) => it.favorite);
    if (currentFilter === 'hist') items = state.config.items.filter((it) => !it.builtin && it.origin && it.origin !== 'local').sort((a, b) => b.added_at - a.added_at);

    grid.innerHTML = '';
    for (const item of items) {
      const card = document.createElement('div');
      card.className = `wp-card${item.id === activeId ? ' active' : ''}`;
      card.onclick = () => ipc({ type: 'select_wallpaper', id: item.id });

      const thumb = document.createElement('div');
      thumb.className = 'wp-thumb';

      if (item.kind === 'shader') {
        const sh = document.createElement('div');
        sh.className = `wp-shader-thumb ${item.source}`;
        thumb.appendChild(sh);
      } else if (item.kind === 'image' || item.kind === 'animated_image') {
        const img = document.createElement('img');
        img.loading = 'lazy';
        img.src = mediaUrlForItem(item);
        thumb.appendChild(img);
      } else if (item.kind === 'video') {
        const vid = document.createElement('video');
        vid.src = mediaUrlForItem(item);
        vid.muted = true;
        vid.loop = true;
        vid.playsInline = true;
        vid.preload = 'metadata';
        card.addEventListener('mouseenter', () => vid.play().catch(() => {}));
        card.addEventListener('mouseleave', () => { vid.pause(); });
        thumb.appendChild(vid);
      } else {
        const sh = document.createElement('div');
        sh.className = 'wp-shader-thumb aurora_dark';
        thumb.appendChild(sh);
      }

      const previewButton = document.createElement('button');
      previewButton.className = 'wp-open-preview';
      previewButton.type = 'button';
      previewButton.setAttribute('aria-label', `Abrir prévia de ${item.title}`);
      previewButton.innerHTML = '<svg viewBox="0 0 20 20"><path d="M2.5 10s2.7-5 7.5-5 7.5 5 7.5 5-2.7 5-7.5 5-7.5-5-7.5-5Z"/><circle cx="10" cy="10" r="2.2"/></svg><span>Prévia</span>';
      previewButton.onclick = (event) => {
        event.stopPropagation();
        openWallpaperViewer(item, previewButton);
      };
      thumb.appendChild(previewButton);

      const badges = document.createElement('div');
      badges.className = 'wp-badges';
      badges.innerHTML = `<span class="wp-type-pill">${kindLabel(item.kind)}</span>${
        item.id === activeId ? '<span class="wp-active-pill">Ativo</span>'
          : (item.shared ? '<span class="wp-share-pill">Compartilhado</span>' : '')
      }`;
      thumb.appendChild(badges);

      const footer = document.createElement('div');
      footer.className = 'wp-footer';
      footer.innerHTML = `
        <div class="wp-meta">
          <div class="wp-title" title="${escapeHtml(item.title)}">${escapeHtml(item.title)}</div>
          <div class="wp-sub">${formatBytes(item.file_size_bytes)}${ORIGIN_LABEL[item.origin] ? ' • ' + ORIGIN_LABEL[item.origin] : ''}</div>
        </div>
      `;

      if (!item.builtin) {
        const actions = document.createElement('div');
        actions.className = 'wp-actions';

        const btnLoc = document.createElement('button');
        btnLoc.className = 'icon-mini-btn';
        btnLoc.title = 'Abrir pasta do arquivo';
        btnLoc.innerHTML = '↗';
        btnLoc.onclick = (ev) => {
          ev.stopPropagation();
          ipc({ type: 'reveal_file', id: item.id });
        };

        const btnDel = document.createElement('button');
        btnDel.className = 'icon-mini-btn danger';
        btnDel.title = 'Remover da biblioteca';
        btnDel.innerHTML = '×';
        btnDel.onclick = (ev) => {
          ev.stopPropagation();
          ipc({ type: 'remove_wallpaper', id: item.id });
        };

        const btnFav = document.createElement('button');
        btnFav.className = `icon-mini-btn${item.favorite ? ' on' : ''}`;
        btnFav.title = item.favorite ? 'Remover dos favoritos' : 'Favoritar';
        btnFav.innerHTML = item.favorite ? '★' : '☆';
        btnFav.onclick = (ev) => { ev.stopPropagation(); ipc({ type: 'toggle_favorite', id: item.id }); };
        actions.appendChild(btnFav);
        if (item.kind === 'image') {
          const btnWin = document.createElement('button');
          btnWin.className = 'icon-mini-btn';
          btnWin.title = 'Definir como papel de parede do Windows (estático)';
          btnWin.innerHTML = '🖼';
          btnWin.onclick = (ev) => { ev.stopPropagation(); ipc({ type: 'set_windows_wallpaper', id: item.id }); };
          actions.appendChild(btnWin);
        }
        if (item.kind !== 'html') {
          const btnShare = document.createElement('button');
          btnShare.className = `icon-mini-btn${item.shared ? ' on' : ''}`;
          btnShare.title = item.shared ? 'Deixar de compartilhar' : 'Compartilhar com a comunidade (quando online)';
          btnShare.innerHTML = '⇪';
          btnShare.onclick = (ev) => {
            ev.stopPropagation();
            ipc({ type: 'set_shared', id: item.id, shared: !item.shared });
          };
          actions.appendChild(btnShare);
        }
        actions.appendChild(btnLoc);
        actions.appendChild(btnDel);
        footer.appendChild(actions);
      }

      card.appendChild(thumb);
      card.appendChild(footer);
      grid.appendChild(card);
    }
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
    document.getElementById('rng-ui-wave').value = Math.round(uiWaveSpeed * 100);
    document.getElementById('val-ui-wave').textContent = `${uiWaveSpeed.toFixed(1)}x`;

    renderAuto();
    const nick = document.getElementById('inp-nick');
    if (document.activeElement !== nick) nick.value = cfg.system.community_nickname || '';
    const pk = document.getElementById('inp-wallhaven');
    pk.placeholder = cfg.system.wallhaven_api_key ? '•••••• chave salva (cole outra para trocar)' : 'Cole sua chave';
    document.getElementById('chk-share').checked = cfg.system.share_community_live;
    renderCommunityCard();

    // Sistema
    document.getElementById('chk-autostart').checked = cfg.system.start_with_windows;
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
    const el = document.getElementById('toast');
    el.textContent = msg;
    el.classList.remove('hidden');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add('hidden'), 3200);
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
  const lib = { src: 'wallhaven', query: '', page: 1, requestId: 0, steam: [], loaded: false, seen: new Set(), busy: false, end: false };
  const libGrid = document.getElementById('lib-grid');
  const libNotice = document.getElementById('lib-notice');
  const libMore = document.getElementById('lib-more');
  const searchForm = document.getElementById('lib-search-form');
  const queryInput = document.getElementById('lib-query');
  const communityCard = document.getElementById('community-card');
  const steamAll = document.getElementById('steam-import-all');
  const categoryFilter = document.getElementById('f-cat');
  const wallhavenCategories = Array.from(categoryFilter.options, (option) => option.cloneNode(true));
  const hysperwalCategories = ['Anime', 'Natureza', 'Jogos', 'Abstrato', 'Minimalista', 'Espaço', 'Cidade', 'Carros', 'Outros'];
  const dlButtons = {};

  const safeName = (s) => String(s).replace(/[^A-Za-z0-9_-]/g, '_').slice(0, 60);
  const safeCommunity = (s) => String(s).replace(/[^A-Za-z0-9]/g, '_').slice(0, 48);
  const inLibrary = (id) => !!(state.config && state.config.items.some((i) => i.id === id));

  function showNotice(text, isErr) {
    libNotice.textContent = text;
    libNotice.classList.toggle('err', !!isErr);
    libNotice.classList.remove('hidden');
  }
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
    if (lib.src === 'wallhaven') {
      if (page === 1) { lib.seen = new Set(); lib.end = false; }
      lib.busy = true;
      showNotice(page === 1 ? 'Carregando...' : 'Carregando mais...');
      libMore.classList.add('hidden');
      ipc({
        type: 'online_search', provider: lib.src, query: lib.query, page,
        sort: document.getElementById('f-sort').value, res: document.getElementById('f-res').value,
        ratio: document.getElementById('f-ratio').value, category: document.getElementById('f-cat').value,
      });
    } else if (lib.src === 'hysperwal') {
      if (page === 1) { lib.seen = new Set(); lib.end = false; }
      lib.busy = true;
      showNotice(page === 1 ? 'Buscando na biblioteca HySper Wal...' : 'Carregando mais wallpapers...');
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
    searchForm.classList.toggle('hidden', src === 'steam' || src === 'community');
    communityCard.classList.toggle('hidden', src !== 'community');
    steamAll.classList.toggle('hidden', src !== 'steam');
    queryInput.placeholder = 'Buscar imagens (ex: cyberpunk, floresta)...';
    const showFilters = src === 'wallhaven' || src === 'hysperwal';
    document.getElementById('lib-filters').classList.toggle('hidden', !showFilters);
    document.getElementById('f-sort').classList.toggle('hidden', src === 'hysperwal');
    categoryFilter.replaceChildren(...(src === 'hysperwal'
      ? [new Option('Categoria: todas', ''), ...hysperwalCategories.map((name) => new Option(name, name))]
      : wallhavenCategories.map((option) => option.cloneNode(true))));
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
    if (b) selectSource(b.dataset.src);
  });
  searchForm.addEventListener('submit', (e) => {
    e.preventDefault();
    lib.query = queryInput.value.trim();
    libGrid.innerHTML = '';
    loadLib(1);
  });
  libMore.onclick = () => loadLib(lib.page + 1);
  ['f-sort', 'f-res', 'f-ratio', 'f-cat'].forEach((id) => document.getElementById(id).addEventListener('change', () => {
    libGrid.innerHTML = '';
    loadLib(1);
  }));
  // Rolagem infinita: carrega a proxima pagina quando o botao "Carregar mais" aparece na tela.
  try {
    new IntersectionObserver((en) => {
      if (en[0].isIntersecting && !lib.busy && !lib.end && lib.src === 'wallhaven' && lib.loaded) loadLib(lib.page + 1);
    }, { rootMargin: '400px' }).observe(libMore);
  } catch (_) {}

  window.__HYSPERWAL_ONLINE_RESULTS = (p) => {
    if (p.provider !== lib.src || p.query !== lib.query || p.page !== lib.page) return; // resposta atrasada
    if (p.provider === 'hysperwal' && p.request_id !== lib.requestId) return;
    lib.busy = false;
    if (!p.ok) {
      const retry = p.provider === 'hysperwal' ? ' Clique em Buscar para tentar novamente.' : '';
      showNotice((p.error || 'Falha ao buscar.') + retry, true);
      return;
    }
    hideNotice();
    if (p.items.length === 0 && p.page === 1) {
      showNotice(p.has_more ? 'Nenhum resultado nesta página. Carregue mais para continuar.' : 'Nada encontrado para essa busca.');
    }
    const fresh = p.items.filter((e) => !lib.seen.has(e.id) && lib.seen.add(e.id));
    addOnlineCards(p.provider, fresh);
    lib.end = p.provider === 'hysperwal' ? !p.has_more : p.items.length === 0;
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
    if (lib.src !== 'steam') return;
    lib.steam = list;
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
  document.getElementById('btn-community-refresh').onclick = () => { libGrid.innerHTML = ''; loadLib(1); };
  document.getElementById('community-connect-form').addEventListener('submit', (e) => {
    e.preventDefault();
    const v = document.getElementById('community-ip').value.trim();
    if (!/^[A-Za-z0-9.\-]+:\d{2,5}$/.test(v)) { window.__HYSPERWAL_TOAST('Use o formato IP:porta'); return; }
    libGrid.innerHTML = '';
    showNotice('Conectando...');
    ipc({ type: 'community_connect', addr: v });
  });
  window.__HYSPERWAL_COMMUNITY = (peers) => {
    if (lib.src !== 'community') return;
    libGrid.innerHTML = '';
    const online = peers.filter((p) => !p.error);
    if (!peers.length) {
      showNotice('Ninguém online na sua rede agora. Peça para um amigo ligar o compartilhamento (aba Sistema) ou conecte por IP:porta.');
      return;
    }
    const total = online.reduce((n, p) => n + p.items.length, 0);
    showNotice(`${online.length} pessoa(s) online • ${total} wallpaper(s) disponíveis`);
    for (const p of peers) {
      const title = document.createElement('div');
      title.className = 'peer-title';
      title.innerHTML = `👤 ${escapeHtml(p.nick)} <small>${escapeHtml(p.addr)}${p.error ? ' • offline' : ''}</small>`;
      libGrid.appendChild(title);
      for (const it of p.items) {
        const have = inLibrary(`community_${safeCommunity(it.id)}`);
        libGrid.appendChild(makeLibCard({
          thumb: it.kind === 'image' ? `http://${p.addr}/c/file/${encodeURIComponent(it.id)}` : '',
          title: it.title, info: `${formatBytes(it.size)} • ${p.nick}`, video: it.kind === 'video',
          btn: have ? 'Na biblioteca ✓' : 'Baixar', disabled: have, key: it.id,
          onClick: () => ipc({ type: 'community_download', addr: p.addr, nick: p.nick, item: it }),
        }));
      }
    }
  };

  window.__HYSPERWAL_STATE = (payload) => {
    state = payload;
    renderGallery();
    renderPreviewBox();
    syncWallpaperViewer();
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
