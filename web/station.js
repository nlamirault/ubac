// The server wrote the forecast, the week and the summary. This script adds the map, its 3D view
// and the pistes: the clickable layer needs them in the browser, and Overpass can take many
// seconds, which must never hold the page back.
const {slug, lat, lon} = $('#carte').dataset;
// Label of each kind of way; its colour is the class of the same name in style.css.
const PISTES = {novice: 'Vertes', easy: 'Bleues', intermediate: 'Rouges', advanced: 'Noires', autre: 'Autres', remontee: 'Remontées'};
const ligne = texte => h('li', {}, h('span', {}), h('span', {}, texte));

/** Pistes and lifts around the station, read in OpenStreetMap by the server (through Overpass). */
async function domaine(carte, pret) {
  try {
    const reponse = await fetch('/api/pistes/' + slug);
    if (!reponse.ok) throw new Error(reponse.status);
    const {km, ways} = await reponse.json();
    const lignes = Object.keys(PISTES).filter(n => km[n] >= 0.05).map(n => h('li', {},
      h('span', {class: 'point ' + n}), h('span', {}, PISTES[n]),
      h('b', {}, km[n].toLocaleString('fr-FR', {maximumFractionDigits: 1}) + ' km')));
    $('#domaine').replaceChildren(...(lignes.length ? lignes : [ligne('Aucune piste trouvée dans OpenStreetMap.')]));
    if (!carte) return;
    await pret;
    // A way without a name shows the label of its category.
    const features = ways.map(w => ({type: 'Feature', properties: {nom: w.name || PISTES[w.category]},
      geometry: {type: 'LineString', coordinates: w.line}}));
    // Calque invisible et large : il rend les pistes cliquables par-dessus les tuiles.
    carte.addSource('domaine', {type: 'geojson', data: {type: 'FeatureCollection', features}});
    carte.addLayer({id: 'domaine', type: 'line', source: 'domaine', paint: {'line-width': 12, 'line-opacity': 0}});
    carte.on('mouseenter', 'domaine', () => carte.getCanvas().style.cursor = 'pointer');
    carte.on('mouseleave', 'domaine', () => carte.getCanvas().style.cursor = '');
    carte.on('click', 'domaine', e => new maplibregl.Popup().setLngLat(e.lngLat).setText(e.features[0].properties.nom).addTo(carte));
  } catch {
    $('#domaine').replaceChildren(ligne('Pistes indisponibles pour le moment. Rechargez la page dans une minute.'));
  }
}

let carte, pret;
try {
  $('#carte').textContent = '';
  ({carte, pret} = carteStation('carte', Number(lat), Number(lon)));
  $('#vue').onclick = () => {
    if (!carte.getSource('relief')) return;
    const actif = $('#vue').getAttribute('aria-pressed') !== 'true';
    $('#vue').setAttribute('aria-pressed', actif);
    $('#vue').textContent = actif ? 'Vue à plat' : 'Vue 3D';
    // The camera tilts once the relief is drawn: tilted before, it is placed for sea level and
    // ends up under the ground. The relief then stays, and seen from above it is the flat map:
    // taking it away and back leaves the camera a stale altitude.
    const incliner = () => {
      if ($('#vue').getAttribute('aria-pressed') === 'true') carte.easeTo({pitch: 60, bearing: -20, zoom: carte.getZoom() + 1});
    };
    // One zoom level closer in 3D: over ground at 2 000 m the tilted camera looks from far away.
    if (!actif) carte.easeTo({pitch: 0, bearing: 0, zoom: carte.getZoom() - (carte.getPitch() ? 1 : 0)});
    else if (carte.getTerrain()) incliner();
    else {
      carte.setTerrain({source: 'relief', exaggeration: 1.3});
      carte.once('idle', incliner);
    }
  };
} catch {
  carte = null;
  $('#carte').textContent = 'La carte 3D ne fonctionne pas sur ce navigateur.';
  $('#vue').hidden = true;
}
domaine(carte, pret);
