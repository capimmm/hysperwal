pub fn shader_wallpaper_html(shader_name: &str, max_fps: u32, speed: f32, brightness: f32, contrast: f32, saturate: f32, blur_px: f32) -> String {
    let variant = match shader_name {
        "liquid_emerald" => 1,
        "aurora_dark" => 2,
        _ => 0,
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="pt-BR">
<head>
<meta charset="UTF-8">
<style>
  html, body {{ margin:0; padding:0; width:100vw; height:100vh; overflow:hidden; background:#050505; }}
  canvas {{ display:block; width:100vw; height:100vh; }}
</style>
</head>
<body>
<canvas id="c"></canvas>
<script>
const c = document.getElementById('c');
const gl = c.getContext('webgl', {{ antialias: false, alpha: false, powerPreference: 'low-power' }});
let paused = false;
let maxFps = {max_fps};
let speed = {speed};
let variant = {variant};
let rafId = null;
let lastFrame = 0;
let simTime = 0;
let lastNow = performance.now();

function applyVisual(v) {{
  if (typeof v.speed === 'number') speed = v.speed;
  const b = v.brightness ?? 100, ct = v.contrast ?? 100, s = v.saturate ?? 100, bl = v.blur ?? 0;
  // Um "filter" neutro ainda obriga o Chromium a fazer uma passada extra em tela cheia.
  c.style.filter = (b === 100 && ct === 100 && s === 100 && bl === 0)
    ? 'none'
    : `brightness(${{b}}%) contrast(${{ct}}%) saturate(${{s}}%) blur(${{bl}}px)`;
}}
applyVisual({{ brightness: {brightness}, contrast: {contrast}, saturate: {saturate}, blur: {blur_px}, speed }});

window.__HYSPERWAL_SET_PAUSED = (p) => {{
  paused = !!p;
  if (!paused) {{
    lastNow = performance.now();
    if (!rafId) rafId = requestAnimationFrame(loop);
  }} else if (rafId) {{
    cancelAnimationFrame(rafId);
    rafId = null;
  }}
}};
window.__HYSPERWAL_SET_FPS = (f) => {{ maxFps = f | 0; }};
window.__HYSPERWAL_SET_VISUAL = applyVisual;

if (gl) {{
  const vs = `attribute vec2 p; void main(){{ gl_Position = vec4(p,0.,1.); }}`;
  const fs = `
    precision highp float;
    uniform vec2 tela;
    uniform float t;
    uniform int variant;

    float hash(vec2 p){{ return fract(sin(dot(p, vec2(127.1,311.7))) * 43758.5453); }}
    float ruido(vec2 p){{
      vec2 i = floor(p), f = fract(p);
      f = f*f*(3.-2.*f);
      return mix(mix(hash(i), hash(i+vec2(1,0)), f.x),
                 mix(hash(i+vec2(0,1)), hash(i+vec2(1,1)), f.x), f.y);
    }}

    void main(){{
      vec2 uv = gl_FragCoord.xy / tela;
      float a = ruido(uv*vec2(1.8,2.2) + vec2(t*.55, t*.22));
      float b = ruido(uv*vec2(2.6,3.0) - vec2(t*.42, -t*.30) + a);
      float y = uv.y + .13 + (a-.5)*.50 + (b-.5)*.36
              + sin(uv.x*4.0 + t*1.30)*.085
              + sin(uv.x*7.0 - t*0.90)*.040;

      vec3 col;
      if (variant == 1) {{
        vec3 c0 = vec3(0.03, 0.08, 0.05);
        vec3 c1 = vec3(0.11, 0.28, 0.16);
        vec3 c2 = vec3(0.32, 0.56, 0.36);
        vec3 c3 = vec3(0.76, 0.88, 0.72);
        col = mix(c0, c1, smoothstep(.08, .42, y));
        col = mix(col, c2, smoothstep(.38, .68, y));
        col = mix(col, c3, smoothstep(.66, 1.02, y));
      }} else if (variant == 2) {{
        float w2 = sin(uv.x*3.2 - t*.8 + a*2.1)*.12;
        vec3 c0 = vec3(0.02, 0.02, 0.03);
        vec3 c1 = vec3(0.10, 0.13, 0.19);
        vec3 c2 = vec3(0.28, 0.34, 0.42);
        vec3 c3 = vec3(0.84, 0.88, 0.92);
        col = mix(c0, c1, smoothstep(.06, .45, y + w2));
        col = mix(col, c2, smoothstep(.42, .75, y - w2));
        col = mix(col, c3, smoothstep(.72, 1.04, y));
      }} else {{
        float g = mix(.015, .20, smoothstep(.08, .42, y));
        g = mix(g, .50, smoothstep(.38, .68, y));
        g = mix(g, .94, smoothstep(.66, 1.02, y));
        col = vec3(g);
      }}
      col += (hash(gl_FragCoord.xy) - .5) / 128.;
      gl_FragColor = vec4(col, 1.);
    }}`;

  const compile = (type, src) => {{
    const s = gl.createShader(type);
    gl.shaderSource(s, src);
    gl.compileShader(s);
    return s;
  }};
  const prog = gl.createProgram();
  gl.attachShader(prog, compile(gl.VERTEX_SHADER, vs));
  gl.attachShader(prog, compile(gl.FRAGMENT_SHADER, fs));
  gl.linkProgram(prog);
  gl.useProgram(prog);

  gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1,-1, 3,-1, -1,3]), gl.STATIC_DRAW);
  const p = gl.getAttribLocation(prog, 'p');
  gl.enableVertexAttribArray(p);
  gl.vertexAttribPointer(p, 2, gl.FLOAT, false, 0, 0);

  const uTela = gl.getUniformLocation(prog, 'tela');
  const uT = gl.getUniformLocation(prog, 't');
  const uVar = gl.getUniformLocation(prog, 'variant');

  function loop(now) {{
    if (paused) {{ rafId = null; return; }}
    rafId = requestAnimationFrame(loop);

    const minDelta = maxFps > 0 ? (1000 / maxFps) : 0;
    if (minDelta > 0 && (now - lastFrame) < (minDelta - 1.5)) return;

    const dt = Math.min(0.1, (now - lastNow) / 1000);
    lastNow = now;
    lastFrame = now;
    simTime += dt * speed;

    const d = Math.min(window.devicePixelRatio || 1, 1.5);
    const w = Math.max(1, Math.round(c.clientWidth * d));
    const h = Math.max(1, Math.round(c.clientHeight * d));
    if (c.width !== w || c.height !== h) {{
      c.width = w; c.height = h;
      gl.viewport(0, 0, w, h);
    }}
    gl.uniform2f(uTela, w, h);
    gl.uniform1f(uT, simTime);
    gl.uniform1i(uVar, variant);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }}
  rafId = requestAnimationFrame(loop);
}}
</script>
</body>
</html>"#
    )
}

pub fn video_wallpaper_html(
    media_url: &str,
    fit_mode: &str,
    speed: f32,
    volume: u8,
    muted_flag: bool,
    preload_blob: bool,
    brightness: f32,
    contrast: f32,
    saturate: f32,
    blur_px: f32,
) -> String {
    let muted = muted_flag || volume == 0;
    let vol_norm = (volume as f32 / 100.0).clamp(0.0, 1.0);
    let obj_fit = match fit_mode {
        "contain" => "contain",
        "fill" => "fill",
        "center" => "none",
        _ => "cover",
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="pt-BR">
<head>
<meta charset="UTF-8">
<style>
  html, body {{
    margin:0; padding:0; width:100vw; height:100vh;
    overflow:hidden; background:#000;
  }}
  video {{
    width:100vw; height:100vh;
    object-fit:{obj_fit};
    display:block;
    background:#000;
  }}
  #err {{
    position:fixed; left:0; right:0; bottom:18px; text-align:center; display:none;
    font:600 14px 'Segoe UI',sans-serif; color:#fff; text-shadow:0 1px 6px #000;
  }}
</style>
</head>
<body>
<video id="v" loop playsinline disablepictureinpicture disableremoteplayback preload="auto"></video>
<div id="err">Este video nao pode ser reproduzido (codec/formato nao suportado pelo WebView2). Use MP4 H.264 ou WebM.</div>
<script>
const v = document.getElementById('v');
let paused = false;
v.playbackRate = {speed};
v.volume = {vol_norm};
v.muted = {muted};

window.__fit = '{fit_mode}';
function fitNow() {{
  const map = {{ cover:'cover', contain:'contain', fill:'fill', center:'none' }};
  let f = map[window.__fit] || 'cover';
  if (window.__fit === 'auto') {{
    const sa = (v.videoWidth || 16) / (v.videoHeight || 9), ca = innerWidth / innerHeight;
    f = Math.max(sa / ca, ca / sa) <= 1.28 ? 'cover' : 'contain';
  }}
  v.style.objectFit = f;
}}
v.addEventListener('loadedmetadata', fitNow);
addEventListener('resize', fitNow);
function applyVisual(cfg) {{
  if (cfg.fit) {{
    window.__fit = cfg.fit;
    fitNow();
  }}
  if (typeof cfg.speed === 'number') v.playbackRate = cfg.speed;
  if (typeof cfg.volume === 'number') v.volume = Math.max(0, Math.min(1, cfg.volume / 100));
  if (typeof cfg.volume === 'number' || typeof cfg.muted === 'boolean') {{
    const vol = (typeof cfg.volume === 'number') ? cfg.volume : v.volume * 100;
    v.muted = (cfg.muted === true) || vol === 0;
  }}
  const b = cfg.brightness ?? 100, ct = cfg.contrast ?? 100, s = cfg.saturate ?? 100, bl = cfg.blur ?? 0;
  // Filtro neutro = "none": evita uma passada extra de GPU em cada quadro do video.
  v.style.filter = (b === 100 && ct === 100 && s === 100 && bl === 0)
    ? 'none'
    : `brightness(${{b}}%) contrast(${{ct}}%) saturate(${{s}}%) blur(${{bl}}px)`;
}}
applyVisual({{ brightness: {brightness}, contrast: {contrast}, saturate: {saturate}, blur: {blur_px} }});

window.__HYSPERWAL_SET_PAUSED = (p) => {{
  paused = !!p;
  if (paused) {{
    if (!v.paused) v.pause();
  }} else {{
    v.play().catch(() => {{}});
  }}
}};
window.__HYSPERWAL_SET_FPS = (_f) => {{}};
window.__HYSPERWAL_SET_VISUAL = applyVisual;

v.addEventListener('error', () => {{ document.getElementById('err').style.display = 'block'; }});

function start() {{
  v.play().catch(() => {{
    v.muted = true;
    v.play().catch(() => {{}});
  }});
}}

async function boot() {{
  const url = "{media_url}";
  if ({preload_blob}) {{
    // Carrega o arquivo inteiro na memoria: o loop fica sem engasgo e sem pedidos HTTP.
    try {{
      const r = await fetch(url);
      const blob = await r.blob();
      v.src = URL.createObjectURL(blob);
      start();
      return;
    }} catch (e) {{}}
  }}
  v.src = url;
  start();
}}
boot();
</script>
</body>
</html>"#
    )
}

/// Pagina simples para imagens/GIFs quando os widgets estao ligados.
pub fn image_wallpaper_html(media_url: &str, fit: &str) -> String {
    let _ = fit;
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><style>html,body{{margin:0;height:100%;background:#000;overflow:hidden}}img{{position:fixed;left:0;top:0;width:100%;height:100%;object-position:center;display:block}}#bg{{object-fit:cover;filter:blur(40px) brightness(.55);transform:scale(1.15);display:none}}</style></head><body><img id="bg" src="{media_url}" decoding="async"><img id="i" src="{media_url}" decoding="async"><script>
var F='{fit}',B=null;
function fitNow(){{var i=document.getElementById('i'),g=document.getElementById('bg');var m={{cover:'cover',contain:'contain',fill:'fill',center:'none'}};var f=m[F]||'cover';g.style.display='none';
if(F==='auto'){{var sa=(i.naturalWidth||16)/(i.naturalHeight||9),ca=innerWidth/innerHeight;if(Math.max(sa/ca,ca/sa)<=1.28){{f='cover'}}else{{f='contain';g.style.display='block'}}}}
i.style.objectFit=f;}}
document.getElementById('i').addEventListener('load',fitNow);addEventListener('resize',fitNow);fitNow();
window.__HYSPERWAL_SET_VISUAL=function(o){{F=o.fit;fitNow();var i=document.getElementById('i');var n=(o.brightness==100&&o.contrast==100&&o.saturate==100&&!o.blur);i.style.filter=n?'none':'brightness('+o.brightness+'%) contrast('+o.contrast+'%) saturate('+o.saturate+'%) blur('+o.blur+'px)';}};</script></body></html>"#
    )
}
