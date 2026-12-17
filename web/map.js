// The server wrote the page: the measure and the day are links, and every station is a card of
// the list, with its figures. This script adds what needs a browser: the map, a marker per
// station built from that list, the groups of nearby markers, the card a marker opens and the
// position of the visitor, asked only on a click.
const section = $('#map'), list = $('#liste');
const stations = [...list.children].map(li => ({
  li, name: li.querySelector('h3').textContent,
  position: [Number(li.dataset.lon), Number(li.dataset.lat)],
  // The text of the marker, written by the server, and the whole number it stands for: the
  // script compares the numbers of a group, and writes only the text.
  value: li.dataset.value, amount: 'amount' in li.dataset ? Number(li.dataset.amount) : -1,
  level: li.dataset.level,
}));
// The station that stands for an amount: a group shows the text and the colour of its highest.
const byAmount = new Map(stations.map(station => [station.amount, station]));

/** An icon of web/icons.html, as the templates draw them. */
function icon(name) {
  const SVG = 'http://www.w3.org/2000/svg';
  const svg = document.createElementNS(SVG, 'svg'), use = document.createElementNS(SVG, 'use');
  svg.setAttribute('class', 'icone');
  svg.setAttribute('aria-hidden', 'true');
  use.setAttribute('href', '#i-' + name);
  svg.append(use);
  return svg;
}

// The card of a station: the card of the list, copied over the map with a button that closes it.
const card = $('#card');
let opener = null;
function closeCard() {
  if (card.hidden) return;
  const inside = card.contains(document.activeElement);
  card.hidden = true;
  // The keyboard goes back to the marker it came from, when the map still shows it.
  if (inside && opener?.isConnected) opener.focus();
}
function openCard(station, marker) {
  const copy = station.li.querySelector('a').cloneNode(true);
  copy.querySelector('h3').id = 'card-name';
  $('#card-body').replaceChildren(copy);
  opener = marker;
  card.hidden = false;
  card.focus();
}
$('#card-close').onclick = closeCard;
document.addEventListener('keydown', event => { if (event.key === 'Escape') closeCard(); });

function showMap() {
  // The map takes the height the band leaves: the band wraps, so its height is measured.
  const band = $('header');
  new ResizeObserver(() => section.style.setProperty('--bande', band.offsetHeight + 'px')).observe(band);
  section.hidden = false;
  $('#carte').textContent = '';
  const [lon, lat] = stations[0].position;
  const {carte: map, pret: ready} = carteStation('carte', lat, lon);
  const measure = $('#carte').dataset.icon;

  // The view of the map is kept in the address, after the `#`: a link shows the same place, and
  // the links to another measure, day or language keep it.
  const kept = /^#map=([\d.]+)\/(-?[\d.]+)\/(-?[\d.]+)$/.exec(location.hash);
  if (kept) map.jumpTo({zoom: Number(kept[1]), center: [Number(kept[3]), Number(kept[2])]});
  else {
    const bounds = new maplibregl.LngLatBounds();
    for (const {position} of stations) bounds.extend(position);
    map.fitBounds(bounds, {padding: 70, maxZoom: 11, animate: false});
  }
  const views = document.querySelectorAll('.reglages a, .langues a');
  map.on('moveend', () => {
    const {lng, lat} = map.getCenter();
    const hash = `#map=${map.getZoom().toFixed(2)}/${lat.toFixed(4)}/${lng.toFixed(4)}`;
    history.replaceState(null, '', hash);
    for (const link of views) link.hash = hash;
  });

  const pin = station => {
    const marker = h('button', {class: 'marque niveau-' + station.level, type: 'button', title: station.name,
      'aria-label': fill(T.map_marker_label, {name: station.name, value: station.value})}, icon(measure), station.value);
    marker.onclick = () => openCard(station, marker);
    return marker;
  };
  // A group: the number of its stations, then the highest value among them. A click zooms to
  // where the group splits.
  const group = feature => {
    const {cluster_id: id, point_count: count, top} = feature.properties;
    const highest = byAmount.get(top) ?? stations[0];
    const marker = h('button', {class: 'marque niveau-' + highest.level, type: 'button',
      'aria-label': fill(T.map_cluster_label, {count, value: highest.value})},
      h('b', {class: 'compte'}, String(count)), icon(measure), highest.value);
    marker.classList.add('groupe');
    marker.onclick = async () => {
      // The source is asked for on the click: a change of basemap may have built it again.
      const zoom = await map.getSource('resorts').getClusterExpansionZoom(id);
      map.easeTo({center: feature.geometry.coordinates, zoom});
    };
    return marker;
  };

  ready.then(() => {
    // MapLibre groups the points of a GeoJSON source, not DOM markers: the stations are such a
    // source, with a layer nobody sees so that its tiles load, and each point or group the
    // source answers gets a DOM marker, which holds its value as text.
    map.addSource('resorts', {type: 'geojson', cluster: true, clusterRadius: 60, clusterMaxZoom: 9,
      clusterProperties: {top: ['max', ['get', 'amount']]},
      data: {type: 'FeatureCollection', features: stations.map(({position, amount}, index) => ({type: 'Feature',
        properties: {index, amount}, geometry: {type: 'Point', coordinates: position}}))}});
    map.addLayer({id: 'resorts', type: 'circle', source: 'resorts', paint: {'circle-radius': 1, 'circle-opacity': 0}});
    const shown = new Map();
    const update = () => {
      if (!map.isSourceLoaded('resorts')) return;
      const seen = new Set();
      // A point near the edge of a tile is in two tiles: it is drawn once.
      for (const feature of map.querySourceFeatures('resorts')) {
        const {cluster, cluster_id: id, index} = feature.properties;
        const key = cluster ? 'group-' + id : 'resort-' + index;
        if (seen.has(key)) continue;
        seen.add(key);
        if (shown.has(key)) continue;
        const element = cluster ? group(feature) : pin(stations[index]);
        const place = cluster ? feature.geometry.coordinates : stations[index].position;
        shown.set(key, new maplibregl.Marker({element}).setLngLat(place).addTo(map));
      }
      for (const [key, marker] of shown) {
        if (seen.has(key)) continue;
        marker.remove();
        shown.delete(key);
      }
    };
    map.on('render', update);
    update();
  });
  // A click on the map itself, not on a marker, closes the card.
  map.on('click', event => { if (!event.originalEvent.target.closest('.marque')) closeCard(); });

  // The 3D view, as on a station page: the relief first, then the camera tilts once it is drawn;
  // tilted before, it is placed for sea level. The relief then stays: seen from above it is
  // the flat map. The markers follow the ground.
  const view = $('#view');
  view.onclick = () => {
    if (!map.getSource('relief')) return;
    const tilted = view.getAttribute('aria-pressed') !== 'true';
    view.setAttribute('aria-pressed', tilted);
    view.querySelector('span').textContent = tilted ? T.view_flat : T.view_3d;
    const tilt = () => {
      if (view.getAttribute('aria-pressed') === 'true') map.easeTo({pitch: 60, bearing: -20});
    };
    if (!tilted) map.easeTo({pitch: 0, bearing: 0});
    else if (map.getTerrain()) tilt();
    else {
      map.setTerrain({source: 'relief', exaggeration: 1.3});
      map.once('idle', tilt);
    }
  };

  // The position of the visitor: the browser is asked on a click, never before.
  const near = $('#near'), status = $('#near-status');
  if (!navigator.geolocation) return;
  let here = null;
  near.hidden = false;
  near.onclick = () => navigator.geolocation.getCurrentPosition(({coords}) => {
    const center = [coords.longitude, coords.latitude];
    status.textContent = '';
    here ??= new maplibregl.Marker({element: h('span', {class: 'ici', role: 'img', 'aria-label': T.your_position})});
    here.setLngLat(center).addTo(map);
    map.flyTo({center, zoom: Math.max(map.getZoom(), 8)});
  }, () => { status.textContent = T.near_me_failed; }, {timeout: 10000, maximumAge: 300000});
}

// Without WebGL the page keeps its list: the map is hidden again, and a sentence says why.
if (stations.length) {
  try { showMap(); } catch {
    section.hidden = true;
    const message = $('#map-message');
    message.textContent = T.map_unsupported;
    message.hidden = false;
  }
}
