const code = location.pathname.split('/').pop().toUpperCase();
$('#selecteur').append(...Object.entries(PAYS).map(([c, nom]) =>
  h('a', {href: '/pays/' + c.toLowerCase(), ...(c === code ? {'aria-current': 'page'} : {})}, nom)));

(async function charger() {
  let dates, stations;
  try {
    // The server answers with the stations of this country only.
    ({dates, stations} = await lire('/api/stations/' + code.toLowerCase()));
  } catch {
    erreurChargement($('#jour'), charger);
    $('#carte').textContent = 'Carte indisponible.';
    return;
  }
  // Le jour et la mesure choisis pilotent tout : chiffre géant, onglets, liste et carte.
  let actif = 0, mesure = 'fraiche';
  const marques = [];
  const valeur = (s, i) => signed(MESURES[mesure].signe, s.jours[i][MESURES[mesure].cle]) + ' cm';

  function lister() {
    const {cle, nom} = MESURES[mesure], q = $('#q').value.trim().toLowerCase();
    // À égalité (souvent : aucune chute attendue), la neige au sol départage.
    const vues = stations.filter(s => s.nom.toLowerCase().includes(q))
      .sort((a, b) => highestFirst(a.jours[actif][cle], b.jours[actif][cle]) || highestFirst(a.jours[actif].neige_cm, b.jours[actif].neige_cm));
    $('#compte').textContent = vues.length
      ? `${vues.length} station${vues.length > 1 ? 's' : ''}, triée${vues.length > 1 ? 's' : ''} par ${nom.toLowerCase()}, ${jourLong(dates[actif]).toLowerCase()}`
      : 'Aucune station ne correspond à cette recherche.';
    $('#liste').replaceChildren(...vues.map(s => {
      const j = s.jours[actif];
      // Une carte par station : la mesure choisie en grand, l'autre mesure, le vent et les températures dessous.
      const [autreNom, autre] = mesure === 'fraiche' ? ['Au sol', `${nb(j.neige_cm)} cm`] : ['Fraîche', `${signed('+', j.fraiche_cm)} cm`];
      const trio = (nom, texte) => h('div', {}, h('span', {}, nom), h('b', {}, texte));
      return h('li', {}, h('a', {class: 'station', href: '/station/' + s.slug},
        h('div', {class: 'haut'},
          h('b', {}, signed(MESURES[mesure].signe, j[cle]), h('small', {}, mesure === 'fraiche' ? 'cm attendus' : 'cm au sol')),
          h('span', {}, ciel(j.code))),
        h('div', {class: 'bas'},
          h('div', {}, h('p', {class: 'surtitre'}, `${PAYS[s.pays] || s.pays} · vers ${nb(s.alt)} m`), h('h3', {}, s.nom)),
          h('div', {class: 'trio'}, trio(autreNom, autre), trio('Temp.', `${nb(j.temp_min)} / ${nb(j.temp_max)} °C`), trio('Vent', `${nb(j.vent_kmh)} km/h`)),
          h('span', {class: 'suite'}, 'Voir la fiche et les pistes ›'))));
    }));
  }

  function afficher() {
    const {cle, nom, signe} = MESURES[mesure], i = actif;
    const s = enTete(stations, i, cle), j = s.jours[i];
    $('#cm').replaceChildren(signed(signe, j[cle]), h('small', {}, 'cm'));
    $('#jour').textContent = jourLong(dates[i]) + ' · ' + ciel(j.code);
    $('#cm-nom').textContent = nom;
    $('#temp').textContent = `${nb(j.temp_min)} / ${nb(j.temp_max)} °C`;
    $('#s-max').textContent = nb(highest(stations.map(t => t.jours[i].neige_cm))) + ' cm';
    $('#s-nb').textContent = stations.length;
    $('#s-fraiche').textContent = signed('+', highest(stations.map(t => t.jours[i].fraiche_cm))) + ' cm';
    defiler($('#defile'), [...stations].sort((a, b) => highestFirst(a.jours[i][cle], b.jours[i][cle])), t => valeur(t, i));
    const meteo = `${nb(j.temp_min)} / ${nb(j.temp_max)} °C, vent ${nb(j.vent_kmh)} km/h`;
    // The leading station has no figure: no station has one for this measure on this day.
    $('#detail').textContent = j[cle] == null ? `${nom} : prévision indisponible ce jour-là.` : mesure === 'fraiche'
      ? (j.fraiche_cm < 0.5 ? 'Aucune chute de neige attendue sur les stations suivies.'
        : `Neige fraîche attendue à ${s.nom}, vers ${nb(s.alt)} m. ${meteo}, ${nb(j.neige_cm)} cm au sol.`)
      : (j.neige_cm < 0.5 ? 'Pas de neige au sol sur les stations suivies.'
        : `Le plus de neige au sol à ${s.nom}, vers ${nb(s.alt)} m. ${meteo}, ${signed('+', j.fraiche_cm)} cm attendus.`);
    document.querySelectorAll('#mesures button').forEach(b => b.setAttribute('aria-pressed', b.value === mesure));
    document.querySelectorAll('#jours button').forEach((b, n) => {
      b.setAttribute('aria-pressed', n === i);
      b.lastChild.textContent = valeur(enTete(stations, n, cle), n);
    });
    for (const [station, marque] of marques) marque.textContent = valeur(station, i);
    $('#carte-note').textContent = `${nom} de chaque station, ${jourLong(dates[i]).toLowerCase()}. Un clic ouvre sa fiche.`;
    lister();
  }

  $('#mesures').append(...Object.entries(MESURES).map(([m, {nom}]) =>
    h('button', {type: 'button', value: m, 'aria-pressed': 'false', onclick: () => { mesure = m; afficher(); }}, nom)));
  $('#jours').append(...dates.map((d, i) => h('button', {type: 'button', 'aria-pressed': 'false', onclick: () => { actif = i; afficher(); }},
    h('span', {}, jourCourt(d)), h('b', {}))));
  $('#q').oninput = lister;
  afficher();

  // Carte du pays : un marqueur par station, avec sa neige au sol du jour.
  try {
    $('#carte').textContent = '';
    const {carte} = carteStation('carte', stations[0].lat, stations[0].lon);
    const limites = new maplibregl.LngLatBounds();
    for (const s of stations) {
      limites.extend([s.lon, s.lat]);
      const marque = h('a', {class: 'marque', href: '/station/' + s.slug, title: s.nom}, valeur(s, actif));
      marques.push([s, marque]);
      new maplibregl.Marker({element: marque}).setLngLat([s.lon, s.lat]).addTo(carte);
    }
    carte.fitBounds(limites, {padding: 70, maxZoom: 11, animate: false});
  } catch { $('#carte').textContent = 'La carte ne fonctionne pas sur ce navigateur.'; }
})();
