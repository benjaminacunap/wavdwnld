"use strict";

/* ------------------------------------------------------------------ puente con Rust */
const T = window.__TAURI__ || crearSimulador();
const invoke = T.core.invoke;
const alEvento = T.event.listen;
const dialogo = {
  open: (o) => (T.dialog ? T.dialog.open(o) : invoke("plugin:dialog|open", { options: o })),
  ask: (msg, o) => (T.dialog ? T.dialog.ask(msg, o) : Promise.resolve(window.confirm(msg))),
};

/* ------------------------------------------------------------------ estado */
const estado = {
  ajustes: null,
  historial: [],
  items: [], // orden de la cola
  porId: new Map(),
  urls: new Set(),
};
let siguienteId = 1;
const nuevoId = () => `p${Date.now().toString(36)}${(siguienteId++).toString(36)}`;

const $ = (sel, raiz = document) => raiz.querySelector(sel);
const $$ = (sel, raiz = document) => [...raiz.querySelectorAll(sel)];

const TEXTO_ESTADO = {
  sondeando: "Leyendo el link…",
  buscando: "Buscando en SoundCloud…",
  sin_coincidencia: "Elige cuál es",
  repetida: "Ya está en la cola",
  lista: "Lista",
  en_cola: "En cola",
  descargando: "Descargando",
  convirtiendo: "Convirtiendo",
  etiquetando: "Guardando etiquetas",
  hecho: "Guardada",
  drm: "Tiene DRM: no se descarga",
  vista_previa: "Solo vista previa",
  en_vivo: "Transmisión en vivo",
  error: "No se pudo",
};
const EN_CURSO = new Set(["en_cola", "descargando", "convirtiendo", "etiquetando"]);
const BLOQUEADAS = new Set(["drm", "vista_previa", "en_vivo", "error", "repetida"]);
const ESPERANDO = new Set(["sondeando", "buscando"]);
let PUNTAJE_SEGURO = 0.62;

const ICONOS = {
  editar: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6"><path d="M10.5 2.5l3 3L6 13H3v-3z"/></svg>',
  quitar: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6"><path d="M4 4l8 8M12 4l-8 8"/></svg>',
  cancelar: '<svg viewBox="0 0 16 16" fill="currentColor"><rect x="4" y="4" width="8" height="8" rx="1.5"/></svg>',
  abrir: '<svg viewBox="0 0 16 16" fill="currentColor"><path d="M5 3.2v9.6L12.8 8z"/></svg>',
  carpeta: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M2 4.5h4l1.5 1.5H14v6.5H2z"/></svg>',
  reintentar: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6"><path d="M13 8a5 5 0 1 1-1.6-3.7M13 2.5v3h-3"/></svg>',
  escuchar: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M2.5 10V8a5.5 5.5 0 0 1 11 0v2"/><rect x="2" y="9.5" width="3" height="4.5" rx="1"/><rect x="11" y="9.5" width="3" height="4.5" rx="1"/></svg>',
  cambiar: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M3 5h9l-2.5-2.5M13 11H4l2.5 2.5"/></svg>',
  link: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5"><path d="M9 3h4v4M13 3L7.5 8.5M11 9.5V13H3V5h3.5"/></svg>',
};

/* ------------------------------------------------------------------ utilidades */
function aviso(texto, ms = 4200) {
  const el = $("#aviso");
  el.textContent = texto;
  el.hidden = false;
  clearTimeout(aviso.t);
  aviso.t = setTimeout(() => (el.hidden = true), ms);
}

function duracion(seg) {
  if (!seg && seg !== 0) return "";
  const s = Math.round(seg);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${r}` : `${m}:${r}`;
}

function reproducciones(n) {
  if (n == null) return "";
  if (n >= 1e6) return `${(n / 1e6).toLocaleString("es-CL", { maximumFractionDigits: 1 })} M reproducciones`;
  if (n >= 1e3) return `${(n / 1e3).toLocaleString("es-CL", { maximumFractionDigits: 1 })} mil reproducciones`;
  return `${n} reproducciones`;
}

/** Quita numeración y horas de una línea de tracklist («03. Artista - Tema»). */
function limpiarLinea(l) {
  let s = l.trim();
  for (let i = 0; i < 3; i++) {
    s = s
      .replace(/^\[?\d{1,2}:\d{2}(:\d{2})?\]?\s*[-–]?\s*/, "")
      .replace(/^\d{1,4}(\.|\)|\])\s*/, "")
      .replace(/^\d{1,4}\s+[-–]\s+/, "")
      .replace(/^[•*\->·]\s*/, "")
      .trim();
  }
  return s;
}

function sitio(clave) {
  const k = (clave || "").toLowerCase();
  if (k.includes("soundcloud")) return "SoundCloud";
  if (k.includes("youtube")) return "YouTube";
  if (k.includes("bandcamp")) return "Bandcamp";
  if (k.includes("mixcloud")) return "Mixcloud";
  return clave || "";
}

function extraerLinks(texto) {
  const encontrados = texto.match(/https?:\/\/[^\s"'<>]+/gi) || [];
  return [...new Set(encontrados.map((u) => u.replace(/[),.;]+$/, "")))];
}

/** Ejecuta tareas con un máximo de N a la vez. */
function crearFila(n) {
  let activas = 0;
  const pendientes = [];
  const siguiente = () => {
    while (activas < n && pendientes.length) {
      const { tarea, ok, mal } = pendientes.shift();
      activas++;
      tarea().then(ok, mal).finally(() => {
        activas--;
        siguiente();
      });
    }
  };
  return (tarea) => new Promise((ok, mal) => { pendientes.push({ tarea, ok, mal }); siguiente(); });
}
const filaSondeo = crearFila(4);

/* ------------------------------------------------------------------ la onda */
function semilla(texto) {
  let h = 2166136261;
  for (const c of texto) h = Math.imul(h ^ c.charCodeAt(0), 16777619);
  return () => {
    h = Math.imul(h ^ (h >>> 15), 2246822507);
    h = Math.imul(h ^ (h >>> 13), 3266489909);
    return ((h ^= h >>> 16) >>> 0) / 4294967296;
  };
}

function dibujarOnda(svg, clave, id) {
  const azar = semilla(clave);
  const barras = 96, ancho = 640, alto = 40, paso = ancho / barras, grosor = paso * 0.55;
  let rects = "";
  let previo = 0.5;
  for (let i = 0; i < barras; i++) {
    const t = i / (barras - 1);
    const envolvente = 0.35 + 0.65 * Math.sin(Math.PI * t) ** 0.7;
    previo = previo * 0.45 + azar() * 0.55;
    const h = Math.max(3, alto * envolvente * (0.25 + previo * 0.75));
    rects += `<rect x="${(i * paso).toFixed(1)}" y="${((alto - h) / 2).toFixed(1)}" width="${grosor.toFixed(1)}" height="${h.toFixed(1)}" rx="${(grosor / 2).toFixed(1)}"/>`;
  }
  svg.innerHTML =
    `<defs><clipPath id="corte-${id}" class="corte"><rect x="0" y="0" width="0" height="${alto}"/></clipPath></defs>` +
    `<g class="base">${rects}</g><g class="lleno" clip-path="url(#corte-${id})">${rects}</g>`;
}

function avanceTotal(it) {
  switch (it.estado) {
    case "descargando": return 0.04 + (it.avance ?? 0) * 0.84;
    case "convirtiendo": return 0.88 + (it.avance ?? 0) * 0.1;
    case "etiquetando": return 0.98;
    case "hecho": return 1;
    case "en_cola": return 0.02;
    default: return 0;
  }
}

/* ------------------------------------------------------------------ cola: render */
function crearElemento(it) {
  const el = $("#tpl-item").content.firstElementChild.cloneNode(true);
  el.dataset.id = it.id;
  dibujarOnda($(".item-onda", el), it.url || it.consulta || it.id, it.id);
  $(".editor", el).addEventListener("submit", (e) => {
    e.preventDefault();
    const f = new FormData(e.target);
    for (const k of ["titulo", "artista", "album", "anio", "genero"]) it.meta[k] = String(f.get(k) || "").trim();
    if (!it.meta.titulo) it.meta.titulo = "Sin título";
    if (!it.meta.artista) it.meta.artista = "Desconocido";
    e.target.hidden = true;
    render(it);
  });
  $('[data-accion="cancelar-edicion"]', el).addEventListener("click", () => ($(".editor", el).hidden = true));
  it.el = el;
  return el;
}

function boton(icono, titulo, accion) {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "icono";
  b.title = titulo;
  b.setAttribute("aria-label", titulo);
  b.innerHTML = ICONOS[icono];
  b.addEventListener("click", accion);
  return b;
}

function render(it) {
  const el = it.el;
  el.dataset.estado = it.estado;
  const img = $(".item-portada img", el);
  if (it.portada && img.getAttribute("src") !== it.portada) img.src = it.portada;
  img.onerror = () => img.removeAttribute("src");

  $(".item-titulo", el).textContent = it.meta?.titulo || it.url;
  let txt = TEXTO_ESTADO[it.estado] || "";
  if (it.estado === "descargando" && it.avance != null) txt += ` ${Math.round(it.avance * 100)} %`;
  $(".item-estado", el).textContent = txt;

  const sub = $(".item-sub", el);
  const partes = ESPERANDO.has(it.estado) || it.estado === "sin_coincidencia" || (it.estado === "repetida" && !it.sitio)
    ? [it.consulta || it.url]
    : [it.meta?.artista, duracion(it.duracion), sitio(it.sitio)];
  sub.replaceChildren(...partes.filter(Boolean).map((t) => {
    const span = document.createElement("span");
    span.textContent = t;
    return span;
  }));

  let msg = $(".item-mensaje", el);
  const mensaje = it.estado === "hecho" ? it.aviso || it.ruta : it.mensaje;
  if (mensaje && (BLOQUEADAS.has(it.estado) || it.estado === "hecho")) {
    if (!msg) {
      msg = document.createElement("p");
      msg.className = "item-mensaje";
      $(".item-cuerpo", el).appendChild(msg);
    }
    msg.textContent = mensaje;
  } else if (msg) msg.remove();

  $(".corte rect", el).setAttribute("width", String(640 * avanceTotal(it)));

  const coin = $(".coincidencia", el);
  coin.hidden = !(it.consulta && it.url && !ESPERANDO.has(it.estado));
  if (!coin.hidden) coin.textContent = `Buscaste «${it.consulta}»`;

  const acciones = $(".item-acciones", el);
  acciones.replaceChildren();
  if (it.url && !ESPERANDO.has(it.estado) && it.estado !== "hecho") {
    acciones.append(boton("escuchar", "Escuchar", () => escuchar(it.url, it.meta?.titulo, it.meta?.artista)));
  }
  if ((it.alternativas?.length || 0) > (it.url ? 1 : 0) && !EN_CURSO.has(it.estado) && it.estado !== "hecho" && !ESPERANDO.has(it.estado)) {
    acciones.append(boton("cambiar", it.url ? "Elegir otra versión" : "Elegir cuál es", () => alternarAlternativas(it)));
  }
  if (it.estado === "lista") {
    acciones.append(boton("editar", "Editar etiquetas", () => abrirEditor(it)));
  }
  if (EN_CURSO.has(it.estado)) {
    acciones.append(boton("cancelar", "Cancelar", () => invoke("cancelar", { id: it.id })));
  } else if (it.estado === "hecho") {
    acciones.append(
      boton("abrir", "Abrir", () => invoke("abrir", { ruta: it.ruta }).catch(aviso)),
      boton("carpeta", "Mostrar en la carpeta", () => invoke("mostrar_en_carpeta", { ruta: it.ruta }).catch(aviso)),
    );
  } else if (it.estado === "error") {
    acciones.append(boton("reintentar", "Reintentar", () => (it.url ? sondearItem(it) : buscarItem(it))));
  }
  if (!EN_CURSO.has(it.estado) && !ESPERANDO.has(it.estado)) {
    acciones.append(boton("quitar", "Quitar de la cola", () => quitar(it)));
  }
  resumen();
}

function abrirEditor(it) {
  const f = $(".editor", it.el);
  for (const k of ["titulo", "artista", "album", "anio", "genero"]) f.elements[k].value = it.meta[k] || "";
  f.hidden = false;
  f.elements.titulo.focus();
}

function quitar(it) {
  estado.items = estado.items.filter((x) => x !== it);
  estado.porId.delete(it.id);
  if (it.url) estado.urls.delete(it.url);
  if (estado.reproduciendo && estado.reproduciendo === it.url) cerrarReproductor();
  it.el.remove();
  limpiarGrupos();
  resumen();
}

function limpiarGrupos() {
  for (const g of $$(".grupo-playlist")) {
    const quedan = estado.items.some((x) => x.grupo === g.dataset.grupo);
    if (!quedan) g.remove();
  }
}

function resumen() {
  const n = (e) => estado.items.filter((x) => x.estado === e).length;
  const listas = n("lista");
  const curso = estado.items.filter((x) => EN_CURSO.has(x.estado)).length;
  const drm = n("drm");
  const hechas = n("hecho");
  const partes = [];
  if (listas) partes.push(`<strong>${listas}</strong> ${listas === 1 ? "lista" : "listas"} para descargar`);
  if (curso) partes.push(`<strong>${curso}</strong> en curso`);
  if (hechas) partes.push(`${hechas} ${hechas === 1 ? "guardada" : "guardadas"}`);
  if (drm) partes.push(`${drm} con DRM, que no se ${drm === 1 ? "descargará" : "descargarán"}`);
  const revisar = n("sin_coincidencia");
  if (revisar) partes.push(`${revisar} por elegir`);
  const buscando = n("buscando") + n("sondeando");
  if (buscando) partes.push(`${buscando} ${buscando === 1 ? "buscándose" : "buscándose"}`);
  const otras = n("error") + n("vista_previa") + n("en_vivo") + n("repetida");
  if (otras) partes.push(`${otras} con problemas`);
  $("#resumen").innerHTML = partes.join(", ") || "Nada en la cola";
  const btn = $("#btn-descargar");
  btn.disabled = !listas;
  btn.textContent = listas > 1 ? `Descargar ${listas}` : "Descargar";
  $("#btn-limpiar").disabled = !(hechas || drm || otras);
  const vacia = estado.items.length === 0;
  $("#cola-vacia").hidden = !vacia || !$("#resultados").hidden;
  $("#pie").hidden = vacia;
  $("#cuenta-cola").textContent = curso || listas ? String(curso + listas) : "";
}

/* ------------------------------------------------------------------ cola: lógica */
function agregarLinks(texto, despuesDe = null, grupo = null) {
  const links = extraerLinks(texto).filter((u) => !estado.urls.has(u));
  if (!links.length) {
    if (extraerLinks(texto).length) aviso("Esos links ya están en la cola.");
    else if (texto.trim()) aviso("No encontré links. Deben empezar con https://");
    return [];
  }
  const cola = $("#cola");
  let ancla = despuesDe;
  const nuevos = links.map((url) => {
    const it = { id: nuevoId(), url, estado: "sondeando", meta: { titulo: url }, grupo };
    estado.items.push(it);
    estado.porId.set(it.id, it);
    estado.urls.add(url);
    const el = crearElemento(it);
    if (ancla) ancla.after(el);
    else cola.append(el);
    ancla = ancla ? el : null;
    render(it);
    sondearItem(it);
    return it;
  });
  return nuevos;
}

function sondearItem(it) {
  it.estado = "sondeando";
  it.mensaje = null;
  render(it);
  filaSondeo(() => invoke("sondear", { url: it.url }))
    .then((r) => {
      if (!estado.porId.has(it.id)) return;
      if (r.tipo === "playlist") return expandirPlaylist(it, r);
      Object.assign(it, {
        estado: r.estado,
        meta: r.meta,
        portada: r.portada,
        duracion: r.duracion,
        sitio: r.sitio,
        mensaje: r.mensaje,
        urlFinal: r.url,
      });
      render(it);
    })
    .catch((e) => {
      it.estado = "error";
      it.mensaje = String(e);
      render(it);
    });
}

function expandirPlaylist(it, r) {
  const grupo = it.id;
  const cab = document.createElement("li");
  cab.className = "grupo-playlist";
  cab.dataset.grupo = grupo;
  const nombre = document.createElement("strong");
  nombre.textContent = r.titulo;
  const cuenta = document.createElement("span");
  cuenta.textContent = `${r.urls.length} ${r.urls.length === 1 ? "canción" : "canciones"}`;
  cab.append(nombre, cuenta);
  it.el.replaceWith(cab);
  estado.items = estado.items.filter((x) => x !== it);
  estado.porId.delete(it.id);
  if (!r.urls.length) {
    cuenta.textContent = "No encontré canciones en esta playlist";
    return;
  }
  agregarLinks(r.urls.join("\n"), cab, grupo);
}

function ajustesSalida() {
  return { ...estado.ajustes.salida };
}

function descargarTodo() {
  const pendientes = estado.items.filter((x) => x.estado === "lista");
  for (const it of pendientes) {
    it.estado = "en_cola";
    it.avance = 0;
    $(".editor", it.el).hidden = true;
    render(it);
    const trabajo = {
      id: it.id,
      url: it.urlFinal || it.url,
      meta: it.meta,
      portada: it.portada || null,
      duracion: it.duracion ?? null,
      salida: ajustesSalida(),
      carpeta: estado.ajustes.carpeta,
    };
    invoke("descargar", { trabajo })
      .then((res) => {
        it.estado = "hecho";
        it.ruta = res.ruta;
        it.aviso = res.aviso;
        render(it);
      })
      .catch((f) => {
        if (f && f.mensaje === "Cancelada") {
          it.estado = "lista";
        } else {
          it.estado = f && f.estado === "drm" ? "drm" : "error";
          it.mensaje = (f && f.mensaje) || String(f);
        }
        it.avance = null;
        render(it);
      });
  }
}


/* ------------------------------------------------------------------ escuchar antes de bajar
   Usa el reproductor oficial de SoundCloud (o de YouTube): se escucha por streaming,
   tal como en el sitio, sin descargar nada. */
function urlReproductor(url) {
  const u = url.toLowerCase();
  if (u.includes("soundcloud.com")) {
    const q = new URLSearchParams({
      url, auto_play: "true", visual: "false", hide_related: "true", show_comments: "false",
      show_reposts: "false", show_teaser: "false", color: "#f0174f",
    });
    return { src: `https://w.soundcloud.com/player/?${q}`, alto: 166 };
  }
  const yt = url.match(/(?:youtu\.be\/|v=|\/shorts\/|\/embed\/)([\w-]{11})/);
  if (yt) return { src: `https://www.youtube-nocookie.com/embed/${yt[1]}?autoplay=1&rel=0`, alto: 200 };
  return null;
}

function escuchar(url, titulo, artista) {
  const r = urlReproductor(url);
  if (!r) {
    invoke("abrir_link", { url }).catch(aviso);
    return;
  }
  const marco = $("#reproductor-marco");
  const f = document.createElement("iframe");
  f.src = r.src;
  f.height = r.alto;
  f.allow = "autoplay; encrypted-media";
  f.title = "Reproductor";
  marco.replaceChildren(f);
  $("#reproductor-titulo").textContent = [artista, titulo].filter(Boolean).join(" — ") || url;
  $("#reproductor").hidden = false;
  estado.reproduciendo = url;
}

function cerrarReproductor() {
  $("#reproductor-marco").replaceChildren(); // quitar el iframe detiene el audio
  $("#reproductor").hidden = true;
  estado.reproduciendo = null;
}

/* ------------------------------------------------------------------ búsqueda */
function filaResultado(r, alAgregar, textoBoton = "Agregar") {
  const li = document.createElement("li");
  li.className = "resultado";
  const portada = document.createElement("div");
  portada.className = "item-portada";
  if (r.portada) {
    const img = document.createElement("img");
    img.loading = "lazy";
    img.alt = "";
    img.src = r.portada;
    img.onerror = () => img.remove();
    portada.append(img);
  }
  const cuerpo = document.createElement("div");
  cuerpo.className = "item-cuerpo";
  const t = document.createElement("p");
  t.className = "item-titulo";
  t.textContent = r.titulo;
  const sub = document.createElement("p");
  sub.className = "item-sub";
  for (const x of [r.artista, duracion(r.duracion), reproducciones(r.reproducciones)].filter(Boolean)) {
    const span = document.createElement("span");
    span.textContent = x;
    sub.append(span);
  }
  cuerpo.append(t, sub);
  const acc = document.createElement("div");
  acc.className = "item-acciones";
  const b = document.createElement("button");
  b.type = "button";
  b.className = "boton boton-mini";
  const yaEsta = estado.urls.has(r.url);
  b.textContent = yaEsta ? "En la cola" : textoBoton;
  b.disabled = yaEsta;
  b.addEventListener("click", () => {
    if (alAgregar(r) !== false) {
      b.textContent = "En la cola";
      b.disabled = true;
    }
  });
  acc.append(boton("escuchar", "Escuchar", () => escuchar(r.url, r.titulo, r.artista)), b);
  li.append(portada, cuerpo, acc);
  return li;
}

let busquedaActual = 0;
async function buscarInteractivo(consulta) {
  const n = ++busquedaActual;
  const panel = $("#resultados");
  const lista = $("#resultados-lista");
  panel.hidden = false;
  resumen();
  panel.dataset.cargando = "si";
  $("#resultados-titulo").textContent = `Buscando «${consulta}» en SoundCloud…`;
  lista.replaceChildren();
  try {
    const res = await invoke("buscar", { consulta, cuantos: 15 });
    if (n !== busquedaActual) return;
    $("#resultados-titulo").textContent = res.length
      ? `Resultados para «${consulta}»`
      : `SoundCloud no encontró nada para «${consulta}». Prueba con otras palabras.`;
    for (const r of res) {
      lista.append(filaResultado(r, (x) => {
        const nuevos = agregarLinks(x.url);
        return nuevos.length > 0;
      }));
    }
  } catch (e) {
    if (n === busquedaActual) $("#resultados-titulo").textContent = `No se pudo buscar: ${e}`;
  } finally {
    if (n === busquedaActual) delete panel.dataset.cargando;
  }
}

/* Lista de canciones: cada línea se busca y se elige la mejor coincidencia. */
function agregarLista(lineas) {
  const consultas = [...new Set(lineas.map(limpiarLinea).filter((l) => l.length > 1))];
  if (consultas.length > 300) aviso("Son muchas: agrego las primeras 300.");
  const cola = $("#cola");
  for (const consulta of consultas.slice(0, 300)) {
    const it = { id: nuevoId(), url: null, consulta, estado: "buscando", meta: { titulo: consulta } };
    estado.items.push(it);
    estado.porId.set(it.id, it);
    cola.append(crearElemento(it));
    render(it);
    buscarItem(it);
  }
}

function buscarItem(it) {
  it.estado = "buscando";
  it.mensaje = null;
  render(it);
  filaSondeo(() => invoke("buscar", { consulta: it.consulta, cuantos: 8 }))
    .then((res) => {
      if (!estado.porId.has(it.id)) return;
      it.alternativas = res;
      let mejor = null;
      for (const r of res) if (!mejor || r.puntaje > mejor.puntaje + 1e-9) mejor = r;
      if (mejor && mejor.puntaje >= PUNTAJE_SEGURO) {
        if (estado.urls.has(mejor.url)) {
          it.estado = "repetida";
          it.mensaje = "Esta canción ya estaba en la cola.";
          render(it);
          return;
        }
        usarUrl(it, mejor);
      } else {
        it.estado = "sin_coincidencia";
        it.mensaje = res.length
          ? "No encontré una coincidencia clara. Elige la correcta con el botón de flechas, o quítala."
          : "SoundCloud no tiene resultados para esta búsqueda.";
        render(it);
      }
    })
    .catch((e) => {
      it.estado = "error";
      it.mensaje = `No se pudo buscar: ${e}`;
      render(it);
    });
}

function usarUrl(it, r) {
  if (it.url) estado.urls.delete(it.url);
  it.url = r.url;
  it.urlFinal = null;
  it.portada = r.portada;
  it.meta = { titulo: r.titulo, artista: r.artista };
  estado.urls.add(r.url);
  $(".alternativas", it.el).hidden = true;
  sondearItem(it);
}

function alternarAlternativas(it) {
  const ol = $(".alternativas", it.el);
  if (!ol.hidden) {
    ol.hidden = true;
    return;
  }
  ol.replaceChildren();
  for (const r of it.alternativas || []) {
    if (r.url === it.url) continue;
    ol.append(filaResultado(r, (x) => {
      if (estado.urls.has(x.url)) {
        aviso("Esa ya está en la cola.");
        return false;
      }
      usarUrl(it, x);
    }, "Usar esta"));
  }
  ol.hidden = false;
}

/* ------------------------------------------------------------------ formato y carpeta */
function pintarSalida() {
  const s = estado.ajustes.salida;
  for (const b of $$(".ficha")) b.setAttribute("aria-checked", String(b.dataset.formato === s.formato));
  const tipo = ["wav", "aiff", "flac"].includes(s.formato) ? "pcm" : s.formato;
  for (const el of $$("[data-para]", $("#calidad"))) el.hidden = el.dataset.para !== tipo;
  $("#sel-bits").value = String(s.bits);
  $("#sel-frecuencia").value = String(s.frecuencia);
  $("#sel-mp3").value = s.mp3;
  $("#ruta-destino").textContent = estado.ajustes.carpeta;
  $("#aj-carpeta").textContent = estado.ajustes.carpeta;
}

function guardarAjustes() {
  pintarSalida();
  invoke("guardar_ajustes", { carpeta: estado.ajustes.carpeta, salida: estado.ajustes.salida }).catch(aviso);
}

async function elegirCarpeta() {
  const ruta = await dialogo.open({ directory: true, defaultPath: estado.ajustes.carpeta, title: "Elige dónde guardar la música" });
  if (typeof ruta === "string" && ruta) {
    estado.ajustes.carpeta = ruta;
    guardarAjustes();
  }
}

/* ------------------------------------------------------------------ historial */
function fecha(seg) {
  const d = new Date(seg * 1000);
  return d.toLocaleDateString("es-CL", { day: "numeric", month: "short", year: "numeric" });
}

function renderHistorial() {
  const filtro = $("#buscar").value.trim().toLowerCase();
  const lista = estado.historial.filter(
    (e) => !filtro || `${e.artista} ${e.titulo}`.toLowerCase().includes(filtro),
  );
  const ol = $("#historial");
  ol.replaceChildren();
  for (const e of lista.slice(0, 400)) {
    const li = document.createElement("li");
    li.className = "item";
    const portada = document.createElement("div");
    portada.className = "item-portada";
    if (e.portada) {
      const img = document.createElement("img");
      img.loading = "lazy";
      img.alt = "";
      img.src = e.portada;
      img.onerror = () => img.remove();
      portada.append(img);
    }
    const cuerpo = document.createElement("div");
    cuerpo.className = "item-cuerpo";
    const t = document.createElement("p");
    t.className = "item-titulo";
    t.textContent = e.titulo;
    const f = document.createElement("span");
    f.className = "formato";
    f.textContent = e.formato;
    t.append(f);
    const sub = document.createElement("p");
    sub.className = "item-sub";
    for (const t of [e.artista, fecha(e.fecha)]) {
      const span = document.createElement("span");
      span.textContent = t;
      sub.append(span);
    }
    cuerpo.append(t, sub);
    const acc = document.createElement("div");
    acc.className = "item-acciones";
    acc.append(
      boton("abrir", "Abrir", () => invoke("abrir", { ruta: e.ruta }).catch(aviso)),
      boton("carpeta", "Mostrar en la carpeta", () => invoke("mostrar_en_carpeta", { ruta: e.ruta }).catch(aviso)),
      boton("link", "Abrir el link original", () => invoke("abrir_link", { url: e.url }).catch(aviso)),
      boton("quitar", "Quitar del historial", async () => {
        estado.historial = await invoke("quitar_del_historial", { id: e.id });
        renderHistorial();
      }),
    );
    li.append(portada, cuerpo, acc);
    ol.append(li);
  }
  $("#historial-vacio").hidden = estado.historial.length > 0;
  $("#btn-vaciar").disabled = estado.historial.length === 0;
}

/* ------------------------------------------------------------------ primera vez */
async function preparar(mostrar) {
  const capa = $("#capa");
  if (mostrar) {
    capa.hidden = false;
    $("#capa-titulo").textContent = "Preparando WAVDWNLD";
    $("#capa-texto").textContent = "Esto pasa solo la primera vez.";
    $("#capa-reintentar").hidden = true;
  }
  try {
    const v = await invoke("preparar");
    $("#aj-version").textContent = v || "—";
    capa.hidden = true;
  } catch (e) {
    if (mostrar || !capa.hidden) {
      capa.hidden = false;
      $("#capa-titulo").textContent = "No pude preparar la app";
      $("#capa-texto").textContent = `${e}. Revisa tu conexión a internet.`;
      $("#capa-reintentar").hidden = false;
    }
  }
}

/* ------------------------------------------------------------------ arranque */
async function iniciar() {
  const ini = await invoke("inicio");
  estado.ajustes = ini.ajustes;
  estado.historial = ini.historial;
  invoke("puntaje_seguro").then((v) => (PUNTAJE_SEGURO = v)).catch(() => {});
  $("#aj-app").textContent = ini.version;
  pintarSalida();
  renderHistorial();
  resumen();

  alEvento("progreso", ({ payload: p }) => {
    const it = estado.porId.get(p.id);
    if (!it || it.estado === "hecho") return;
    it.estado = p.etapa;
    it.avance = p.avance;
    render(it);
  });
  alEvento("historial", ({ payload }) => {
    estado.historial = payload;
    renderHistorial();
  });
  alEvento("instalacion", ({ payload: p }) => {
    const capa = $("#capa");
    if (!p.texto) {
      capa.hidden = true;
      return;
    }
    if (capa.hidden && p.texto.includes("YouTube")) capa.hidden = false;
    $("#capa-texto").textContent = p.texto;
    $("#capa-avance").style.width = `${Math.round(p.avance * 100)}%`;
  });

  preparar(ini.faltan.length > 0);
}

/* En Mac el atajo es ⌘ en vez de Ctrl. */
if (/Mac/i.test(navigator.platform || navigator.userAgent)) {
  for (const k of $$("kbd")) if (k.textContent === "Ctrl") k.textContent = "⌘";
}

/* pestañas */
for (const b of $$(".pestana")) {
  b.addEventListener("click", () => {
    for (const x of $$(".pestana")) x.setAttribute("aria-selected", String(x === b));
    for (const v of $$(".vista")) v.hidden = v.id !== `vista-${b.dataset.vista}`;
    if (b.dataset.vista === "historial") renderHistorial();
  });
}

/* pegar */
const areaLinks = $("#links");
areaLinks.addEventListener("input", () => {
  areaLinks.style.height = "auto";
  areaLinks.style.height = `${Math.min(areaLinks.scrollHeight + 2, 140)}px`;
});
areaLinks.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && !e.shiftKey) {
    e.preventDefault();
    $("#form-pegar").requestSubmit();
  }
});
function procesarTexto(texto) {
  const lineas = texto.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  const conLink = lineas.filter((l) => extraerLinks(l).length);
  const sinLink = lineas.filter((l) => !extraerLinks(l).length);
  if (conLink.length) agregarLinks(conLink.join("\n"));
  if (sinLink.length === 1 && !conLink.length) buscarInteractivo(limpiarLinea(sinLink[0]));
  else if (sinLink.length) agregarLista(sinLink);
}

$("#form-pegar").addEventListener("submit", (e) => {
  e.preventDefault();
  if (!areaLinks.value.trim()) return;
  procesarTexto(areaLinks.value);
  areaLinks.value = "";
  areaLinks.style.height = "";
  actualizarBotonAgregar();
});

function actualizarBotonAgregar() {
  const lineas = areaLinks.value.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  const links = lineas.filter((l) => extraerLinks(l).length).length;
  const otras = lineas.length - links;
  $("#btn-agregar").textContent =
    otras > 1 ? `Buscar ${otras} canciones` : links && !otras ? (links > 1 ? `Agregar ${links} links` : "Agregar link") : "Buscar";
}
areaLinks.addEventListener("input", actualizarBotonAgregar);

$("#btn-importar").addEventListener("click", () => $("#archivo-lista").click());
$("#archivo-lista").addEventListener("change", async (e) => {
  const f = e.target.files?.[0];
  if (!f) return;
  const texto = await f.text();
  e.target.value = "";
  // .m3u: ignorar líneas de control; .csv: unir las dos primeras columnas.
  const lineas = texto.split(/\r?\n/)
    .filter((l) => l.trim() && !l.startsWith("#"))
    .map((l) => (f.name.toLowerCase().endsWith(".csv") ? l.split(/[;,\t]/).slice(0, 2).join(" - ") : l));
  const links = lineas.filter((l) => extraerLinks(l).length);
  if (links.length) agregarLinks(links.join("\n"));
  const resto = lineas.filter((l) => !extraerLinks(l).length);
  if (resto.length) agregarLista(resto);
  aviso(`Importé ${lineas.length} ${lineas.length === 1 ? "línea" : "líneas"} de ${f.name}.`);
});

$("#cerrar-resultados").addEventListener("click", () => {
  busquedaActual++;
  $("#resultados").hidden = true;
  resumen();
});
$("#cerrar-reproductor").addEventListener("click", cerrarReproductor);
document.addEventListener("paste", (e) => {
  const destino = e.target;
  if (destino instanceof HTMLInputElement || destino instanceof HTMLTextAreaElement) return;
  const texto = e.clipboardData?.getData("text") || "";
  if (texto.trim()) {
    e.preventDefault();
    $('.pestana[data-vista="cola"]').click();
    procesarTexto(texto);
  }
});

/* formato y calidad */
for (const b of $$(".ficha")) {
  b.setAttribute("role", "radio");
  b.addEventListener("click", () => {
    estado.ajustes.salida.formato = b.dataset.formato;
    guardarAjustes();
  });
}
$("#sel-bits").addEventListener("change", (e) => { estado.ajustes.salida.bits = Number(e.target.value); guardarAjustes(); });
$("#sel-frecuencia").addEventListener("change", (e) => { estado.ajustes.salida.frecuencia = Number(e.target.value); guardarAjustes(); });
$("#sel-mp3").addEventListener("change", (e) => { estado.ajustes.salida.mp3 = e.target.value; guardarAjustes(); });
$("#btn-destino").addEventListener("click", elegirCarpeta);
$("#aj-cambiar").addEventListener("click", elegirCarpeta);
$("#aj-abrir").addEventListener("click", () => invoke("abrir_carpeta", { ruta: estado.ajustes.carpeta }).catch(aviso));

/* pie de la cola */
$("#btn-descargar").addEventListener("click", descargarTodo);
$("#btn-limpiar").addEventListener("click", () => {
  for (const it of [...estado.items]) if (it.estado === "hecho" || BLOQUEADAS.has(it.estado)) quitar(it);
});

/* historial */
$("#buscar").addEventListener("input", renderHistorial);
$("#btn-vaciar").addEventListener("click", async () => {
  const ok = await dialogo.ask("Se borra la lista, no los archivos. ¿Vaciar el historial?", { title: "WAVDWNLD", kind: "warning", okLabel: "Vaciar", cancelLabel: "Cancelar" });
  if (ok) {
    estado.historial = await invoke("vaciar_historial");
    renderHistorial();
  }
});

/* ajustes */
$("#aj-actualizar").addEventListener("click", async (e) => {
  const b = e.currentTarget;
  b.disabled = true;
  b.textContent = "Actualizando…";
  try {
    const v = await invoke("actualizar_motor");
    $("#aj-version").textContent = v;
    aviso(`Motor actualizado: yt-dlp ${v}`);
  } catch (err) {
    aviso(`No se pudo actualizar: ${err}`);
  }
  b.disabled = false;
  b.textContent = "Actualizar ahora";
});
for (const a of $$("[data-link]")) {
  a.addEventListener("click", (e) => {
    e.preventDefault();
    invoke("abrir_link", { url: a.dataset.link });
  });
}
$("#capa-reintentar").addEventListener("click", () => preparar(true));

iniciar().catch((e) => aviso(`Error al iniciar: ${e}`, 10000));

/* ------------------------------------------------------------------ simulador
   Solo para ver la interfaz en un navegador común (fuera de la app). */
function crearSimulador() {
  const oyentes = {};
  const emitir = (ev, payload) => (oyentes[ev] || []).forEach((f) => f({ payload }));
  const demo = [
    { titulo: "Da Fonk feat. Joni", artista: "Mochakk", dur: 412, sitio: "Soundcloud", estado: "lista" },
    { titulo: "Glue", artista: "Bicep", dur: 269, sitio: "Youtube", estado: "lista" },
    { titulo: "Unreleased ID", artista: "Label Exclusiva", dur: 30, sitio: "Soundcloud", estado: "vista_previa", mensaje: "Solo hay una vista previa de 30 s (SoundCloud Go+)." },
    { titulo: "Track Protegido", artista: "Major Label", dur: 201, sitio: "Soundcloud", estado: "drm", mensaje: "Protegida con DRM. No se descarga." },
  ];
  let n = 0;
  const historial = [
    { id: "h1", titulo: "Cola", artista: "CamelPhat", ruta: "C:\\Música\\CamelPhat - Cola.wav", formato: "WAV", url: "https://soundcloud.com", portada: null, fecha: 1764500000 },
    { id: "h2", titulo: "Losing It", artista: "Fisher", ruta: "C:\\Música\\Fisher - Losing It.mp3", formato: "MP3", url: "https://soundcloud.com", portada: null, fecha: 1764400000 },
  ];
  const sim = {
    core: {
      invoke: async (cmd, args) => {
        await new Promise((r) => setTimeout(r, 300));
        if (cmd === "inicio") return { ajustes: { carpeta: "C:\\Users\\bacun\\Music\\WAVDWNLD", salida: { formato: "wav", mp3: "320", bits: 16, frecuencia: 44100 } }, faltan: [], historial, version: "1.0.0" };
        if (cmd === "preparar" || cmd === "actualizar_motor") return "2026.11.23";
        if (cmd === "sondear") {
          const d = demo[n++ % demo.length];
          return { tipo: "pista", url: args.url, sitio: d.sitio, duracion: d.dur, portada: null, estado: d.estado, mensaje: d.mensaje || null, meta: { titulo: d.titulo, artista: d.artista, album: "", anio: "2024", genero: "House" } };
        }
        if (cmd === "descargar") {
          const id = args.trabajo.id;
          for (let i = 0; i <= 10; i++) { await new Promise((r) => setTimeout(r, 250)); emitir("progreso", { id, etapa: "descargando", avance: i / 10 }); }
          emitir("progreso", { id, etapa: "convirtiendo", avance: 0.5 });
          await new Promise((r) => setTimeout(r, 600));
          return { id, ruta: `${args.trabajo.carpeta}\\${args.trabajo.meta.artista} - ${args.trabajo.meta.titulo}.wav`, con_portada: true, aviso: null };
        }
        if (cmd === "puntaje_seguro") return 0.62;
        if (cmd === "buscar") {
          const q = args.consulta;
          const base = [
            { titulo: "Da Fonk feat. Joni", artista: "Mochakk", duracion: 262, reproducciones: 2150000, puntaje: 0.86 },
            { titulo: "Da Fonk (Club Edit)", artista: "Mochakk", duracion: 330, reproducciones: 180000, puntaje: 0.7 },
            { titulo: "Live @ Boiler Room São Paulo", artista: "Mochakk", duracion: 3720, reproducciones: 950000, puntaje: 0.3 },
          ];
          if (/zzz/i.test(q)) return base.map((b) => ({ ...b, puntaje: 0.3, url: `https://soundcloud.com/x/${encodeURIComponent(q)}-${b.titulo}` }));
          return base.map((b) => ({ ...b, url: `https://soundcloud.com/x/${encodeURIComponent(q)}-${encodeURIComponent(b.titulo)}`, portada: null, titulo: /mochakk/i.test(q) ? b.titulo : `${q.split(" - ").pop()}${b.titulo.slice(7)}`, artista: /mochakk/i.test(q) ? b.artista : q.split(" - ")[0] }));
        }
        if (cmd === "quitar_del_historial") return historial.filter((h) => h.id !== args.id);
        if (cmd === "vaciar_historial") return [];
        return null;
      },
    },
    event: { listen: async (ev, f) => { (oyentes[ev] ||= []).push(f); } },
    dialog: { open: async () => null, ask: async () => true },
  };
  return sim;
}
