// Shared by the country page and the station page. The server writes the figures, the texts and
// the lists of every page: what is left here is what needs a browser, the MapLibre map.
const $ = q => document.querySelector(q);

// The texts a script writes are the ones of the language of the page: the server puts them in
// the page, as a JSON object, and no script holds a sentence of its own.
const T = JSON.parse($('main').dataset.messages);
// Language of the page, for the numbers a script writes.
const LANG = document.documentElement.lang;

/** `text` with each {name} replaced by the value `values` gives for that name. */
const fill = (text, values) => text.replace(/\{(\w+)\}/g, (mark, name) => values[name] ?? mark);

/** Crée un élément sans passer par innerHTML : les textes venus du réseau restent du texte. */
function h(balise, attributs = {}, ...enfants) {
  const e = document.createElement(balise);
  for (const [cle, valeur] of Object.entries(attributs)) e.setAttribute(cle, valeur);
  e.append(...enfants);
  return e;
}

// The two basemaps of a map. The default one is the Carto style, which goes through the server
// (/map/style.json). The other is the Winter style of Maptoolkit: its community terms let a
// browser load it from Maptoolkit itself, so the server neither relays nor stores it.
const CARTO = 'carto', WINTER = 'winter';
// Name the choice of a visitor is kept under, in the local storage of the browser. It is kept
// on a click of the visitor, read by this script alone and never sent to a server.
const BASEMAP_KEY = 'ubac-basemap';
// The languages the Maptoolkit styles exist in (docs.maptoolkit.org/map-styles, read on
// 2026-12-17). The style of another language is the one with local names.
const WINTER_LANGS = ['ar', 'cs', 'de', 'en', 'es', 'fr', 'hi', 'hu', 'it', 'ja', 'ko', 'pl', 'zh'];
// Name of the satellite source the server adds to the Carto style when it has a MapTiler key.
const SATELLITE = 'satellite';
// The credit MapLibre writes by default, kept under both basemaps.
const MAPLIBRE_CREDIT = '<a href="https://maplibre.org/" target="_blank">MapLibre</a>';

/** Address of the style of a basemap, in the language of the page when Maptoolkit has it. */
const basemapUrl = name => name === WINTER
  ? 'https://styles.maptoolkit.org/winter' + (WINTER_LANGS.includes(LANG) ? '-' + LANG : '') + '.json'
  : location.origin + '/map/style.json';

/** The basemap the visitor chose on an earlier page or visit; the default one otherwise. */
function storedBasemap() {
  try {
    return localStorage.getItem(BASEMAP_KEY) === WINTER ? WINTER : CARTO;
  } catch {
    // A browser that refuses the storage shows the default basemap.
    return CARTO;
  }
}

/** Keeps the choice of the visitor. The default basemap is kept as no entry at all. */
function storeBasemap(name) {
  try {
    if (name === WINTER) localStorage.setItem(BASEMAP_KEY, name);
    else localStorage.removeItem(BASEMAP_KEY);
  } catch {
    // Without storage the choice lasts as long as the page.
  }
}

/** The style of a basemap, read by the browser; an error when it cannot be read. */
async function basemapStyle(name) {
  const answer = await fetch(basemapUrl(name));
  if (!answer.ok) throw new Error(answer.status);
  return answer.json();
}

/**
 * A logo as a map control. Its markup is a <template> of the page, which loads nothing: the
 * image is only asked for once the control is on the map.
 */
const logoControl = template => ({
  onAdd() {
    this.element = h('div', {class: 'maplibregl-ctrl'}, $(template).content.cloneNode(true));
    return this.element;
  },
  onRemove() {
    this.element.remove();
  },
});

/**
 * The MapTiler logo. The free MapTiler plan requires it, with a link to MapTiler, on a map
 * that shows its tiles.
 */
const satelliteLogo = logoControl('#maptiler-logo');

/**
 * The Maptoolkit logo. The community terms of Maptoolkit require it on every map that shows
 * its tiles, 24 px high at least, next to a text credit that never collapses.
 */
const winterLogo = logoControl('#maptoolkit-logo');

// The relief of a flat map: a shading and contour lines, under the pistes. Both are drawn in the
// browser from the Mapterhorn elevation tiles the 3D view already reads, so they call no other
// host. Only a page that loads maplibre-contour has them: the station page. The other maps look
// at whole countries, where the shading would cost its tiles and hide behind the markers.
const SHADE = 'ombrage', CONTOURS = 'courbes';
// Elevation tiles of Mapterhorn (tiles.mapterhorn.com/tilejson.json, read on 2026-12-16).
const TERRAIN_TILES = 'https://tiles.mapterhorn.com/{z}/{x}/{y}.webp';

/** The credit of the elevation tiles, with the link to the elevation models they come from. */
const terrainCredit = () => h('span', {}, T.terrain_credit).innerHTML +
  ' <a href="https://mapterhorn.com/attribution" target="_blank" rel="noopener">© Mapterhorn</a>';

/**
 * Adds the sources of the flat relief to `carte`; false on a page without maplibre-contour.
 */
function addReliefSources(carte) {
  if (!('mlcontour' in globalThis)) return false;
  // `worker: false`: the worker of the library starts from a `blob:` URL, which the policy of
  // the site refuses (`worker-src 'self'`). `sparse`: Mapterhorn has zoom 12 everywhere and
  // deeper zooms only where a national elevation model does, and answers 404 elsewhere: the
  // lines are then drawn from the closest zoom it has. Past zoom 14 the lines would follow each
  // bump of the ground.
  const dem = new mlcontour.DemSource({url: TERRAIN_TILES, encoding: 'terrarium', maxzoom: 14,
    sparse: true, worker: false});
  dem.setupMaplibre(maplibregl);
  // The shading and the lines read the same tiles through the library, which asks for each one
  // once. `tileSize` is twice the real width, 512 px: MapLibre then takes the tiles one zoom
  // lower, a quarter as many, and the shading stays as fine as a screen pixel shows.
  carte.addSource(SHADE, {type: 'raster-dem', encoding: 'terrarium', tileSize: 1024, maxzoom: 16,
    tiles: [dem.sharedDemProtocolUrl], attribution: terrainCredit()});
  // Metres between two lines, then between two thick ones, from each zoom on.
  carte.addSource(CONTOURS, {type: 'vector', maxzoom: 15, attribution: terrainCredit(),
    tiles: [dem.contourProtocolUrl({overzoom: 1,
      thresholds: {11: [100, 500], 12: [50, 250], 13: [20, 100], 15: [10, 50]}})]});
  return true;
}

/**
 * The layers of the flat relief for the layers of the Carto basemap. The altitudes take the
 * font of its first label, `label`, which its glyph server is known to have; a basemap without
 * a label shows the lines without their altitude.
 */
function reliefLayers(label) {
  const font = label?.layout?.['text-font'];
  const thick = ['>', ['get', 'level'], 0];
  const contours = {source: CONTOURS, 'source-layer': 'contours', minzoom: 11};
  return [
    // Colours of the site: the shadows are --noir, the lit slopes white, the lines --gris.
    {id: SHADE, type: 'hillshade', source: SHADE, paint: {
      'hillshade-method': 'igor', 'hillshade-exaggeration': 0.2,
      'hillshade-shadow-color': '#111315', 'hillshade-highlight-color': '#FFFFFF'}},
    {id: CONTOURS, type: 'line', ...contours, paint: {'line-color': '#555B63',
      'line-opacity': ['case', thick, 0.5, 0.25], 'line-width': ['case', thick, 1, 0.6]}},
    ...(Array.isArray(font) ? [{id: CONTOURS + '-altitude', type: 'symbol', ...contours, minzoom: 13, filter: thick,
      layout: {'symbol-placement': 'line', 'text-field': ['to-string', ['get', 'ele']], 'text-font': font, 'text-size': 10},
      paint: {'text-color': '#555B63', 'text-halo-color': '#FFFFFF', 'text-halo-width': 1}}] : []),
  ];
}

/** Ids of the sources a basemap style brings, the satellite source of the server left out. */
const basemapSources = style => new Set(Object.keys(style.sources).filter(id => id !== SATELLITE));

/**
 * The style `next` of a basemap with what the scripts added to the style `previous`: every
 * source that is not one of `own`, the sources of the basemap `previous` was, the layers drawn
 * from them and the terrain. The satellite layer goes under the first label of the new
 * basemap, as on the first load; the other layers stay above it, in their order.
 *
 * The flat relief goes with the Carto basemap alone, under the satellite imagery: the Winter
 * style shades its relief and draws contour lines itself. Its sources stay on both basemaps,
 * and a source without a layer loads no tile.
 */
function withOverlays(previous, next, own, name) {
  const kept = Object.fromEntries(Object.entries(previous.sources).filter(([id]) => !own.has(id)));
  const layers = previous.layers.filter(layer => layer.source in kept && ![SHADE, CONTOURS].includes(layer.source));
  const label = next.layers.findIndex(layer => layer.type === 'symbol');
  const at = label < 0 ? next.layers.length : label;
  const relief = name === CARTO && SHADE in kept ? reliefLayers(next.layers[label]) : [];
  const merged = {...next, sources: {...kept, ...next.sources}, layers: [
    ...next.layers.slice(0, at), ...relief, ...layers.filter(layer => layer.id === SATELLITE),
    ...next.layers.slice(at), ...layers.filter(layer => layer.id !== SATELLITE)]};
  if (previous.terrain) merged.terrain = previous.terrain;
  return merged;
}

/**
 * MapLibre map of a station: a basemap, OpenSnowMap pistes, terrain ready for 3D, and on the
 * station page the flat relief (see addReliefSources).
 * When the server has a MapTiler key, the map also gets a hidden `satellite` layer, which
 * showSatellite() shows.
 *
 * The basemap is the one the visitor chose, the Carto style by default. The button #basemap of
 * the page, when it has one, switches to the Winter style of Maptoolkit and back: the pistes,
 * the terrain, the satellite layer and whatever the script of the page added are put back on
 * the new basemap. The text credit and the logo follow the basemap shown. A Winter style that
 * does not load leaves the default basemap, with a sentence in #basemap-status.
 *
 * Over the page, the map asks for two fingers on a touch screen and for Ctrl or ⌘ with the
 * wheel, so the page still scrolls past it. A button of the map puts it on the whole screen,
 * where one finger moves it: MapLibre turns the two-finger rule off while the map is full
 * screen. The frame `.cadre` of the page, when the map has one, goes full screen with it, so
 * the tools drawn over the map stay at hand.
 */
function carteStation(conteneur, lat, lon) {
  // CSP build of MapLibre: its worker is a file of the site, not a blob: URL.
  maplibregl.setWorkerUrl('/maplibre-gl-csp-worker-5.24.2.js');
  // `shown`: the basemap of the map. `busy`: a basemap is being read or applied. `ready`: the
  // map drew once and has its pistes. `sources`: the ids of the sources of each basemap seen.
  let shown = storedBasemap(), busy = shown === WINTER, ready = false;
  const sources = {};
  // MapLibre reads the Carto style itself, as it always did. The Winter style is read below:
  // a style that cannot be read is then known for sure, and the default one takes its place.
  const carte = new maplibregl.Map({
    container: conteneur, center: [lon, lat], zoom: 12.5, maxPitch: 75, cooperativeGestures: true,
    attributionControl: false, ...(shown === WINTER ? {} : {style: basemapUrl(CARTO)}),
    // The texts MapLibre writes itself, in the language of the page.
    locale: {
      'FullscreenControl.Enter': T.map_fullscreen,
      'FullscreenControl.Exit': T.map_fullscreen_exit,
      'CooperativeGesturesHandler.MobileHelpText': T.map_two_fingers,
      'CooperativeGesturesHandler.WindowsHelpText': T.map_ctrl_scroll,
      'CooperativeGesturesHandler.MacHelpText': T.map_cmd_scroll,
    },
  });
  carte.addControl(new maplibregl.NavigationControl({visualizePitch: true}));
  // Where the browser cannot put an element on the whole screen, as Safari on iPhone, the
  // container is fixed over the page instead (`maplibregl-pseudo-fullscreen`). The choice is made
  // here, once: MapLibre picks that way out for entering by the element, but for leaving by the
  // document, and a document that has `exitFullscreen` would leave the map stuck over the page.
  const frame = carte.getContainer().closest('.cadre') ?? carte.getContainer();
  const native = (document.fullscreenEnabled || document.webkitFullscreenEnabled) &&
    (frame.requestFullscreen || frame.webkitRequestFullscreen);
  carte.addControl(new maplibregl.FullscreenControl({container: frame, pseudo: !native}));

  // The credit and the logo of the basemap shown. Under Carto the credit is the control MapLibre
  // adds by default, which folds on a narrow map. Maptoolkit asks for a credit that never folds
  // (docs.maptoolkit.org/attribution, read on 2026-12-17): `compact: false`, and its logo.
  const bouton = $('#basemap'), status = $('#basemap-status');
  let credit = null, credited = null;
  const credits = () => {
    if (bouton) {
      bouton.setAttribute('aria-pressed', shown === WINTER);
      bouton.querySelector('span').textContent = shown === WINTER ? T.basemap_default : T.basemap_winter;
    }
    if (credited === shown) return;
    if (credit) carte.removeControl(credit);
    credit = new maplibregl.AttributionControl({compact: shown !== WINTER, customAttribution: MAPLIBRE_CREDIT});
    carte.addControl(credit);
    if (shown === WINTER && !carte.hasControl(winterLogo)) carte.addControl(winterLogo, 'bottom-left');
    if (shown !== WINTER && carte.hasControl(winterLogo)) carte.removeControl(winterLogo);
    credited = shown;
  };
  /** The Winter basemap did not load: the choice is forgotten and a sentence says so. */
  const refuse = () => {
    storeBasemap(CARTO);
    if (status) status.textContent = T.basemap_failed;
  };
  /** The map holds the style of `name`: its credit, and clicks are heard again once it is drawn. */
  const applied = name => {
    shown = name;
    credits();
    carte.once('styledata', () => busy = false);
  };
  /** Reads the basemap `name`, and puts back on it what the scripts added to the map. */
  const show = async name => {
    busy = true;
    try {
      const next = await basemapStyle(name);
      const merged = withOverlays(carte.getStyle(), next, sources[shown], name);
      sources[name] = basemapSources(next);
      carte.setStyle(merged);
      applied(name);
      storeBasemap(name);
    } catch {
      // The map keeps the basemap it has.
      busy = false;
      if (name === WINTER) refuse();
    }
  };
  credits();
  if (shown === WINTER) {
    basemapStyle(WINTER).then(style => {
      sources[WINTER] = basemapSources(style);
      carte.setStyle(style);
      applied(WINTER);
    }, () => {
      refuse();
      carte.setStyle(basemapUrl(CARTO));
      applied(CARTO);
    });
  }
  carte.on('styledata', () => sources[shown] ??= basemapSources(carte.getStyle()));
  // The Winter style was read and one of its sources cannot be: a basemap without its tiles.
  // An error of a single tile is not one of these: the map draws the others.
  carte.on('error', event => {
    if (busy || shown !== WINTER || event.tile || !sources[WINTER]?.has(event.sourceId)) return;
    refuse();
    show(CARTO);
  });
  if (bouton) {
    bouton.hidden = false;
    bouton.onclick = () => {
      // A click while a basemap loads, or before the first drawing, is left alone.
      if (busy || !ready) return;
      const name = shown === WINTER ? CARTO : WINTER;
      if (status) status.textContent = '';
      show(name);
    };
  }

  const pret = new Promise(ok => carte.on('load', ok)).then(async () => {
    // Mapterhorn terrain: lossless WebP tiles of 512 px, Terrarium encoding, as its TileJSON says
    // (tiles.mapterhorn.com/tilejson.json, read on 2026-12-16). The TileJSON gives no maxzoom:
    // every area has zoom 12, deeper zooms exist where a national elevation model does. 16 is
    // served around every station of data/stations.json (checked the same day), about 0.9 m per
    // pixel in the Pyrenees. Where a tile is a 404, as zoom 16 in Andorra (2026-12-26), MapLibre
    // draws the closest zoom above it. The credit links to the list of elevation models, which
    // their licenses ask to name.
    // The Winter style shades its relief from the same tiles, under a source of its own: this
    // one alone drives the 3D view, on both basemaps, and the browser keeps one copy of a tile.
    carte.addSource('relief', {type: 'raster-dem', encoding: 'terrarium', tileSize: 512, maxzoom: 16,
      tiles: [TERRAIN_TILES], attribution: terrainCredit()});
    carte.addSource('pistes', {type: 'raster', tileSize: 256, maxzoom: 18,
      tiles: [location.origin + '/pistes/{z}/{x}/{y}'], attribution: '© OpenSnowMap'});
    // The Winter style draws pistes and lifts of its own, with other colours: the piste tiles
    // are drawn above them, so that the legend of the page holds on both basemaps.
    carte.addLayer({id: 'pistes', type: 'raster', source: 'pistes'});
    // Under the first label of the basemap, so that roads and place names stay readable.
    if (addReliefSources(carte) && shown === CARTO) {
      const label = carte.getStyle().layers.find(layer => layer.type === 'symbol');
      for (const layer of reliefLayers(label)) carte.addLayer(layer, label?.id);
    }
    // Only a page with a satellite button asks the server for the source the Winter style lacks.
    if (!carte.getSource(SATELLITE) && $('#satellite')) {
      const source = await basemapStyle(CARTO).then(style => style.sources?.[SATELLITE], () => undefined);
      if (source && !carte.getSource(SATELLITE)) carte.addSource(SATELLITE, source);
    }
    // Hidden on every load: a hidden layer downloads no tile, and the free MapTiler quota is
    // small. Under the first label of the basemap, so that place names stay readable over the
    // imagery; the pistes are drawn above both.
    if (carte.getSource(SATELLITE)) {
      const label = carte.getStyle().layers.find(layer => layer.type === 'symbol');
      carte.addLayer({id: SATELLITE, type: 'raster', source: SATELLITE, layout: {visibility: 'none'}}, label?.id);
    }
    ready = true;
  });
  return {carte, pret};
}

/**
 * Shows or hides the satellite imagery of `carte`, with the MapTiler logo while it shows.
 * MapLibre writes the text credit of the imagery itself, while the layer is visible.
 */
function showSatellite(carte, visible) {
  carte.setLayoutProperty(SATELLITE, 'visibility', visible ? 'visible' : 'none');
  if (visible && !carte.hasControl(satelliteLogo)) carte.addControl(satelliteLogo, 'bottom-left');
  if (!visible && carte.hasControl(satelliteLogo)) carte.removeControl(satelliteLogo);
}
