$('#legende').append(...['novice', 'easy', 'intermediate', 'advanced', 'remontee'].map(n => pilule(PISTES[n])));
/** Summary of the station: the introduction of its Wikipedia article, asked to the server. */
async function description(slug) {
  try {
    const page = await lire('/api/resume/' + slug);
    $('#desc').textContent = page.extract;
    $('#source').replaceChildren(h('a', {href: page.url}, `Source : Wikipédia, « ${page.title} » (CC BY-SA)`));
  } catch { $('#desc').textContent = 'Description indisponible.'; }
}

/** Pistes and lifts around the station, read in OpenStreetMap by the server (through Overpass). */
async function domaine(carte, pret, slug) {
  try {
    const {km, ways} = await lire('/api/pistes/' + slug);
    const lignes = Object.keys(PISTES).filter(n => km[n] >= 0.05).map(n => h('li', {},
      h('span', {class: 'point', style: `--c:${PISTES[n][1]}`}), h('span', {}, PISTES[n][0]),
      h('b', {}, km[n].toLocaleString('fr-FR', {maximumFractionDigits: 1}) + ' km')));
    $('#domaine').replaceChildren(...(lignes.length ? lignes : [h('li', {}, h('span', {}), h('span', {}, 'Aucune piste trouvée dans OpenStreetMap.'))]));
    if (!carte) return;
    await pret;
    // A way without a name shows the label of its category.
    const features = ways.map(w => ({type: 'Feature', properties: {nom: w.name || PISTES[w.category][0]},
      geometry: {type: 'LineString', coordinates: w.line}}));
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
  const slug = location.pathname.split('/').pop();
  try { s = await lire('/api/meteo/' + slug); }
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
  description(slug);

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
  domaine(carte, pret, slug);
})();
