// The server wrote the bulletin and one card per station. This script adds the search box and
// the map, which need a browser; the measures and the days are links to other pages.
const cartes = [...document.querySelectorAll('#liste > li')].map(li => ({
  li, nom: li.querySelector('h3').textContent, lien: li.querySelector('a').getAttribute('href'),
  position: [Number(li.dataset.lon), Number(li.dataset.lat)], valeur: li.dataset.valeur,
}));

// Search box: hidden in the page, since it does nothing without this script.
const q = $('#q'), compte = $('#compte');
q.hidden = false;
q.oninput = () => {
  // Without case or accents: "meribel" finds "Méribel".
  const plain = text => text.normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase();
  const mot = plain(q.value.trim());
  let n = 0;
  for (const {li, nom} of cartes) n += !(li.hidden = !plain(nom).includes(mot));
  // The plural rule of the language: French counts zero in the singular, the others do not.
  const one = new Intl.PluralRules(LANG).select(n) === 'one';
  compte.textContent = n ? fill(one ? T.count_one : T.count_other, {count: n, sorted: compte.dataset.sorted})
    : T.no_match;
};

// Carte du pays : un marqueur par station, avec la valeur écrite sur sa carte. Without a card
// there is no forecast: the page already says that the map is unavailable.
if (cartes.length) {
  try {
    $('#carte').textContent = '';
    const [lon, lat] = cartes[0].position;
    const {carte} = carteStation('carte', lat, lon);
    const limites = new maplibregl.LngLatBounds();
    for (const {nom, lien, position, valeur} of cartes) {
      limites.extend(position);
      // MapLibre 5 gives role="button" to a marker element that has no role: this one is a link.
      new maplibregl.Marker({element: h('a', {class: 'marque', role: 'link', href: lien, title: nom}, valeur)})
        .setLngLat(position).addTo(carte);
    }
    carte.fitBounds(limites, {padding: 70, maxZoom: 11, animate: false});
  } catch { $('#carte').textContent = T.map_unsupported; }
}
