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

/**
 * MapLibre map of a station: Carto basemap, OpenSnowMap pistes, terrain ready for 3D.
 * The Carto style goes through the server (/map/style.json), which keeps the key to itself.
 * When the server has a MapTiler key, the style also holds a `satellite` source: the map then
 * gets a hidden `satellite` layer, which showSatellite() shows.
 */
function carteStation(conteneur, lat, lon) {
  // CSP build of MapLibre: its worker is a file of the site, not a blob: URL.
  maplibregl.setWorkerUrl('/maplibre-gl-csp-worker-5.24.2.js');
  const carte = new maplibregl.Map({
    container: conteneur, center: [lon, lat], zoom: 12.5, maxPitch: 75, cooperativeGestures: true,
    style: location.origin + '/map/style.json',
  });
  carte.addControl(new maplibregl.NavigationControl({visualizePitch: true}));
  const pret = new Promise(ok => carte.on('load', ok)).then(() => {
    // Mapterhorn terrain: lossless WebP tiles of 512 px, Terrarium encoding, as its TileJSON says
    // (tiles.mapterhorn.com/tilejson.json, read on 2026-12-16). The TileJSON gives no maxzoom:
    // every area has zoom 12, deeper zooms exist where a national elevation model does. 14 is
    // served around every station of data/stations.json (zoom 16 is too, checked the same day)
    // and has the sample density of the former source, 256 px tiles up to zoom 15. The credit
    // links to the list of elevation models, which their licenses ask to name.
    carte.addSource('relief', {type: 'raster-dem', encoding: 'terrarium', tileSize: 512, maxzoom: 14,
      tiles: ['https://tiles.mapterhorn.com/{z}/{x}/{y}.webp'],
      attribution: h('span', {}, T.terrain_credit).innerHTML + ' <a href="https://mapterhorn.com/attribution" target="_blank" rel="noopener">© Mapterhorn</a>'});
    carte.addSource('pistes', {type: 'raster', tileSize: 256, maxzoom: 18,
      tiles: [location.origin + '/pistes/{z}/{x}/{y}'], attribution: '© OpenSnowMap'});
    // Hidden on every load: a hidden layer downloads no tile, and the free MapTiler quota is
    // small. Under the first label of the basemap, so that place names stay readable over the
    // imagery; the pistes, added next, are drawn above both.
    if (carte.getSource('satellite')) {
      const label = carte.getStyle().layers.find(layer => layer.type === 'symbol');
      carte.addLayer({id: 'satellite', type: 'raster', source: 'satellite', layout: {visibility: 'none'}}, label?.id);
    }
    carte.addLayer({id: 'pistes', type: 'raster', source: 'pistes'});
  });
  return {carte, pret};
}

/**
 * The MapTiler logo as a map control. The free MapTiler plan requires it, with a link to
 * MapTiler, on a map that shows its tiles. Its markup is the <template id="maptiler-logo"> of
 * the page, which loads nothing: the image is only asked for once the control is on the map.
 */
const satelliteLogo = {
  onAdd() {
    this.element = h('div', {class: 'maplibregl-ctrl'}, $('#maptiler-logo').content.cloneNode(true));
    return this.element;
  },
  onRemove() {
    this.element.remove();
  },
};

/**
 * Shows or hides the satellite imagery of `carte`, with the MapTiler logo while it shows.
 * MapLibre writes the text credit of the imagery itself, while the layer is visible.
 */
function showSatellite(carte, visible) {
  carte.setLayoutProperty('satellite', 'visibility', visible ? 'visible' : 'none');
  if (visible && !carte.hasControl(satelliteLogo)) carte.addControl(satelliteLogo, 'bottom-left');
  if (!visible && carte.hasControl(satelliteLogo)) carte.removeControl(satelliteLogo);
}
