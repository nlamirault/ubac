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
    const actif = !carte.getTerrain();
    carte.setTerrain(actif ? {source: 'relief', exaggeration: 1.3} : null);
    carte.easeTo({pitch: actif ? 65 : 0, bearing: actif ? -20 : 0});
    $('#vue').setAttribute('aria-pressed', actif);
    $('#vue').textContent = actif ? 'Vue à plat' : 'Vue 3D';
  };
} catch {
  carte = null;
  $('#carte').textContent = 'La carte 3D ne fonctionne pas sur ce navigateur.';
  $('#vue').hidden = true;
}
domaine(carte, pret);
