$('#legende').append(...['novice', 'easy', 'intermediate', 'advanced', 'remontee'].map(n => pilule(PISTES[n])));
const km = g => g.slice(1).reduce((t, p, i) => t + new maplibregl.LngLat(g[i].lon, g[i].lat).distanceTo(new maplibregl.LngLat(p.lon, p.lat)), 0) / 1000;

async function description(nom) {
  try {
    const q = new URLSearchParams({action: 'query', format: 'json', origin: '*', generator: 'search', gsrsearch: nom + ' station de ski', gsrlimit: 1, prop: 'extracts|info', exintro: 1, explaintext: 1, inprop: 'url'});
    const page = Object.values((await lire('https://fr.wikipedia.org/w/api.php?' + q)).query.pages)[0];
    $('#desc').textContent = page.extract;
    $('#source').replaceChildren(h('a', {href: page.fullurl}, `Source : Wikipédia, « ${page.title} » (CC BY-SA)`));
  } catch { $('#desc').textContent = 'Description indisponible.'; }
}

/** Pistes et remontées autour de la station, lues dans OpenStreetMap via Overpass. */
async function domaine(carte, pret, lat, lon) {
  try {
    const requete = `[out:json][timeout:25];(way["piste:type"="downhill"](around:4000,${lat},${lon});way["aerialway"](around:4000,${lat},${lon}););out tags geom;`;
    const {elements} = await lire('https://overpass-api.de/api/interpreter', {method: 'POST', body: new URLSearchParams({data: requete})});
    const totaux = {};
    const features = elements.map(e => {
      const t = e.tags, d = t['piste:difficulty'];
      const n = t.aerialway ? 'remontee' : PISTES[d] ? d : 'autre';
      totaux[n] = (totaux[n] || 0) + km(e.geometry);
      return {type: 'Feature', properties: {nom: t.name || t['piste:name'] || t.ref || PISTES[n][0]},
        geometry: {type: 'LineString', coordinates: e.geometry.map(p => [p.lon, p.lat])}};
    });
    const lignes = Object.keys(PISTES).filter(n => totaux[n] >= 0.05).map(n => h('li', {},
      h('span', {class: 'point', style: `--c:${PISTES[n][1]}`}), h('span', {}, PISTES[n][0]),
      h('b', {}, totaux[n].toLocaleString('fr-FR', {maximumFractionDigits: 1}) + ' km')));
    $('#domaine').replaceChildren(...(lignes.length ? lignes : [h('li', {}, h('span', {}), h('span', {}, 'Aucune piste trouvée dans OpenStreetMap.'))]));
    if (!carte) return;
    await pret;
    // Calque invisible et large : il rend les pistes cliquables par-dessus les tuiles.
    carte.addSource('domaine', {type: 'geojson', data: {type: 'FeatureCollection', features}});
    carte.addLayer({id: 'domaine', type: 'line', source: 'domaine', paint: {'line-width': 12, 'line-opacity': 0}});
    carte.on('mouseenter', 'domaine', () => carte.getCanvas().style.cursor = 'pointer');
    carte.on('mouseleave', 'domaine', () => carte.getCanvas().style.cursor = '');
    carte.on('click', 'domaine', e => new maplibregl.Popup().setLngLat(e.lngLat).setText(e.features[0].properties.nom).addTo(carte));
  } catch {
    $('#domaine').replaceChildren(h('li', {}, h('span', {}), h('span', {}, 'Pistes indisponibles pour le moment. Rechargez la page dans une minute.')));
  }
}

(async function charger() {
  let s;
  try { s = await lire('/api/meteo/' + location.pathname.split('/').pop()); }
  catch {
    erreurChargement($('#etat'), charger);
    $('#carte').textContent = 'Carte indisponible.';
    return;
  }
  // Nom, pays et altitude sont déjà dans la page, écrits par le serveur : seuls les chiffres arrivent ici.
  const {daily: d, hourly: hh} = s.meteo;
  // Snow depth at 12:00 of day i, found by its timestamp in hourly.time: a day does not have to hold 24 values.
  const sol = i => {
    const m = hh.snow_depth[hh.time.indexOf(d.time[i] + 'T12:00')];
    return m == null ? '– cm' : nb(m * 100) + ' cm';
  };
  $('#sol').textContent = sol(0);
  $('#fraiche').textContent = signed('+', d.snowfall_sum[0]) + ' cm';
  $('#vent').textContent = nb(d.wind_speed_10m_max[0]) + ' km/h';
  $('#etat').textContent = 'Prévision d’un modèle Open-Meteo, pas un relevé.';
  $('#jours').append(...d.time.map((t, i) => h('div', {class: d.snowfall_sum[i] >= 0.5 ? 'neige' : ''},
    h('small', {}, jourCourt(t)),
    h('b', {}, signed('+', d.snowfall_sum[i]) + ' cm'),
    h('strong', {}, ciel(d.weather_code[i])),
    h('span', {}, `${nb(d.temperature_2m_min[i])} / ${nb(d.temperature_2m_max[i])} °C`),
    h('small', {}, `Vent ${nb(d.wind_speed_10m_max[i])} km/h`),
    h('small', {}, `${sol(i)} au sol`))));
  description(s.nom);

  let carte, pret;
  try {
    $('#carte').textContent = '';
    ({carte, pret} = carteStation('carte', s.lat, s.lon));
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
  domaine(carte, pret, s.lat, s.lon);
})();
